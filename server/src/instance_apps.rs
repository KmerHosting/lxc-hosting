//! Open-source apps on LXC servers (src/lib/server/instance-apps.ts): queue, install worker,
//! HTTPS subdomain, uninstall and address changes. An app never decides the fate of its server:
//! every failure stays on the app row.

use std::collections::HashSet;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use regex::Regex;
use serde_json::{Value, json};

use crate::app_installers::{build_install_script, build_reconfigure_script, build_uninstall_script, credentials_command, has_recipe, log_tail_command};
use crate::catalog::{CatalogApp, app_fit, app_supports_distribution, find_app};
use crate::db::{Db, P};
use crate::domain_proxy::{ProxyInput, assert_domain_dns_ready_live, provision_domain_proxy, remove_domain_proxy, wait_for_https};
use crate::error::{Error, Result};
use crate::instance_access::{Owned, record_instance_event};
use crate::instance_domains::OWN_DOMAIN_REQUIRED;
use crate::lxd::{LXD_PROJECT, run_lxc};
use crate::network::instance_ipv4_sql;
use crate::params;
use crate::state::AppState;
use crate::subdomains::is_generated_zone_domain;
use crate::util::{js_slice, num_of, str_of};
use crate::zod;

pub const MAX_APPS_PER_INSTANCE: i64 = 5;
const WORKER_INTERVAL_SECS: u64 = 20;
const STALE_MINUTES: i64 = 90;
const MOVE_STALE_MINUTES: i64 = 5;

const COLUMNS: &str = r#"id,instance_id as "instanceId",user_id as "userId",app_slug as slug,app_version as version,status,
  domain,domain_id as "domainId",internal_port as port,source,attempts,error_message as "errorMessage",
  created_at as "createdAt",updated_at as "updatedAt",installed_at as "installedAt""#;

// Columns added by 20261128150000_lxc_app_own_domains.sql, read through jsonb so listing keeps
// working before that migration is applied.
const PENDING_COLUMNS: &str = r#"to_jsonb(yts_instance_apps)->>'pending_domain' as "pendingDomain",
  to_jsonb(yts_instance_apps)->>'pending_domain_id' as "pendingDomainId""#;

/// The migration adding yts_instance_apps is not applied yet: behave as if there were no apps.
pub fn is_missing_apps_table(error: &Error) -> bool {
    error.code() == "42P01"
}

fn message(error: &Error) -> String {
    let text = if error.message.is_empty() { "App installation failed" } else { &error.message };
    js_slice(text, 2000)
}

/// Same rules as the deploy page: a supported distribution and enough RAM and disk.
pub fn check_app_eligibility(
    slug: &str,
    distribution: &str,
    ram_mb: f64,
    disk_gb: f64,
    free_disk_gb: Option<f64>,
) -> std::result::Result<&'static CatalogApp, String> {
    let Some(app) = find_app(slug).filter(|a| has_recipe(&a.slug)) else {
        return Err("This app is not in the catalog".into());
    };
    if !app_supports_distribution(app, distribution) {
        return Err(format!("{} is not available on {distribution}", app.name));
    }
    if app_fit(app, ram_mb, disk_gb, free_disk_gb) == "blocked" {
        return Err(format!("{} needs a larger plan", app.name));
    }
    Ok(app)
}

pub async fn list_instance_apps(state: &AppState, instance_id: &str) -> Result<Vec<Value>> {
    match state
        .db
        .query(&format!("select {COLUMNS},{PENDING_COLUMNS} from public.yts_instance_apps where instance_id=$1 order by created_at asc"), params![instance_id])
        .await
    {
        Ok(mut r) => {
            r.rows.iter_mut().for_each(|row| crate::customer_text::hide_internal_error(row, crate::customer_text::APP_FAILED));
            Ok(r.rows)
        }
        Err(e) => {
            let e = Error::from(e);
            if is_missing_apps_table(&e) { Ok(vec![]) } else { Err(e) }
        }
    }
}

const DOMAIN_USED_SQL: &str = r#"select 'route' as kind, d.instance_id::text as "instanceId" from public.yts_instance_domains d
     where lower(d.domain)=lower($1)
     union all
     select 'app' as kind, a.instance_id::text as "instanceId" from public.yts_instance_apps a
     where lower(a.domain)=lower($1) or lower(coalesce(to_jsonb(a)->>'pending_domain',''))=lower($1)"#;

/// An own domain can serve one thing only: refuses a domain already routed or used by an app.
pub async fn assert_app_domain_available(state: &AppState, domain: &str, instance_id: Option<&str>, client: Option<&Db>) -> Result<()> {
    let used = match client {
        Some(c) => c.query(DOMAIN_USED_SQL, params![domain]).await?,
        None => state.db.query(DOMAIN_USED_SQL, params![domain]).await?,
    };
    let Some(row) = used.first() else { return Ok(()) };
    if str_of(row, "kind") == "route" && row.get("instanceId").and_then(Value::as_str) == instance_id {
        return Err(Error::msg(format!("{domain} is already in the Web domains of this server. Remove it there first, then use it for the app.")));
    }
    Err(Error::msg(format!("{domain} is already used")))
}

/// Own domain for an app on an existing server: valid, pointing to the server and not in use.
pub async fn prepare_own_app_domain(state: &AppState, raw_domain: &str, public_host: &str, instance_id: Option<&str>) -> Result<String> {
    let check = assert_domain_dns_ready_live(raw_domain, public_host).await?;
    assert_app_domain_available(state, &check.domain, instance_id, None).await?;
    Ok(check.domain)
}

async fn insert_app(client: &Db, instance_id: &str, user_id: &str, app: &CatalogApp, source: &str, domain: String) -> Result<Option<Value>> {
    let existing = client.query("select 1 from public.yts_instance_apps where instance_id=$1 and app_slug=$2", params![instance_id, &app.slug]).await?;
    if existing.first().is_some() {
        return Ok(None);
    }
    let result = client
        .query(
            &format!(
                "insert into public.yts_instance_apps (instance_id,user_id,app_slug,app_version,domain,internal_port,source)
     values ($1,$2,$3,$4,$5,$6,$7)
     on conflict (instance_id,app_slug) do nothing
     returning {COLUMNS}"
            ),
            params![instance_id, user_id, &app.slug, &app.version, domain, app.port as i64, source],
        )
        .await?;
    Ok(result.into_first())
}

fn owner(id: &str, user_id: &str, order_id: Option<&str>) -> Owned {
    Owned(json!({ "id": id, "userId": user_id, "orderId": order_id }))
}

/// After provisioning: queues the app chosen on the order.
pub async fn queue_order_app(state: &AppState, order_id: &str) -> Result<Option<Value>> {
    let order = state
        .db
        .query(
            r#"select o.app_slug as "appSlug",to_jsonb(o)->>'app_domain' as "appDomain",i.id as "instanceId",o.user_id as "userId"
     from public.yts_orders o left join public.yts_instances i on i.order_id=o.id
     where o.id=$1 limit 1"#,
            params![order_id],
        )
        .await?;
    let Some(row) = order.first() else { return Ok(None) };
    let (Some(slug), Some(instance_id)) =
        (row.get("appSlug").and_then(Value::as_str).filter(|s| !s.is_empty()), row.get("instanceId").and_then(Value::as_str).filter(|s| !s.is_empty()))
    else {
        return Ok(None);
    };
    let user_id = str_of(row, "userId");
    let Some(app) = find_app(slug).filter(|a| has_recipe(&a.slug)) else { return Ok(None) };
    // Own domain chosen on the deploy page. Missing, or taken by someone else meanwhile: the app is
    // not installed, and the customer can install it from the Apps tab.
    let checked = match row.get("appDomain").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        Some(d) => assert_app_domain_available(state, d, Some(instance_id), None).await.map(|_| d.to_string()).map_err(|e| message(&e)),
        None => Err(OWN_DOMAIN_REQUIRED.to_string()),
    };
    let domain = match checked {
        Ok(d) => d,
        Err(reason) => {
            let metadata = json!({ "app": app.slug, "note": reason });
            record_instance_event(&state.db, &owner(instance_id, user_id, Some(order_id)), "warning", &format!("{} was not installed", app.name), metadata)
                .await?;
            return Ok(None);
        }
    };
    let client = state.db.connect_client().await?;
    client.begin().await?;
    let queued = match insert_app(&client, instance_id, user_id, app, "order", domain).await {
        Ok(q) => {
            client.commit().await?;
            q
        }
        Err(e) => {
            client.rollback().await;
            return Err(e);
        }
    };
    drop(client);
    if let Some(q) = &queued {
        let metadata = json!({ "app": app.slug, "domain": q.get("domain") });
        record_instance_event(&state.db, &owner(instance_id, user_id, Some(order_id)), "info", &format!("{} installation queued", app.name), metadata).await?;
    }
    Ok(queued)
}

async fn free_disk_gb(state: &AppState, instance: &Owned) -> Option<f64> {
    let result = state
        .db
        .query(
            "select disk_used_bytes::text as used from public.yts_instance_metrics
     where instance_id=$1 order by sampled_at desc limit 1",
            params![instance.id()],
        )
        .await
        .ok()?;
    let used = result.first().map(|r| num_of(r, "used")).unwrap_or(0.0);
    if used == 0.0 || used.is_nan() {
        return None;
    }
    let total = instance.n("diskGb") + instance.n("storageAddonBlocks") * 30.0;
    Some((total - used / 1024f64.powi(3)).max(0.0))
}

pub type AppResult = (u16, Value);

fn billing_blocked(instance: &Owned) -> bool {
    matches!(instance.billing_status(), "suspended" | "cancelled")
}

fn err(status: u16, text: impl Into<String>) -> AppResult {
    (status, json!({ "error": text.into() }))
}

fn total_disk(instance: &Owned) -> f64 {
    let disk = instance.n("diskGb");
    let blocks = instance.n("storageAddonBlocks");
    (if disk.is_nan() { 0.0 } else { disk }) + (if blocks.is_nan() { 0.0 } else { blocks }) * 30.0
}

/// appInstallSchema: slug (trimmed, 2..40), optional domain (trimmed, <=253, empty = none).
fn parse_install(raw: &Value) -> Option<(String, Option<String>)> {
    let obj = raw.as_object()?;
    let slug = obj.get("slug")?.as_str()?.trim().to_string();
    if zod::len16(&slug) < 2 || zod::len16(&slug) > 40 {
        return None;
    }
    let domain = match obj.get("domain") {
        None => None,
        Some(Value::String(s)) => {
            let d = s.trim();
            if zod::len16(d) > 253 {
                return None;
            }
            (!d.is_empty()).then(|| d.to_string())
        }
        Some(_) => return None,
    };
    Some((slug, domain))
}

pub async fn request_app_install(state: &AppState, instance: &Owned, raw: &Value) -> Result<AppResult> {
    let Some((slug, raw_domain)) = parse_install(raw) else { return Ok(err(400, "Choose an app from the catalog")) };
    if billing_blocked(instance) {
        return Ok(err(409, "Apps are unavailable while this server is suspended"));
    }
    if instance.status() != "running" {
        return Ok(err(409, "Start the server before installing an app"));
    }
    let (Some(_), Some(ssh_host)) = (instance.opt("ipv4").filter(|s| !s.is_empty()), instance.opt("sshHost").filter(|s| !s.is_empty())) else {
        return Ok(err(409, "Instance networking is not ready"));
    };
    let free = free_disk_gb(state, instance).await;
    let app = match check_app_eligibility(&slug, instance.s("distribution"), instance.n("ramMb"), total_disk(instance), free) {
        Ok(app) => app,
        Err(e) => return Ok(err(400, e)),
    };
    let Some(raw_domain) = raw_domain else { return Ok(err(400, OWN_DOMAIN_REQUIRED)) };
    let own_domain = match prepare_own_app_domain(state, &raw_domain, ssh_host, Some(instance.id())).await {
        Ok(d) => d,
        Err(e) => return Ok(err(400, message(&e))),
    };
    let client = state.db.connect_client().await?;
    client.begin().await?;
    let result: Result<std::result::Result<Option<Value>, AppResult>> = async {
        client.query("select pg_advisory_xact_lock(hashtext('yts_instance_apps:' || $1))", params![instance.id()]).await?;
        let existing = client
            .query(
                "select count(*)::text as count, bool_or(app_slug=$2) as same
       from public.yts_instance_apps where instance_id=$1",
                params![instance.id(), &app.slug],
            )
            .await?;
        let row = existing.first().cloned().unwrap_or(Value::Null);
        if row.get("same").is_some_and(crate::util::truthy) {
            return Ok(Err(err(409, format!("{} is already on this server", app.name))));
        }
        if num_of(&row, "count") >= MAX_APPS_PER_INSTANCE as f64 {
            return Ok(Err(err(409, format!("A server can have at most {MAX_APPS_PER_INSTANCE} catalog apps"))));
        }
        Ok(Ok(insert_app(&client, instance.id(), instance.user_id(), app, "dashboard", own_domain).await?))
    }
    .await;
    match result {
        Ok(Ok(inserted)) => {
            client.commit().await?;
            drop(client);
            record_instance_event(
                &state.db,
                instance,
                "info",
                &format!("{} installation queued", app.name),
                json!({ "app": app.slug, "domain": inserted.as_ref().and_then(|a| a.get("domain")) }),
            )
            .await?;
            wake_app_worker(state);
            Ok((202, json!({ "app": inserted })))
        }
        Ok(Err(response)) => {
            client.rollback().await;
            Ok(response)
        }
        Err(e) => {
            client.rollback().await;
            Err(e)
        }
    }
}

fn parse_id(raw: &Value) -> Option<&str> {
    raw.as_object()?.get("id")?.as_str().filter(|s| zod::is_uuid(s))
}

pub async fn retry_app_install(state: &AppState, instance: &Owned, raw: &Value) -> Result<AppResult> {
    let Some(id) = parse_id(raw) else { return Ok(err(400, "Invalid app")) };
    if billing_blocked(instance) {
        return Ok(err(409, "Apps are unavailable while this server is suspended"));
    }
    let result = state
        .db
        .query(
            &format!(
                "update public.yts_instance_apps set status='queued',error_message=null,updated_at=now()
     where id=$1 and instance_id=$2 and status='failed'
     returning {COLUMNS}"
            ),
            params![id, instance.id()],
        )
        .await?;
    let Some(app) = result.into_first() else { return Ok(err(409, "Only a failed installation can be retried")) };
    let slug = str_of(&app, "slug");
    let name = find_app(slug).map(|a| a.name.as_str()).unwrap_or(slug);
    record_instance_event(&state.db, instance, "info", &format!("{name} installation retried"), json!({ "app": slug })).await?;
    wake_app_worker(state);
    Ok((202, json!({ "app": app })))
}

/// Pushes the script into the server and runs it with sh, then removes it. Runs on the server's
/// host (a remote host receives the script on stdin: the local temporary file is not there).
async fn lxc_exec_script(state: &AppState, lxd_name: &str, script: &str, timeout_ms: u64) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let host = crate::hosts::for_lxd_name(&state.db, lxd_name).await?;
    if !host.is_local() {
        return remote_exec_script(&host, lxd_name, script, timeout_ms).await;
    }
    let directory = tempdir()?;
    let local = format!("{directory}/run.sh");
    let bytes: [u8; 4] = rand::random();
    let remote = format!("/root/.kmerhosting/app-{}.sh", hex::encode(bytes));
    let result: Result<()> = async {
        tokio::fs::write(&local, script).await.map_err(|e| Error::msg(e.to_string()))?;
        tokio::fs::set_permissions(&local, std::fs::Permissions::from_mode(0o700)).await.map_err(|e| Error::msg(e.to_string()))?;
        run_lxc(
            &host,
            &crate::args!["file", "push", &local, format!("{lxd_name}{remote}"), "--project", LXD_PROJECT, "--create-dirs", "--mode", "0700"],
            60_000,
        )
        .await?;
        run_lxc(&host, &crate::args!["exec", lxd_name, "--project", LXD_PROJECT, "--", "sh", &remote], timeout_ms).await?;
        Ok(())
    }
    .await;
    let _ = run_lxc(&host, &crate::args!["exec", lxd_name, "--project", LXD_PROJECT, "--", "rm", "-f", &remote], 30_000).await;
    let _ = tokio::fs::remove_dir_all(&directory).await;
    result
}

async fn remote_exec_script(host: &crate::hosts::Host, lxd_name: &str, script: &str, timeout_ms: u64) -> Result<()> {
    let bytes: [u8; 4] = rand::random();
    let remote = format!("/root/.kmerhosting/app-{}.sh", hex::encode(bytes));
    let write = r#"umask 077; mkdir -p /root/.kmerhosting && cat > "$1" && chmod 700 "$1""#;
    let result: Result<()> = async {
        host.lxc_input(&crate::args!["exec", lxd_name, "--project", LXD_PROJECT, "--", "sh", "-c", write, "sh", &remote], script.as_bytes(), 60_000).await?;
        run_lxc(host, &crate::args!["exec", lxd_name, "--project", LXD_PROJECT, "--", "sh", &remote], timeout_ms).await?;
        Ok(())
    }
    .await;
    let _ = run_lxc(host, &crate::args!["exec", lxd_name, "--project", LXD_PROJECT, "--", "rm", "-f", &remote], 30_000).await;
    result
}

fn tempdir() -> Result<String> {
    let base = std::env::temp_dir();
    for _ in 0..10 {
        let mut bytes = [0u8; 6];
        rand::fill(&mut bytes);
        let path = base.join(format!("yts-app-{}", hex::encode(bytes)));
        if std::fs::create_dir(&path).is_ok() {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700));
            return Ok(path.display().to_string());
        }
    }
    Err(Error::msg("Could not create a temporary directory"))
}

static SECRET_LINE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)pass(word)?|token|secret|key=").expect("secret"));

/// Log lines that may carry a password or token are left out (the tail is saved as the error).
fn filter_log_tail(stdout: &str) -> String {
    stdout.split('\n').filter(|line| !SECRET_LINE.is_match(line)).collect::<Vec<_>>().join("\n").trim().to_string()
}

async fn log_tail(state: &AppState, lxd_name: &str, slug: &str) -> String {
    let Ok(command) = log_tail_command(slug, 15) else { return String::new() };
    let Ok(host) = crate::hosts::for_lxd_name(&state.db, lxd_name).await else { return String::new() };
    let stdout = run_lxc(&host, &crate::args!["exec", lxd_name, "--project", LXD_PROJECT, "--", "sh", "-c", command], 30_000)
        .await
        .map(|o| o.stdout)
        .unwrap_or_default();
    filter_log_tail(&stdout)
}

async fn worker_instance(state: &AppState, instance_id: &str) -> Option<Value> {
    state
        .db
        .query(
            &format!(
                r#"select i.id,i.user_id as "userId",i.order_id as "orderId",i.lxd_name as "lxdName",i.status,i.distribution,
            {} as ipv4,i.ssh_host as "sshHost",p.ram_mb as "ramMb",
            p.disk_gb + coalesce(i.storage_addon_blocks,0)*30 as "diskGb",i.billing_status as "billingStatus"
     from public.yts_instances i join public.yts_plans p on p.code=i.plan_code where i.id=$1"#,
                instance_ipv4_sql("i", None)
            ),
            params![instance_id],
        )
        .await
        .ok()?
        .into_first()
}

fn nonempty<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

fn port_of(app: &Value) -> i64 {
    app.get("port").and_then(Value::as_i64).unwrap_or(0)
}

/// Creates (or reuses) the HTTPS route of an app, through the same proxy as customer domains.
async fn ensure_app_route(state: &AppState, app: &Value, instance: &Value) -> Result<()> {
    let (Some(ipv4), Some(ssh_host)) = (nonempty(instance, "ipv4"), nonempty(instance, "sshHost")) else {
        return Err(Error::msg("Instance networking is not ready"));
    };
    let db = &state.db;
    let app_id = str_of(app, "id");
    let domain = str_of(app, "domain");
    let mut route_id = nonempty(app, "domainId").map(str::to_string);
    if let Some(id) = &route_id {
        let route = db.query("select status from public.yts_instance_domains where id=$1", params![id]).await?;
        match route.first() {
            Some(r) if str_of(r, "status") == "active" => return Ok(()),
            Some(_) => {}
            None => route_id = None,
        }
    }
    let route_id = match route_id {
        Some(id) => {
            db.query("update public.yts_instance_domains set status='provisioning',error_message=null,updated_at=now() where id=$1", params![&id]).await?;
            id
        }
        None => {
            let inserted = db
                .query(
                    "insert into public.yts_instance_domains (instance_id,user_id,domain,target_port,status,generated)
       values ($1,$2,$3,$4,'provisioning',$5)
       on conflict (lower(domain)) do nothing
       returning id",
                    params![str_of(instance, "id"), str_of(instance, "userId"), domain, port_of(app), is_generated_zone_domain(domain)],
                )
                .await?;
            let id = match inserted.first() {
                Some(r) => str_of(r, "id").to_string(),
                None => {
                    // A route left by an earlier attempt of this app: reuse it. Never take over another route.
                    let existing = db
                        .query(
                            "select d.id from public.yts_instance_domains d
         where lower(d.domain)=lower($1) and d.instance_id=$2
           and not exists (select 1 from public.yts_instance_apps a
             where (a.domain_id=d.id or (to_jsonb(a)->>'pending_domain_id')=d.id::text) and a.id<>$3)",
                            params![domain, str_of(instance, "id"), app_id],
                        )
                        .await?;
                    let Some(id) = existing.first().map(|r| str_of(r, "id").to_string()) else {
                        return Err(Error::msg(format!("HTTPS setup failed: {domain} is already used by another route")));
                    };
                    db.query(
                        "update public.yts_instance_domains set target_port=$1,status='provisioning',error_message=null,updated_at=now() where id=$2",
                        params![port_of(app), &id],
                    )
                    .await?;
                    id
                }
            };
            db.query("update public.yts_instance_apps set domain_id=$1,updated_at=now() where id=$2", params![&id, app_id]).await?;
            id
        }
    };
    let host = crate::hosts::for_instance_id(db, str_of(instance, "id")).await?;
    match provision_domain_proxy(ProxyInput {
        host: &host,
        id: &route_id,
        domain,
        private_ipv4: ipv4,
        public_host: ssh_host,
        target_port: port_of(app),
        aliases: false,
    })
    .await
    {
        Ok(cert) => {
            db.query(
                "update public.yts_instance_domains
       set status='active',certificate_name=$1,error_message=null,activated_at=coalesce(activated_at,now()),updated_at=now()
       where id=$2",
                params![cert, &route_id],
            )
            .await?;
            Ok(())
        }
        Err(e) => {
            db.query("update public.yts_instance_domains set status='failed',error_message=$1,updated_at=now() where id=$2", params![message(&e), &route_id])
                .await?;
            Err(Error::msg(format!("HTTPS setup failed: {}", message(&e))))
        }
    }
}

async fn install_claimed(state: &AppState, app: &Value) -> Result<()> {
    let slug = str_of(app, "slug");
    let domain = str_of(app, "domain");
    let catalog = find_app(slug);
    let instance = worker_instance(state, str_of(app, "instanceId")).await;
    let owner_row = instance.as_ref().map(|i| owner(str_of(i, "id"), str_of(i, "userId"), nonempty(i, "orderId")));
    let outcome: Result<()> = async {
        let catalog = catalog.filter(|_| has_recipe(slug)).ok_or_else(|| Error::msg("This app is no longer in the catalog"))?;
        let instance = instance.as_ref().filter(|i| str_of(i, "status") == "running").ok_or_else(|| Error::msg("The server is not running"))?;
        check_app_eligibility(slug, str_of(instance, "distribution"), num_of(instance, "ramMb"), num_of(instance, "diskGb"), None).map_err(Error::msg)?;
        if !is_generated_zone_domain(domain) {
            // Own domain: checked before the long install, so a DNS change is reported right away.
            let host = nonempty(instance, "sshHost").ok_or_else(|| Error::msg("Instance networking is not ready"))?;
            assert_domain_dns_ready_live(domain, host).await.map_err(|e| Error::msg(format!("DNS check failed: {}", message(&e))))?;
        }
        let lxd_name = str_of(instance, "lxdName");
        let script = build_install_script(slug, domain)?;
        if let Err(e) = lxc_exec_script(state, lxd_name, &script, (catalog.install_minutes + 10) * 60_000).await {
            let tail = log_tail(state, lxd_name, slug).await;
            return Err(Error::msg(if tail.is_empty() { format!("Installation failed: {}", message(&e)) } else { format!("Installation failed:\n{tail}") }));
        }
        ensure_app_route(state, app, instance).await?;
        state
            .db
            .query(
                "update public.yts_instance_apps
       set status='installed',error_message=null,installed_at=coalesce(installed_at,now()),updated_at=now()
       where id=$1",
                params![str_of(app, "id")],
            )
            .await?;
        if let Some(owner) = &owner_row {
            record_instance_event(&state.db, owner, "info", &format!("{} installed", catalog.name), json!({ "app": slug, "domain": domain })).await?;
        }
        Ok(())
    }
    .await;
    if let Err(e) = outcome {
        let text = message(&e);
        state
            .db
            .query("update public.yts_instance_apps set status='failed',error_message=$1,updated_at=now() where id=$2", params![&text, str_of(app, "id")])
            .await?;
        if let Some(owner) = &owner_row {
            let name = catalog.map(|c| c.name.as_str()).unwrap_or(slug);
            let _ =
                record_instance_event(&state.db, owner, "error", &format!("{name} installation failed"), json!({ "app": slug, "error": js_slice(&text, 500) }))
                    .await;
        }
    }
    Ok(())
}

fn prefixed_columns() -> String {
    COLUMNS.split(',').map(|c| format!("a.{}", c.trim())).collect::<Vec<_>>().join(",")
}

async fn claim_next_app(state: &AppState) -> Result<Option<Value>> {
    if let Err(e) = recover_interrupted_moves(state).await
        && !is_missing_apps_table(&e)
    {
        tracing::error!("Recovery of interrupted address changes failed: {e}");
    }
    // Rows left behind by a restart of this process.
    state
        .db
        .query(
            "update public.yts_instance_apps
     set status='failed',error_message='The operation was interrupted. Retry or uninstall the app.',updated_at=now()
     where status in ('installing','uninstalling') and updated_at < now() - make_interval(mins => $1::integer)",
            params![STALE_MINUTES],
        )
        .await?;
    let result = state
        .db
        .query(
            &format!(
                "with candidate as (
       select a.id from public.yts_instance_apps a
       join public.yts_instances i on i.id=a.instance_id
       where a.status='queued' and i.status='running' and i.billing_status not in ('suspended','cancelled')
       order by a.created_at for update of a skip locked limit 1
     )
     update public.yts_instance_apps a
     set status='installing',attempts=a.attempts+1,started_at=now(),updated_at=now()
     from candidate c where a.id=c.id
     returning {}",
                prefixed_columns()
            ),
            params![],
        )
        .await?;
    Ok(result.into_first())
}

static WORKER_RUNNING: Mutex<bool> = Mutex::new(false);

pub async fn process_app_queue(state: &AppState, limit: usize) -> Result<usize> {
    {
        let mut running = WORKER_RUNNING.lock().unwrap_or_else(|p| p.into_inner());
        if *running {
            return Ok(0);
        }
        *running = true;
    }
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            *WORKER_RUNNING.lock().unwrap_or_else(|p| p.into_inner()) = false;
        }
    }
    let _reset = Reset;
    let mut processed = 0;
    while processed < limit {
        let Some(app) = claim_next_app(state).await? else { break };
        if state.is_instance_operation_active(str_of(&app, "instanceId")) {
            // A reinstall, restore or upgrade is running: try again on the next tick.
            state
                .db
                .query("update public.yts_instance_apps set status='queued',attempts=attempts-1,updated_at=now() where id=$1", params![str_of(&app, "id")])
                .await?;
            break;
        }
        install_claimed(state, &app).await?;
        processed += 1;
    }
    Ok(processed)
}

pub fn wake_app_worker(state: &AppState) {
    let state = state.clone();
    tokio::spawn(async move {
        if let Err(e) = process_app_queue(&state, 2).await
            && !is_missing_apps_table(&e)
        {
            tracing::error!("App install worker failed: {e}");
        }
    });
}

pub fn start_app_install_worker(state: &AppState) {
    if !state.start_once("app-install-worker") {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(WORKER_INTERVAL_SECS));
        interval.tick().await;
        loop {
            interval.tick().await;
            wake_app_worker(&state);
        }
    });
}

async fn remove_app_route(state: &AppState, domain_id: Option<&str>) -> Result<()> {
    let Some(domain_id) = domain_id.filter(|s| !s.is_empty()) else { return Ok(()) };
    let route = state
        .db
        .query(
            r#"select id,certificate_name as "certificateName",instance_id as "instanceId" from public.yts_instance_domains where id=$1"#,
            params![domain_id],
        )
        .await?;
    let Some(row) = route.first() else { return Ok(()) };
    let host = crate::hosts::for_instance_id(&state.db, str_of(row, "instanceId")).await?;
    remove_domain_proxy(&host, str_of(row, "id"), row.get("certificateName").and_then(Value::as_str)).await?;
    state.db.query("delete from public.yts_instance_domains where id=$1", params![domain_id]).await?;
    Ok(())
}

pub async fn request_app_uninstall(state: &AppState, instance: &Owned, raw: &Value) -> Result<AppResult> {
    let Some(id) = parse_id(raw) else { return Ok(err(400, "Invalid app")) };
    let result = state
        .db
        .query(
            &format!(
                "update public.yts_instance_apps set status='uninstalling',error_message=null,updated_at=now()
     where id=$1 and instance_id=$2 and status in ('queued','installed','failed')
     returning {COLUMNS}"
            ),
            params![id, instance.id()],
        )
        .await?;
    let Some(app) = result.into_first() else { return Ok(err(409, "Wait for the current operation to finish")) };
    let task_state = state.clone();
    let task_instance = instance.clone();
    let task_app = app.clone();
    tokio::spawn(async move {
        let state = task_state;
        let instance = task_instance;
        let app = task_app;
        let slug = str_of(&app, "slug");
        let catalog = find_app(slug);
        let name = catalog.map(|c| c.name.as_str()).unwrap_or(slug);
        let outcome: Result<()> = async {
            // attempts=0: the installer never ran, there is nothing to remove inside the server.
            let attempts = app.get("attempts").and_then(Value::as_i64).unwrap_or(0);
            if attempts > 0 && catalog.is_some() && has_recipe(slug) {
                if instance.status() != "running" {
                    return Err(Error::msg("Start the server to uninstall the app"));
                }
                lxc_exec_script(&state, instance.lxd_name(), &build_uninstall_script(slug, str_of(&app, "domain"))?, 15 * 60_000).await?;
            }
            remove_app_route(&state, nonempty(&app, "domainId")).await?;
            state.db.query("delete from public.yts_instance_apps where id=$1", params![str_of(&app, "id")]).await?;
            record_instance_event(&state.db, &instance, "warning", &format!("{name} uninstalled"), json!({ "app": slug, "domain": app.get("domain") })).await?;
            Ok(())
        }
        .await;
        if let Err(e) = outcome {
            let _ = state
                .db
                .query(
                    "update public.yts_instance_apps set status='failed',error_message=$1,updated_at=now() where id=$2",
                    params![format!("Uninstall failed: {}", message(&e)), str_of(&app, "id")],
                )
                .await;
            let _ = record_instance_event(
                &state.db,
                &instance,
                "error",
                &format!("{name} uninstall failed"),
                json!({ "app": slug, "error": js_slice(&message(&e), 500) }),
            )
            .await;
        }
    });
    let mut body = app;
    body["status"] = json!("uninstalling");
    Ok((202, json!({ "app": body })))
}

/// Sign-in details written by the installer inside the server. Read on request, never stored.
pub async fn read_app_credentials(state: &AppState, instance: &Owned, app_id: &str) -> Result<AppResult> {
    if !zod::is_uuid(app_id) {
        return Ok(err(400, "Invalid app"));
    }
    let result =
        state.db.query(&format!("select {COLUMNS} from public.yts_instance_apps where id=$1 and instance_id=$2"), params![app_id, instance.id()]).await?;
    let Some(app) = result.first().filter(|a| str_of(a, "status") == "installed") else {
        return Ok(err(404, "Installed app not found"));
    };
    if instance.status() != "running" {
        return Ok(err(409, "Start the server to read the sign-in details"));
    }
    let command = credentials_command(str_of(app, "slug"))?;
    let host = instance.host(&state.db).await?;
    let out = run_lxc(&host, &crate::args!["exec", instance.lxd_name(), "--project", LXD_PROJECT, "--", "sh", "-c", command], 30_000).await?;
    Ok((200, json!({ "credentials": js_slice(&out.stdout, 8000) })))
}

/// The operating system was reinstalled: the apps are gone with it. Removes routes and rows.
pub async fn forget_instance_apps(state: &AppState, instance: &Owned) -> Result<()> {
    let apps = list_instance_apps(state, instance.id()).await?;
    for app in &apps {
        if let Err(e) = remove_app_route(state, nonempty(app, "domainId")).await {
            tracing::error!("App route removal failed {}: {e}", str_of(app, "id"));
        }
        let _ = remove_app_route(state, nonempty(app, "pendingDomainId")).await;
        state.db.query("delete from public.yts_instance_apps where id=$1", params![str_of(app, "id")]).await?;
    }
    if !apps.is_empty() {
        let slugs: Vec<&str> = apps.iter().map(|a| str_of(a, "slug")).collect();
        let _ = record_instance_event(&state.db, instance, "warning", "Catalog apps removed by the operating system reinstall", json!({ "apps": slugs })).await;
    }
    Ok(())
}

fn is_schema_missing(error: &Error) -> bool {
    // 42703: pending_domain columns missing; 23514: the 'moving' status is not allowed yet.
    matches!(error.code(), "42703" | "23514")
}

/// appDomainChangeSchema, with zod's first issue as the message.
fn parse_domain_change(raw: &Value) -> std::result::Result<(String, bool, Option<String>), String> {
    let obj = zod::object(raw)?;
    let id = zod::string(obj.get("id"))?;
    zod::uuid(id)?;
    match obj.get("action") {
        Some(Value::String(s)) if s == "domain" => {}
        _ => return Err("Invalid input: expected \"domain\"".into()),
    }
    let free = match obj.get("free") {
        None => false,
        Some(Value::Bool(true)) => true,
        _ => return Err("Invalid input: expected true".into()),
    };
    let domain = match zod::opt_string(obj.get("domain"))? {
        Some(d) => {
            let d = d.trim();
            zod::max_len(d, 253)?;
            (!d.is_empty()).then(|| d.to_string())
        }
        None => None,
    };
    if free == domain.is_some() {
        return Err("Enter your own domain".into());
    }
    Ok((id.to_string(), free, domain))
}

/// "Change address" of an installed app: an own domain pointing to the server. Runs in the background (status "moving").
pub async fn request_app_domain_change(state: &AppState, instance: &Owned, raw: &Value) -> Result<AppResult> {
    let (id, _free, raw_domain) = match parse_domain_change(raw) {
        Ok(v) => v,
        Err(e) => return Ok(err(400, e)),
    };
    if billing_blocked(instance) {
        return Ok(err(409, "Apps are unavailable while this server is suspended"));
    }
    if instance.status() != "running" {
        return Ok(err(409, "Start the server before changing the address"));
    }
    let (Some(_), Some(ssh_host)) = (instance.opt("ipv4").filter(|s| !s.is_empty()), instance.opt("sshHost").filter(|s| !s.is_empty())) else {
        return Ok(err(409, "Instance networking is not ready"));
    };
    if state.is_instance_operation_active(instance.id()) {
        return Ok(err(409, "Wait for the current server operation to finish"));
    }
    let current = state
        .db
        .query(&format!("select {COLUMNS} from public.yts_instance_apps where id=$1 and instance_id=$2"), params![&id, instance.id()])
        .await?
        .into_first();
    let Some(current) = current.filter(|c| str_of(c, "status") == "installed") else {
        return Ok(err(409, "Only an installed app can change its address"));
    };
    let domain = match raw_domain {
        Some(d) => {
            let domain = match prepare_own_app_domain(state, &d, ssh_host, Some(instance.id())).await {
                Ok(d) => d,
                Err(e) => return Ok(err(400, message(&e))),
            };
            if domain == str_of(&current, "domain").to_lowercase() {
                return Ok(err(400, format!("{domain} is already the address of this app")));
            }
            domain
        }
        None => return Ok(err(400, OWN_DOMAIN_REQUIRED)),
    };
    let updated = state
        .db
        .query(
            &format!(
                "update public.yts_instance_apps
         set status='moving',pending_domain=$1,pending_domain_id=null,error_message=null,updated_at=now()
         where id=$2 and instance_id=$3 and status='installed'
           and not exists (select 1 from public.yts_instance_apps b
             where b.id<>$2 and (lower(b.domain)=lower($1) or lower(coalesce(b.pending_domain,''))=lower($1)))
           and not exists (select 1 from public.yts_instance_domains d where lower(d.domain)=lower($1))
         returning {COLUMNS}"
            ),
            params![&domain, str_of(&current, "id"), instance.id()],
        )
        .await;
    let app = match updated {
        Ok(r) => r.into_first(),
        Err(e) => {
            let e = Error::from(e);
            if is_schema_missing(&e) {
                return Ok(err(409, "Changing the address is not available yet."));
            }
            if e.code() == "23505" {
                return Ok(err(409, format!("{domain} is already used")));
            }
            return Err(e);
        }
    };
    let Some(app) = app else { return Ok(err(409, "Wait for the current operation to finish, or choose another address")) };
    let slug = str_of(&app, "slug");
    let name = find_app(slug).map(|a| a.name.as_str()).unwrap_or(slug);
    let _ = record_instance_event(
        &state.db,
        instance,
        "info",
        &format!("{name} address change to {domain} started"),
        json!({ "app": slug, "from": app.get("domain"), "to": domain }),
    )
    .await;
    let (task_state, task_instance, task_app, task_domain) = (state.clone(), instance.clone(), app.clone(), domain.clone());
    tokio::spawn(async move {
        move_app(&task_state, &task_instance, &task_app, &task_domain).await;
    });
    let mut body = app;
    body["pendingDomain"] = json!(domain);
    Ok((202, json!({ "app": body })))
}

/// Moves (and recoveries) running in this process, never taken over by the recovery.
static ACTIVE_MOVES: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

struct Heartbeat {
    app_id: String,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Heartbeat {
    fn drop(&mut self) {
        self.task.abort();
        ACTIVE_MOVES.lock().unwrap_or_else(|p| p.into_inner()).remove(&self.app_id);
    }
}

/// Live moves refresh updated_at, so the recovery knows they are not cut by a restart.
fn start_move_heartbeat(state: &AppState, app_id: &str) -> Heartbeat {
    ACTIVE_MOVES.lock().unwrap_or_else(|p| p.into_inner()).insert(app_id.to_string());
    let state = state.clone();
    let id = app_id.to_string();
    let task = tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(30));
        interval.tick().await;
        loop {
            interval.tick().await;
            let _ = state.db.query("update public.yts_instance_apps set updated_at=now() where id=$1 and status='moving'", params![&id]).await;
        }
    });
    Heartbeat { app_id: app_id.to_string(), task }
}

/// New route and certificate first, then the app's settings, then a live HTTPS check; the old
/// route is removed only after that. Any failure puts everything back.
pub async fn move_app(state: &AppState, instance: &Owned, app: &Value, domain: &str) {
    let _heartbeat = start_move_heartbeat(state, str_of(app, "id"));
    run_move(state, instance, app, domain).await;
}

async fn run_move(state: &AppState, instance: &Owned, app: &Value, domain: &str) {
    let slug = str_of(app, "slug");
    let app_id = str_of(app, "id");
    let old_domain = str_of(app, "domain");
    let catalog = find_app(slug);
    let name = catalog.map(|c| c.name.as_str()).unwrap_or(slug);
    let timeout = (catalog.map(|c| c.install_minutes).unwrap_or(15) + 10) * 60_000;
    let mut route_id: Option<String> = None;
    let mut reconfigured = false;
    let outcome: Result<()> = async {
        if catalog.is_none() || !has_recipe(slug) {
            return Err(Error::msg("This app is no longer in the catalog"));
        }
        let (Some(ipv4), Some(ssh_host)) = (instance.opt("ipv4").filter(|s| !s.is_empty()), instance.opt("sshHost").filter(|s| !s.is_empty())) else {
            return Err(Error::msg("Instance networking is not ready"));
        };
        let generated = is_generated_zone_domain(domain);
        if !generated {
            assert_domain_dns_ready_live(domain, ssh_host).await?;
        }
        // The route and its link to the app in one statement.
        route_id = state
            .db
            .query(
                "with route as (
             insert into public.yts_instance_domains (instance_id,user_id,domain,target_port,status,generated)
             select $1::uuid,$2::uuid,$3::text,$4::integer,'provisioning',$5::boolean
             where exists (select 1 from public.yts_instance_apps where id=$6::uuid and status='moving')
             returning id
           ), owner as (
             update public.yts_instance_apps a set pending_domain_id=route.id,updated_at=now()
             from route where a.id=$6::uuid
             returning a.id
           )
           select id from route",
                params![instance.id(), instance.user_id(), domain, port_of(app), generated, app_id],
            )
            .await?
            .first()
            .map(|r| str_of(r, "id").to_string());
        let Some(rid) = route_id.clone() else { return Err(Error::msg("The app is no longer changing its address")) };
        let host = instance.host(&state.db).await?;
        let cert = provision_domain_proxy(ProxyInput {
            host: &host,
            id: &rid,
            domain,
            private_ipv4: ipv4,
            public_host: ssh_host,
            target_port: port_of(app),
            aliases: false,
        })
        .await?;
        state
            .db
            .query(
                "update public.yts_instance_domains
       set status='active',certificate_name=$1,error_message=null,activated_at=now(),updated_at=now() where id=$2",
                params![cert, &rid],
            )
            .await?;
        reconfigured = true; // set first: a script stopped halfway is reverted too
        lxc_exec_script(state, instance.lxd_name(), &build_reconfigure_script(slug, domain, old_domain)?, timeout).await?;
        wait_for_https(state, domain, 180_000).await?;
        let switched = state
            .db
            .query(
                "update public.yts_instance_apps
       set domain=$1,domain_id=$2,pending_domain=null,pending_domain_id=null,status='installed',error_message=null,updated_at=now()
       where id=$3 and status='moving' and pending_domain_id=$2
       returning id",
                params![domain, &rid, app_id],
            )
            .await?;
        if switched.first().is_none() {
            return Err(Error::msg("The app was removed or reset during the address change"));
        }
        Ok(())
    }
    .await;
    if let Err(e) = outcome {
        let mut revert_note = String::new();
        if reconfigured {
            let reverted = match build_reconfigure_script(slug, old_domain, domain) {
                Ok(script) => lxc_exec_script(state, instance.lxd_name(), &script, timeout).await,
                Err(e) => Err(e),
            };
            if let Err(revert_error) = reverted {
                tracing::error!("App address revert failed {app_id}: {revert_error}");
                revert_note = format!(" The app settings could not be set back to {old_domain}: change the address again or contact support.");
            }
        }
        if let Some(rid) = &route_id {
            let _ = remove_app_route(state, Some(rid)).await;
        }
        let text = if e.code() == "23505" { format!("{domain} is already used") } else { message(&e) };
        let _ = state
            .db
            .query(
                "update public.yts_instance_apps
         set status='installed',pending_domain=null,pending_domain_id=null,error_message=$1,updated_at=now()
         where id=$2 and status='moving'",
                params![js_slice(&format!("Address change failed, {old_domain} is kept: {text}.{revert_note}"), 2000), app_id],
            )
            .await;
        let _ = record_instance_event(
            &state.db,
            instance,
            "error",
            &format!("{name} address change failed"),
            json!({ "app": slug, "to": domain, "error": js_slice(&format!("{text}{revert_note}"), 500) }),
        )
        .await;
        return;
    }
    // The switch is saved: nothing below may undo it.
    let _ = record_instance_event(&state.db, instance, "info", &format!("{name} moved to {domain}"), json!({ "app": slug, "from": old_domain, "to": domain }))
        .await;
    if let Err(e) = remove_app_route(state, nonempty(app, "domainId")).await {
        let _ = record_instance_event(
            &state.db,
            instance,
            "warning",
            &format!("{old_domain} could not be removed after the address change"),
            json!({ "app": slug, "error": js_slice(&message(&e), 500) }),
        )
        .await;
    }
}

/// Address changes cut by a restart: settings set back, new route removed, app kept on its
/// previous address.
pub async fn recover_interrupted_moves(state: &AppState) -> Result<()> {
    let active: Vec<String> = ACTIVE_MOVES.lock().unwrap_or_else(|p| p.into_inner()).iter().cloned().collect();
    let stale = state
        .db
        .query(
            &format!(
                "update public.yts_instance_apps
     set updated_at=now()
     where status='moving' and updated_at < now() - make_interval(mins => $1::integer)
       and not (id = any($2::uuid[]))
     returning {COLUMNS},{PENDING_COLUMNS}"
            ),
            params![MOVE_STALE_MINUTES, P::array(&active)],
        )
        .await?;
    for app in &stale.rows {
        let app_id = str_of(app, "id");
        let slug = str_of(app, "slug");
        let _heartbeat = start_move_heartbeat(state, app_id);
        let mut note = String::new();
        let instance = worker_instance(state, str_of(app, "instanceId")).await;
        if let Some(pending) = nonempty(app, "pendingDomain")
            && has_recipe(slug)
        {
            match instance.as_ref().filter(|i| str_of(i, "status") == "running") {
                Some(i) => {
                    let minutes = find_app(slug).map(|c| c.install_minutes).unwrap_or(15);
                    let reverted = match build_reconfigure_script(slug, str_of(app, "domain"), pending) {
                        Ok(script) => lxc_exec_script(state, str_of(i, "lxdName"), &script, (minutes + 10) * 60_000).await,
                        Err(e) => Err(e),
                    };
                    if let Err(e) = reverted {
                        tracing::error!("App address revert failed {app_id}: {e}");
                        note = " Its settings could not be set back: change the address again if it does not answer.".into();
                    }
                }
                None => note = " Start the server and change the address again if the app does not answer.".into(),
            }
        }
        if let Err(e) = remove_app_route(state, nonempty(app, "pendingDomainId")).await {
            tracing::error!("Removal of an interrupted app route failed {app_id}: {e}");
        }
        state
            .db
            .query(
                "update public.yts_instance_apps
         set status='installed',pending_domain=null,pending_domain_id=null,updated_at=now(),error_message=$2
         where id=$1 and status='moving'",
                params![app_id, format!("The address change was interrupted. The app keeps {}.{note}", str_of(app, "domain"))],
            )
            .await?;
        if let Some(i) = &instance {
            let name = find_app(slug).map(|c| c.name.as_str()).unwrap_or(slug);
            let _ = record_instance_event(
                &state.db,
                &owner(str_of(i, "id"), str_of(i, "userId"), nonempty(i, "orderId")),
                "warning",
                &format!("{name} address change interrupted"),
                json!({ "app": slug, "to": app.get("pendingDomain") }),
            )
            .await;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // tests/app-catalog.test.ts: the order check refuses an app that does not fit.
    #[test]
    fn eligibility() {
        let r = |code: &str| crate::catalog::plan_resources(code).unwrap();
        let t1g = r("t1g");
        let t8g = r("t8g");
        let t512 = r("t512");
        assert!(check_app_eligibility("supabase", "Ubuntu 24.04 LTS", t1g.ram_mb, t1g.disk_gb, None).is_err());
        assert!(check_app_eligibility("supabase", "Alpine 3.23", t8g.ram_mb, t8g.disk_gb, None).is_err());
        assert!(check_app_eligibility("nope", "Ubuntu 24.04 LTS", t8g.ram_mb, t8g.disk_gb, None).is_err());
        assert!(check_app_eligibility("uptime-kuma", "Debian 13", t512.ram_mb, t512.disk_gb, None).is_ok());
    }

    #[test]
    fn log_tail_leaves_out_secrets() {
        assert_eq!(filter_log_tail("ok\nDB_PASSWORD=x\nAPI token: y\napi_key=z\nPassphrase\ndone\n"), "ok\ndone");
    }

    #[test]
    fn domain_change_schema() {
        let id = "00000000-0000-4000-8000-000000000000";
        assert_eq!(parse_domain_change(&json!({ "id": id, "action": "x" })).unwrap_err(), "Invalid input: expected \"domain\"");
        assert_eq!(parse_domain_change(&json!({ "id": id, "action": "domain", "free": false })).unwrap_err(), "Invalid input: expected true");
        assert_eq!(
            parse_domain_change(&json!({ "id": id, "action": "domain", "free": true, "domain": 5 })).unwrap_err(),
            "Invalid input: expected string, received number"
        );
        assert!(parse_domain_change(&json!({ "id": id, "action": "domain", "free": true, "domain": "  " })).is_ok());
        assert_eq!(parse_domain_change(&json!({ "id": 1 })).unwrap_err(), "Invalid input: expected string, received number");
        assert_eq!(parse_domain_change(&json!("x")).unwrap_err(), "Invalid input: expected object, received string");
        assert_eq!(parse_domain_change(&json!({ "id": id, "action": "domain" })).unwrap_err(), "Enter your own domain");
        assert_eq!(parse_domain_change(&json!({ "id": id, "action": "domain", "domain": "a.com" })).unwrap().2.as_deref(), Some("a.com"));
    }
}
