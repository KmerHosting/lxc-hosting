//! Reseller VPS pools (src/lib/server/reseller-pools.ts). Called only by the dash through the
//! signed internal gateway (routes/internal.rs). A pool VPS goes through the normal order ->
//! allocation -> provisioning job path, without any ledger entry or billing document: the pool is
//! billed in the dash.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Value, json};

use crate::capacity::{release_allocation, reserve_allocation};
use crate::db::Db;
use crate::domain_proxy::remove_instance_domain_proxies;
use crate::error::{Error, Result};
use crate::instance_access::{Owned, record_instance_event};
use crate::jobs::queue_provision_job;
use crate::lxd::{delete_managed_instance, get_lxd_instance, map_lxd_status, perform_instance_action, set_pending_root_password};
use crate::params;
use crate::reconcile::allocate_short_instance_name;
use crate::state::AppState;
use crate::util::{js_string, str_of};

pub const POOL_VPS_PLAN: &str = "rv-vps";
pub const POOL_VPS_MIN_RAM_MB: i64 = 512;
pub const POOL_STATUSES: [&str; 3] = ["active", "suspended", "cancelled"];
/// Pool VPS of a cancelled pool are deleted this long after the cancellation, by the billing cycle.
pub const CANCELLED_POOL_DELETE_DAYS: i64 = 30;

/// `{ status, body }`.
pub type PoolResult = (u16, Value);

fn fail(status: u16, code: &str, message: &str) -> PoolResult {
    (status, json!({ "error": { "code": code, "message": message } }))
}

/// `String(value ?? "").trim()`
pub fn clean(value: Option<&Value>) -> String {
    js_string(value).trim().to_string()
}

/// `/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i`
fn is_uuid_shape(value: &str) -> bool {
    let b = value.as_bytes();
    b.len() == 36 && b.iter().enumerate().all(|(i, c)| if matches!(i, 8 | 13 | 18 | 23) { *c == b'-' } else { c.is_ascii_hexdigit() })
}

/// `Number.isInteger(Number(value)) && min <= n <= max`
fn positive_int(value: Option<&Value>, min: i64, max: i64) -> Option<i64> {
    let n = match value {
        None => f64::NAN,
        Some(v) => crate::zod::js_number(v),
    };
    (n.is_finite() && n.fract() == 0.0 && n >= min as f64 && n <= max as f64).then_some(n as i64)
}

/// `/^[a-z0-9][a-z0-9-]{1,N}$/`
fn is_slug(value: &str, max_rest: usize) -> bool {
    let b = value.as_bytes();
    b.len() >= 2
        && b.len() <= max_rest + 1
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b[1..].iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

static EMAIL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[^@\s]+@[^@\s]+\.[^@\s]+$").expect("email"));
static SSH_KEY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(ssh-|ecdsa-|sk-)[a-z0-9@.-]+ [A-Za-z0-9+/=]+( [^\r\n]*)?$").expect("ssh key"));

// Orders that hold pool resources: provisioning or running.
const HOLDING_ORDER: &str = "o.status in ('paid','provisioning','active')";
const POOL_COLUMNS: &str = r#"p.id,p.user_id as "userId",p.plan_code as "planCode",p.vcpu,p.ram_mb as "ramMb",p.disk_gb as "diskGb",
  p.max_vps as "maxVps",p.traffic_tb as "trafficTb",p.status,p.dash_order_id as "dashOrderId",p.created_at as "createdAt""#;

#[derive(Clone, Copy, Default)]
struct Usage {
    vcpu: f64,
    ram_mb: f64,
    disk_gb: f64,
    vps: f64,
}

async fn pool_usage(db: &Db, pool_id: &str) -> Result<Usage> {
    let result = db
        .query(
            &format!(
                r#"select coalesce(sum(o.vcpu),0)::text as vcpu,coalesce(sum(o.ram_mb),0)::text as "ramMb",
            coalesce(sum(o.disk_gb),0)::text as "diskGb",count(*)::text as vps
     from public.yts_orders o where o.pool_id=$1 and {HOLDING_ORDER}"#
            ),
            params![pool_id],
        )
        .await?;
    let row = result.first().cloned().unwrap_or(Value::Null);
    let n = |k: &str| row.get(k).map(crate::zod::js_number).filter(|v| !v.is_nan()).unwrap_or(0.0);
    Ok(Usage { vcpu: n("vcpu"), ram_mb: n("ramMb"), disk_gb: n("diskGb"), vps: n("vps") })
}

fn with_quotas(pool: &Value, used: Usage) -> Value {
    let n = |k: &str| crate::util::num_of(pool, k);
    let num = crate::util::num;
    crate::util::merge(
        pool.clone(),
        json!({
            "used": { "vcpu": num(used.vcpu), "ramMb": num(used.ram_mb), "diskGb": num(used.disk_gb), "vps": num(used.vps) },
            "free": {
                "vcpu": num((n("vcpu") - used.vcpu).max(0.0)),
                "ramMb": num((n("ramMb") - used.ram_mb).max(0.0)),
                "diskGb": num((n("diskGb") - used.disk_gb).max(0.0)),
                "vps": num((n("maxVps") - used.vps).max(0.0)),
            },
        }),
    )
}

/// POST /pools: called when the admin activates a Reseller VPS order in the dash. Idempotent on dashOrderId.
pub async fn create_pool(state: &AppState, user_id: &str, body: &Value) -> Result<PoolResult> {
    let dash_order_id = clean(body.get("dashOrderId"));
    let plan_code = clean(body.get("planCode")).to_lowercase();
    let empty = json!({});
    let quotas = body.get("quotas").filter(|q| q.is_object() || q.is_array()).unwrap_or(&empty);
    let vcpu = positive_int(quotas.get("vcpu"), 1, 1_000_000);
    let ram_mb = positive_int(quotas.get("ramMb"), POOL_VPS_MIN_RAM_MB, 1_000_000);
    let disk_gb = positive_int(quotas.get("diskGb"), 1, 1_000_000);
    let max_vps = positive_int(quotas.get("maxVps"), 1, 1_000_000);
    let traffic_tb = positive_int(quotas.get("trafficTb"), 0, 1_000_000);
    if dash_order_id.is_empty() || crate::zod::len16(&dash_order_id) > 100 {
        return Ok(fail(400, "invalid_request", "dashOrderId is required."));
    }
    if !is_slug(&plan_code, 39) {
        return Ok(fail(400, "invalid_request", "planCode is invalid."));
    }
    let (Some(vcpu), Some(ram_mb), Some(disk_gb), Some(max_vps), Some(traffic_tb)) = (vcpu, ram_mb, disk_gb, max_vps, traffic_tb) else {
        return Ok(fail(400, "invalid_quotas", "quotas needs whole numbers: vcpu, ramMb (>= 512), diskGb, maxVps, trafficTb."));
    };
    let client = state.db.connect_client().await?;
    loop {
        let existing = client.query(&format!("select {POOL_COLUMNS} from public.reseller_pools p where p.dash_order_id=$1"), params![&dash_order_id]).await?;
        if let Some(pool) = existing.first() {
            if str_of(pool, "userId") != user_id {
                return Ok(fail(409, "conflict", "This dash order belongs to another pool owner."));
            }
            let used = pool_usage(&client, str_of(pool, "id")).await?;
            return Ok((200, json!({ "pool": with_quotas(pool, used) })));
        }
        // The partner may never have opened the LXC portal: create the LXC account from the dash data.
        let user = client.query("select 1 from public.yts_users where id=$1", params![user_id]).await?;
        if user.first().is_none() {
            let email = clean(body.get("email")).to_lowercase();
            if !EMAIL.is_match(&email) {
                return Ok(fail(404, "user_not_found", "No LXC account for this user. Send email to create it."));
            }
            let full_name = clean(body.get("fullName"));
            let name = if full_name.is_empty() { email.split('@').next().unwrap_or("").to_string() } else { full_name };
            if let Err(e) = client
                .query(
                    "insert into public.yts_users(id,email,full_name,email_verified_at,session_version)
         values ($1,$2,$3,now(),0) on conflict (id) do nothing",
                    params![user_id, &email, name],
                )
                .await
            {
                if e.code() == "23505" {
                    return Ok(fail(409, "conflict", "This email belongs to another LXC account."));
                }
                return Err(e.into());
            }
        }
        let inserted = client
            .query(
                &format!(
                    "insert into public.reseller_pools as p (user_id,plan_code,vcpu,ram_mb,disk_gb,max_vps,traffic_tb,dash_order_id)
     values ($1,$2,$3,$4,$5,$6,$7,$8)
     on conflict (dash_order_id) do nothing
     returning {POOL_COLUMNS}"
                ),
                params![user_id, &plan_code, vcpu, ram_mb, disk_gb, max_vps, traffic_tb, &dash_order_id],
            )
            .await?;
        // Lost a race with the same dashOrderId: answer with the stored pool.
        if let Some(pool) = inserted.first() {
            return Ok((201, json!({ "pool": with_quotas(pool, Usage::default()) })));
        }
    }
}

/// GET /pools: the user's pools, with used and free quotas and their VPS.
pub async fn list_pools(state: &AppState, user_id: &str) -> Result<PoolResult> {
    let client = state.db.connect_client().await?;
    let pools =
        client.query(&format!("select {POOL_COLUMNS} from public.reseller_pools p where p.user_id=$1 order by p.created_at desc"), params![user_id]).await?;
    let instances = client
        .query(
            r#"select o.pool_id as "poolId",i.id,o.id as "orderId",coalesce(i.hostname,o.hostname) as hostname,
            coalesce(i.status,case when o.status in ('paid','provisioning') then 'deploying' else 'failed' end) as status,
            coalesce(i.distribution,o.distribution) as distribution,o.vcpu,o.ram_mb as "ramMb",o.disk_gb as "diskGb",
            i.ssh_host as "sshHost",i.ssh_port as "sshPort",i.ipv6,case when o.provisioning_error is not null then 'The server could not be created.' end as "provisioningError",o.created_at as "createdAt"
     from public.yts_orders o
     join public.reseller_pools p on p.id=o.pool_id
     left join public.yts_instances i on i.order_id=o.id
     -- Failed ones stay listed (and deletable) until deleted; they hold no resources.
     where p.user_id=$1 and o.status <> 'cancelled' and coalesce(i.status,'') <> 'deleted'
     order by o.created_at"#,
            params![user_id],
        )
        .await?;
    let mut result = Vec::new();
    for pool in &pools.rows {
        let id = str_of(pool, "id");
        let used = pool_usage(&client, id).await?;
        let own: Vec<Value> = instances.rows.iter().filter(|r| str_of(r, "poolId") == id).cloned().collect();
        result.push(crate::util::merge(with_quotas(pool, used), json!({ "instances": own })));
    }
    Ok((200, json!({ "pools": result })))
}

/// POST /pools/:id/instances: creates a VPS from the pool's free resources, without any charge.
pub async fn create_pool_instance(state: &AppState, user_id: &str, pool_id: &str, body: &Value) -> Result<PoolResult> {
    let hostname = clean(body.get("hostname")).to_lowercase();
    let distro = clean(body.get("distro"));
    let ram_mb = positive_int(body.get("ramMb"), POOL_VPS_MIN_RAM_MB, 1_000_000);
    let vcpu = positive_int(body.get("vcpu"), 1, 64);
    let disk_gb = positive_int(body.get("diskGb"), 5, 2000);
    let root_password = match body.get("rootPassword") {
        None | Some(Value::Null) => String::new(),
        v => js_string(v),
    };
    let ssh_key = clean(body.get("sshKey"));
    if !is_slug(&hostname, 47) {
        return Ok(fail(400, "invalid_hostname", "Use 2-48 lowercase letters, numbers or hyphens."));
    }
    if !crate::catalog::is_supported_distribution(&distro) {
        return Ok(fail(400, "unsupported_distribution", "Unsupported Linux distribution."));
    }
    if crate::system_images::is_unavailable(&distro) {
        return Ok(fail(409, "distribution_unavailable", crate::customer_text::SYSTEM_UNAVAILABLE));
    }
    let (Some(ram_mb), Some(vcpu), Some(disk_gb)) = (ram_mb, vcpu, disk_gb) else {
        return Ok(fail(400, "invalid_size", "ramMb (>= 512), vcpu (>= 1) and diskGb (>= 5) must be whole numbers."));
    };
    let password_len = crate::zod::len16(&root_password);
    if !root_password.is_empty() && (!(10..=128).contains(&password_len) || root_password.contains(['\r', '\n'])) {
        return Ok(fail(400, "invalid_password", "Use a password containing 10 to 128 characters without line breaks."));
    }
    if !ssh_key.is_empty() && (crate::zod::len16(&ssh_key) > 2000 || ssh_key.contains(['\r', '\n']) || !SSH_KEY.is_match(&ssh_key)) {
        return Ok(fail(400, "invalid_ssh_key", "Enter one OpenSSH public key."));
    }
    let asked_key = clean(body.get("idempotencyKey"));
    let idempotency_key = if is_uuid_shape(&asked_key) { asked_key } else { uuid::Uuid::new_v4().to_string() };
    let duplicate = state
        .db
        .query(
            "select id,status from public.yts_orders where user_id=$1 and idempotency_key=$2 and pool_id=$3 limit 1",
            params![user_id, &idempotency_key, pool_id],
        )
        .await?;
    if let Some(row) = duplicate.first() {
        return Ok((200, json!({ "orderId": row.get("id"), "status": row.get("status") })));
    }
    // Pool VPS go to the default host (no host choice through the dash gateway yet).
    let host_id = crate::hosts::default_host(&state.db).await?.id.clone();
    let client = state.db.connect_client().await?;
    client.begin().await?;
    let created: Result<std::result::Result<(String, String), PoolResult>> = async {
        let pool = client.query(&format!("select {POOL_COLUMNS} from public.reseller_pools p where p.id=$1 and p.user_id=$2 for update"), params![pool_id, user_id]).await?;
        let Some(pool) = pool.into_first() else { return Ok(Err(fail(404, "pool_not_found", "Pool not found."))) };
        if str_of(&pool, "status") != "active" {
            return Ok(Err(fail(409, "pool_inactive", "This pool is not active.")));
        }
        let used = pool_usage(&client, str_of(&pool, "id")).await?;
        let n = |k: &str| crate::util::num_of(&pool, k);
        if used.vps + 1.0 > n("maxVps") {
            return Ok(Err(fail(409, "pool_vps_limit", "The pool has no VPS left.")));
        }
        if used.vcpu + vcpu as f64 > n("vcpu") || used.ram_mb + ram_mb as f64 > n("ramMb") || used.disk_gb + disk_gb as f64 > n("diskGb") {
            return Ok(Err(fail(409, "pool_quota_exceeded", "Not enough free resources in this pool.")));
        }
        let name = allocate_short_instance_name(&client, Some(&hostname)).await?;
        let order = client
            .query(
                "insert into public.yts_orders
        (user_id,plan_code,region,distribution,hostname,ssh_public_key,amount,idempotency_key,payment_mode,billing_snapshot,host_id,billing_months,managed,pool_id,vcpu,ram_mb,disk_gb,status,paid_at)
       values ($1,$2,'FR',$3,$4,$5,0,$6,'credit','{}'::jsonb,$7,1,false,$8,$9,$10,$11,'paid',now()) returning id",
                params![
                    user_id,
                    POOL_VPS_PLAN,
                    &distro,
                    &name,
                    Some(ssh_key.clone()).filter(|k| !k.is_empty()),
                    &idempotency_key,
                    &host_id,
                    str_of(&pool, "id"),
                    vcpu,
                    ram_mb,
                    disk_gb
                ],
            )
            .await?;
        let order_id = order.first().map(|r| str_of(r, "id").to_string()).unwrap_or_default();
        reserve_allocation(&client, &order_id, POOL_VPS_PLAN, &host_id).await?;
        queue_provision_job(&client, &order_id, false).await?;
        Ok(Ok((order_id, name)))
    }
    .await;
    match created {
        Ok(Ok((order_id, name))) => {
            client.commit().await?;
            // Kept in memory only, applied by the provisioning job (passwords are never stored).
            if !root_password.is_empty() {
                set_pending_root_password(state, &order_id, &root_password);
            }
            Ok((202, json!({ "orderId": order_id, "hostname": name, "status": "deploying" })))
        }
        Ok(Err(refused)) => {
            client.rollback().await;
            Ok(refused)
        }
        Err(e) => {
            client.rollback().await;
            if e.is("CapacityError") {
                return Ok(fail(409, "host_full", &e.message));
            }
            if e.code() == "23505" {
                return Ok(fail(409, "conflict", "This VPS is already being created."));
            }
            Err(e)
        }
    }
}

/// DELETE /pools/:id/instances/:instanceId: deletes the VPS and gives its resources back to the pool.
pub async fn delete_pool_instance(state: &AppState, user_id: &str, pool_id: &str, instance_id: &str) -> Result<PoolResult> {
    let found = state
        .db
        .query(
            r#"select i.id,i.user_id as "userId",i.order_id as "orderId",i.lxd_name as "lxdName",i.ssh_port as "sshPort",i.status
     from public.yts_instances i where i.id=$1 and i.user_id=$2 and i.pool_id=$3 and i.status <> 'deleted'"#,
            params![instance_id, user_id, pool_id],
        )
        .await?;
    let Some(row) = found.into_first() else { return Ok(fail(404, "instance_not_found", "Instance not found.")) };
    let instance = Owned(row);
    if instance.status() == "deploying" {
        return Ok(fail(409, "operation_in_progress", "Wait until the VPS has finished deploying."));
    }
    let Some(_guard) = state.instance_operation_in_rescue(instance.id()) else {
        return Ok(fail(409, "operation_in_progress", "Another action is already in progress."));
    };
    crate::rescue::end_before(state, instance.id(), crate::rescue::End::Deletion).await?;
    // A host that does not answer is an error, not a missing VPS: nothing is removed or released.
    let host = instance.host(&state.db).await?;
    let exists = get_lxd_instance(&host, instance.lxd_name()).await?.is_some();
    remove_instance_domain_proxies(state, instance.id()).await?;
    if let Err(e) = state.db.query("delete from public.yts_instance_apps where instance_id=$1", params![instance.id()]).await
        && e.code() != "42P01"
    {
        return Err(e.into());
    }
    if exists {
        delete_managed_instance(&host, instance.lxd_name(), instance.i("sshPort")).await?;
    }
    let client = state.db.connect_client().await?;
    client.begin().await?;
    let done: Result<()> = async {
        client.query("select set_config('yts.explicit_instance_delete','on',true)", params![]).await?;
        client.query("update public.yts_instances set status='deleted',updated_at=now() where id=$1", params![instance.id()]).await?;
        if let Some(order_id) = instance.order_id() {
            release_allocation(&client, order_id).await?;
            client.query("update public.yts_orders set status='cancelled',updated_at=now() where id=$1", params![order_id]).await?;
        }
        Ok(())
    }
    .await;
    match done {
        Ok(()) => client.commit().await?,
        Err(e) => {
            client.rollback().await;
            return Err(e);
        }
    }
    let _ = record_instance_event(&state.db, &instance, "warning", "Pool VPS deleted", json!({})).await;
    Ok((200, json!({ "ok": true })))
}

/// POST /pools/:id/status {status}: the dash follows its reseller order (renewal, suspension, end).
/// suspended and cancelled stop every running VPS of the pool; nothing is started on reactivation.
/// A cancelled pool is final; its VPS are deleted 30 days later. Idempotent; answers 502 while a VPS
/// could not be stopped and 409 `pool_vps_deploying` while one is still deploying, so the dash retries.
pub async fn set_pool_status(state: &AppState, user_id: &str, pool_id: &str, body: &Value) -> Result<PoolResult> {
    let status = clean(body.get("status"));
    if !POOL_STATUSES.contains(&status.as_str()) {
        return Ok(fail(400, "invalid_status", "status must be active, suspended or cancelled."));
    }
    let client = state.db.connect_client().await?;
    client.begin().await?;
    let updated: Result<std::result::Result<Value, PoolResult>> = async {
        let found = client
            .query(&format!("select {POOL_COLUMNS} from public.reseller_pools p where p.id=$1 and p.user_id=$2 for update"), params![pool_id, user_id])
            .await?;
        let Some(mut pool) = found.into_first() else { return Ok(Err(fail(404, "pool_not_found", "Pool not found."))) };
        if str_of(&pool, "status") == "cancelled" && status != "cancelled" {
            return Ok(Err(fail(409, "pool_cancelled", "This pool is cancelled.")));
        }
        if str_of(&pool, "status") != status {
            let changed = client
                .query(
                    &format!("update public.reseller_pools p set status=$2, updated_at=now() where p.id=$1 returning {POOL_COLUMNS}"),
                    params![pool_id, &status],
                )
                .await?;
            pool = changed.into_first().unwrap_or(Value::Null);
        }
        if status == "cancelled" {
            // The DB guard blocks a jump to cancelled unless it is told that it is explicit.
            client.query("select set_config('yts.explicit_instance_delete','on',true)", params![]).await?;
            client
                .query(
                    "update public.yts_instances
         set billing_status='cancelled', suspended_at=coalesce(suspended_at,now()),
             delete_at=coalesce(delete_at, now() + make_interval(days => $2::int)), updated_at=now()
         where pool_id=$1 and status <> 'deleted'",
                    params![pool_id, CANCELLED_POOL_DELETE_DAYS],
                )
                .await?;
        }
        Ok(Ok(pool))
    }
    .await;
    let pool = match updated {
        Ok(Ok(pool)) => {
            client.commit().await?;
            pool
        }
        Ok(Err(refused)) => {
            client.rollback().await;
            return Ok(refused);
        }
        Err(e) => {
            client.rollback().await;
            return Err(e);
        }
    };
    drop(client);
    if status == "active" {
        return Ok((200, json!({ "pool": pool, "stopped": 0 })));
    }
    let instances = state
        .db
        .query(
            r#"select i.id,i.user_id as "userId",i.order_id as "orderId",i.lxd_name as "lxdName",i.status
     from public.yts_instances i where i.pool_id=$1 and i.status <> 'deleted'"#,
            params![pool_id],
        )
        .await?;
    let deploying = state
        .db
        .query(
            "select count(*)::text as count from public.yts_orders o
     where o.pool_id=$1 and o.status in ('paid','provisioning')
       and not exists (select 1 from public.yts_instances i where i.order_id=o.id and i.status <> 'deploying')",
            params![pool_id],
        )
        .await?;
    let mut stopped = 0;
    let mut failed = 0;
    for row in instances.rows {
        let instance = Owned(row);
        if instance.status() == "deploying" {
            continue;
        }
        let Some(_guard) = state.instance_operation_in_rescue(instance.id()) else {
            failed += 1;
            continue;
        };
        let outcome: Result<()> = async {
            crate::rescue::end_before(state, instance.id(), crate::rescue::End::Billing).await?;
            let host = instance.host(&state.db).await?;
            let runtime = get_lxd_instance(&host, instance.lxd_name()).await.ok().flatten();
            let current = runtime.as_ref().map(|r| map_lxd_status(r.get("status").and_then(Value::as_str))).unwrap_or("stopped");
            if matches!(current, "running" | "frozen") {
                perform_instance_action(&host, instance.lxd_name(), "stop").await?;
                stopped += 1;
            }
            if instance.status() != "stopped" {
                state
                    .db
                    .query("update public.yts_instances set status='stopped', updated_at=now() where id=$1 and status <> 'deleted'", params![instance.id()])
                    .await?;
            }
            let message = if status == "cancelled" { "Pool cancelled: VPS stopped" } else { "Pool suspended: VPS stopped" };
            let _ = record_instance_event(&state.db, &instance, "warning", message, json!({})).await;
            Ok(())
        }
        .await;
        if let Err(e) = outcome {
            tracing::error!("Pool VPS stop failed {}: {e}", instance.id());
            failed += 1;
        }
    }
    if failed > 0 {
        return Ok(fail(502, "pool_stop_failed", &format!("{failed} VPS could not be stopped yet.")));
    }
    let still = deploying.first().map(|r| crate::zod::js_number(r.get("count").unwrap_or(&Value::Null))).unwrap_or(0.0);
    if still > 0.0 {
        return Ok(fail(409, "pool_vps_deploying", "A VPS of this pool is still deploying; try again later."));
    }
    Ok((200, json!({ "pool": pool, "stopped": stopped })))
}

#[allow(dead_code)]
fn _assert_error_type(_: Error) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validators_match_the_typescript_rules() {
        assert_eq!(positive_int(Some(&json!("512")), 512, 1_000_000), Some(512));
        assert_eq!(positive_int(Some(&json!(511)), 512, 1_000_000), None);
        assert_eq!(positive_int(Some(&json!(1.5)), 1, 10), None);
        assert_eq!(positive_int(Some(&Value::Null), 0, 10), Some(0));
        assert_eq!(positive_int(None, 0, 10), None);
        assert!(is_slug("rv-pro", 39));
        assert!(!is_slug("-rv", 39));
        assert!(SSH_KEY.is_match("ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIA me@host"));
        assert!(!SSH_KEY.is_match("rsa AAAA"));
        assert_eq!(clean(Some(&json!({ "a": 1 }))), "[object Object]");
        assert!(is_uuid_shape("6F1C2B9A-8E4D-1F30-02AB-45CD00000000"));
    }
}
