//! Database Hosting on the LXC host (src/lib/server/databases.ts). A database is an LXC server like
//! the others (same order, credit, invoices, renewals, suspension and deletion), on a db-* plan,
//! with one engine installed once the container runs. It is published at db.kmerhosting.com:<public
//! port> over TLS; the public port is the server's slot port + 10000. Who may connect is enforced
//! on the host by the nftables table "kmh_db", rebuilt from the database rows.

use std::collections::HashSet;
use std::process::Stdio;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};

use crate::catalog::{catalog, find_database_plan};
use crate::database_engines::{
    EngineContext, TLS_DIR, backup_extension, backup_script, connection_string, engine_port, install_script, new_sqld_credentials, reset_password_script,
    restore_script, sqld_key_script, tls_reload_script,
};
use crate::db::P;
use crate::domain_proxy::is_ip;
use crate::error::{Error, Result};
use crate::lxd::{LXD_PROJECT, exec_file, run_lxc};
use crate::params;
use crate::state::AppState;
use crate::util::{js_number_string, js_slice, num_of, str_of, truthy};

pub const DB_PORT_OFFSET: i64 = 10_000;
const WORKER_INTERVAL: Duration = Duration::from_secs(15);
const MAX_SETUP_ATTEMPTS: i64 = 3;
const LXC_TIMEOUT: u64 = 120_000;

fn state_dir() -> String {
    crate::config::env("YTS_DB_STATE_DIR").unwrap_or_else(|| "/var/lib/lxc.kmerhosting.com/databases".into())
}
fn backup_dir() -> String {
    format!("{}/backups", state_dir())
}
fn self_signed_dir() -> String {
    format!("{}/tls", state_dir())
}
fn hostname() -> &'static str {
    &catalog().database_hostname
}
fn le_dir() -> String {
    format!("/etc/letsencrypt/live/{}", hostname())
}
fn acme_root() -> String {
    crate::config::env("YTS_ACME_WEBROOT").unwrap_or_else(|| "/var/lib/yourtinyserver/acme".into())
}
fn nginx_site() -> String {
    let dir = crate::config::env("YTS_NGINX_SITES_AVAILABLE").unwrap_or_else(|| "/etc/nginx/sites-available".into());
    format!("{dir}/kmh-db-acme.conf")
}
fn nginx_enabled() -> String {
    let dir = crate::config::env("YTS_NGINX_SITES_ENABLED").unwrap_or_else(|| "/etc/nginx/sites-enabled".into());
    format!("{dir}/kmh-db-acme.conf")
}
fn io(e: std::io::Error) -> Error {
    Error::msg(e.to_string())
}
fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

const SELECT: &str = r#"
  select d.id, d.order_id as "orderId", i.id as "instanceId", d.user_id as "userId", d.engine, d.engine_version as "engineVersion",
         d.plan_code as "planCode", d.name, d.db_user as "dbUser", d.db_password as "dbPassword",
         d.public_port as "publicPort", d.allow_any as "allowAny", d.allowlist,
         d.tls_source as "tlsSource", d.tls_fingerprint as "tlsFingerprint", d.status,
         d.error_message as "errorMessage", d.attempts, d.created_at as "createdAt",
         d.ready_at as "readyAt", d.last_backup_at as "lastBackupAt",
         i.lxd_name as "lxdName", i.status as "instanceStatus", i.billing_status as "billingStatus",
         i.auto_renew as "autoRenew", i.renews_at as "renewsAt", i.cancel_at as "cancelAt",
         coalesce(i.billing_months, o.billing_months) as "billingMonths", p.price,
         p.ram_mb as "ramMb", p.disk_gb as "diskGb", p.vcpu, o.status as "orderStatus"
  from public.yts_databases d
  join public.yts_orders o on o.id = d.order_id
  join public.yts_plans p on p.code = d.plan_code
  left join public.yts_instances i on i.order_id = d.order_id"#;

/// A row of SELECT, as JSON (the TypeScript `DatabaseRow`).
#[derive(Clone, Debug)]
pub struct DatabaseRow(pub Value);

impl DatabaseRow {
    pub fn s(&self, key: &str) -> &str {
        str_of(&self.0, key)
    }
    fn opt(&self, key: &str) -> Option<&str> {
        self.0.get(key).and_then(Value::as_str)
    }
    pub fn id(&self) -> &str {
        self.s("id")
    }
    pub fn engine(&self) -> &str {
        self.s("engine")
    }
    pub fn status(&self) -> &str {
        self.s("status")
    }
    pub fn name(&self) -> &str {
        self.s("name")
    }
    /// `row.lxdName` when truthy.
    pub fn lxd_name(&self) -> Option<&str> {
        self.opt("lxdName").filter(|v| !v.is_empty())
    }
    pub fn instance_id(&self) -> Option<&str> {
        self.opt("instanceId")
    }
    pub fn billing_status(&self) -> &str {
        self.s("billingStatus")
    }
    /// `row.publicPort` when truthy.
    pub fn public_port(&self) -> Option<i64> {
        self.0.get("publicPort").map(crate::util::to_number).filter(|p| *p != 0.0 && !p.is_nan()).map(|p| p as i64)
    }
    /// `findDatabasePlan(row.planCode)?.ramMb || 256`.
    fn plan_ram_mb(&self) -> u32 {
        find_database_plan(self.s("planCode")).map(|p| p.ram_mb).filter(|r| *r > 0).unwrap_or(256)
    }
    fn context<'a>(&'a self, password: &'a str) -> EngineContext<'a> {
        EngineContext { database: self.name(), user: self.s("dbUser"), password, ram_mb: self.plan_ram_mb(), version: None }
    }
}

pub async fn list_user_databases(state: &AppState, user_id: &str) -> Result<Vec<DatabaseRow>> {
    let sql = format!(
        "{SELECT}
     where d.user_id = $1 and coalesce(i.status, '') <> 'deleted' and o.status not in ('refunded', 'cancelled')
     order by d.created_at desc"
    );
    Ok(state.db.query(&sql, params![user_id]).await?.rows.into_iter().map(DatabaseRow).collect())
}

pub async fn get_owned_database(state: &AppState, user_id: &str, id: &str) -> Result<Option<DatabaseRow>> {
    let sql = format!("{SELECT} where d.id = $1 and d.user_id = $2 and coalesce(i.status, '') <> 'deleted' limit 1");
    Ok(state.db.query(&sql, params![id, user_id]).await?.into_first().map(DatabaseRow))
}

/// What the customer sees: connection details only once the database is ready.
pub fn public_database(row: &DatabaseRow, reveal_secret: bool) -> Value {
    let r = &row.0;
    let field = |key: &str| r.get(key).cloned().unwrap_or(Value::Null);
    let ready = row.status() == "ready" && row.public_port().is_some();
    let suspended = matches!(row.billing_status(), "suspended" | "cancelled");
    let status = if suspended {
        "suspended"
    } else if row.status() == "ready" && row.s("instanceStatus") == "stopped" {
        "stopped"
    } else {
        row.status()
    };
    let reveal = reveal_secret && ready;
    let price = if r.get("price").is_some_and(truthy) { crate::util::num(num_of(r, "price")) } else { Value::Null };
    json!({
        "id": field("id"),
        "instanceId": field("instanceId"),
        "engine": field("engine"),
        "engineVersion": field("engineVersion"),
        "planCode": field("planCode"),
        "name": field("name"),
        "status": status,
        "runtimeStatus": field("instanceStatus"),
        "errorMessage": if row.status() == "failed" { field("errorMessage") } else { Value::Null },
        "host": hostname(),
        "port": field("publicPort"),
        "database": field("name"),
        "user": if row.engine() == "sqlite" { Value::Null } else { field("dbUser") },
        "password": if reveal { field("dbPassword") } else { Value::Null },
        "connectionString": if reveal {
            json!(connection_string(row.engine(), row.name(), row.s("dbUser"), row.s("dbPassword"), hostname(), row.public_port().unwrap_or(0)))
        } else {
            Value::Null
        },
        "tls": field("tlsSource"),
        "allowAny": field("allowAny"),
        "allowlist": field("allowlist"),
        "billingStatus": field("billingStatus"),
        "autoRenew": field("autoRenew"),
        "renewsAt": field("renewsAt"),
        "cancelAt": field("cancelAt"),
        "billingMonths": field("billingMonths"),
        "price": price,
        "ramMb": field("ramMb"),
        "diskGb": field("diskGb"),
        "vcpu": field("vcpu"),
        "createdAt": field("createdAt"),
        "readyAt": field("readyAt"),
        "lastBackupAt": field("lastBackupAt"),
    })
}

pub fn random_database_password() -> String {
    // Letters and digits only: safe in every client, URL and shell without escaping.
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
    let bytes: [u8; 28] = rand::random();
    bytes.iter().map(|b| ALPHABET[usize::from(*b) % ALPHABET.len()] as char).collect()
}

// ---- Allowlist ------------------------------------------------------------------------------

/// Checks one allowlist entry (an IPv4/IPv6 address or CIDR range): its IP family, or the message.
///
/// Deliberate hardening over the TypeScript version, which split on "/" and ignored anything after
/// a second "/": such an entry ("1.2.3.4/24/<text>") passed the check and its extra text went into
/// the nftables file. Only `address` or `address/prefix` is accepted here (same message as an
/// invalid prefix), and the firewall builder applies the same check to the stored rows.
fn check_entry(entry: &str) -> std::result::Result<u8, String> {
    let mut parts = entry.split('/');
    let address = parts.next().unwrap_or("");
    let prefix = parts.next();
    let family = is_ip(address);
    if family == 0 {
        return Err(format!("{entry} is not an IP address or range"));
    }
    if let Some(prefix) = prefix {
        let digits = !prefix.is_empty() && prefix.bytes().all(|b| b.is_ascii_digit());
        // Like `Number(prefix)`: "008" is 8, and a long run of digits is simply too large.
        let bits = prefix.parse::<u32>().unwrap_or(u32::MAX);
        let (min, max) = if family == 4 { (8, 32) } else { (16, 128) };
        if !digits || bits < min || bits > max || parts.next().is_some() {
            return Err(format!("{entry}: the range is too wide or invalid"));
        }
    }
    Ok(family)
}

/// Accepts IPv4/IPv6 addresses and CIDR ranges; returns them (trimmed, without duplicates), or an
/// error message.
pub fn parse_allowlist<S: AsRef<str>>(entries: &[S]) -> std::result::Result<Vec<String>, String> {
    let mut list: Vec<String> = Vec::new();
    for raw in entries {
        let entry = raw.as_ref().trim();
        if entry.is_empty() {
            continue;
        }
        check_entry(entry)?;
        if !list.iter().any(|e| e == entry) {
            list.push(entry.to_string());
        }
    }
    if list.len() > 50 {
        return Err("Up to 50 addresses or ranges".into());
    }
    Ok(list)
}

// ---- Host commands --------------------------------------------------------------------------

/// Keeps the last `max` UTF-16 units of the text (`output.slice(-8000)`), on char boundaries.
fn keep_tail(text: &mut String, max: usize) {
    let units = crate::zod::len16(text);
    if units <= max {
        return;
    }
    let mut to_drop = units - max;
    let mut cut = text.len();
    for (index, ch) in text.char_indices() {
        if to_drop == 0 {
            cut = index;
            break;
        }
        to_drop = to_drop.saturating_sub(ch.len_utf16());
    }
    text.drain(..cut);
}

async fn pump<R: AsyncRead + Unpin>(mut pipe: R, output: &Mutex<String>) {
    let mut buffer = [0u8; 8192];
    while let Ok(n) = pipe.read(&mut buffer).await {
        if n == 0 {
            break;
        }
        let mut text = output.lock().unwrap_or_else(|p| p.into_inner());
        text.push_str(&String::from_utf8_lossy(&buffer[..n]));
        keep_tail(&mut text, 8000);
    }
}

/// Runs a shell script inside the container, fed on stdin (`lxc exec NAME -- bash -s`). The
/// script never goes through a host shell; the container name is one argument.
pub async fn exec_in_container(lxd_name: &str, script: &str, timeout_ms: u64) -> Result<String> {
    if crate::config::test_mode() {
        return Err(crate::lxd::test_mode_refusal("lxc exec").into());
    }
    let mut child = tokio::process::Command::new("lxc")
        .args(["exec", lxd_name, "--project", LXD_PROJECT, "--", "bash", "-s"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(io)?;
    let mut stdin = child.stdin.take().ok_or_else(|| Error::msg("no stdin"))?;
    let stdout = child.stdout.take().ok_or_else(|| Error::msg("no stdout"))?;
    let stderr = child.stderr.take().ok_or_else(|| Error::msg("no stderr"))?;
    let script = script.as_bytes().to_vec();
    let output = Mutex::new(String::new());
    let run = async {
        let feed = async move {
            let _ = stdin.write_all(&script).await;
            let _ = stdin.shutdown().await;
        };
        tokio::join!(feed, pump(stdout, &output), pump(stderr, &output));
        child.wait().await
    };
    // On timeout the future is dropped, which drops the child: kill_on_drop sends SIGKILL.
    let status = match tokio::time::timeout(Duration::from_millis(timeout_ms), run).await {
        Err(_) => return Err(Error::msg("The database command timed out")),
        Ok(status) => status.map_err(io)?,
    };
    let output = output.into_inner().unwrap_or_else(|p| p.into_inner());
    if status.success() {
        return Ok(output);
    }
    let lines: Vec<&str> = output.trim().split('\n').collect();
    let tail = lines[lines.len().saturating_sub(6)..].join("\n");
    let code = status.code().map(|c| c.to_string()).unwrap_or_else(|| "null".into());
    Err(Error::msg(if tail.is_empty() { format!("exit {code}") } else { tail }))
}

async fn exists(path: &str) -> bool {
    tokio::fs::metadata(path).await.is_ok()
}

#[cfg(unix)]
async fn private_dir(path: &str) {
    use std::os::unix::fs::PermissionsExt;
    let _ = tokio::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).await;
}

// ---- LXD profiles ---------------------------------------------------------------------------

/// Creates the plan's LXD profile ("DB Starter" etc.) from "LXC 512" the first time it is used.
pub async fn ensure_database_profile(host: &crate::hosts::Host, plan_code: &str, profile: &str) -> Result<()> {
    let Some(plan) = find_database_plan(plan_code) else { return Ok(()) };
    let shown = run_lxc(host, &strings(&["profile", "show", profile, "--project", LXD_PROJECT]), LXC_TIMEOUT).await;
    if !shown.is_ok_and(|out| !out.stdout.is_empty()) {
        run_lxc(host, &strings(&["profile", "copy", "LXC 512", profile, "--project", LXD_PROJECT]), LXC_TIMEOUT).await?;
    }
    let settings = [
        ("limits.memory", format!("{}MiB", plan.ram_mb)),
        ("limits.cpu", plan.vcpu.to_string()),
        ("user.price", format!("${}/month", js_number_string(plan.price))),
        ("user.product", "database".to_string()),
    ];
    for (key, value) in settings {
        run_lxc(host, &strings(&["profile", "set", profile, key, &value, "--project", LXD_PROJECT]), LXC_TIMEOUT).await?;
    }
    let size = format!("{}GiB", plan.disk_gb);
    run_lxc(host, &strings(&["profile", "device", "set", profile, "root", "size", &size, "--project", LXD_PROJECT]), LXC_TIMEOUT).await?;
    Ok(())
}

// ---- TLS ------------------------------------------------------------------------------------

#[derive(Clone)]
pub struct TlsMaterial {
    pub cert: String,
    pub key: String,
    /// letsencrypt | self-signed
    pub source: &'static str,
    pub fingerprint: String,
}

/// `new X509Certificate(pem).fingerprint256` (SHA-256 of the first certificate's DER, upper-case
/// hex pairs joined by ":"); the SHA-256 hex of the text when no certificate can be read.
pub fn fingerprint_of(cert: &str) -> String {
    use base64::Engine as _;
    let der = cert
        .split("-----BEGIN CERTIFICATE-----")
        .nth(1)
        .and_then(|rest| rest.split("-----END CERTIFICATE-----").next())
        .and_then(|body| {
            let compact: String = body.chars().filter(|c| !c.is_whitespace()).collect();
            base64::engine::general_purpose::STANDARD.decode(compact).ok()
        })
        .filter(|der| der.first() == Some(&0x30));
    match der {
        Some(der) => Sha256::digest(&der).iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":"),
        None => hex::encode(Sha256::digest(cert.as_bytes())),
    }
}

static ISSUING: LazyLock<tokio::sync::Mutex<()>> = LazyLock::new(|| tokio::sync::Mutex::new(()));

/// Asks Let's Encrypt for db.kmerhosting.com through the host's nginx (HTTP-01). Never fails; a
/// caller that arrives while a request runs waits for that one instead of starting another.
async fn issue_lets_encrypt() {
    let Ok(_guard) = ISSUING.try_lock() else {
        let _wait = ISSUING.lock().await;
        return;
    };
    if let Err(e) = request_certificate().await {
        tracing::error!("Database certificate request failed {}", e.message);
    }
}

async fn request_certificate() -> Result<()> {
    let root = acme_root();
    let host = hostname();
    tokio::fs::create_dir_all(format!("{root}/.well-known/acme-challenge")).await.map_err(io)?;
    let site = format!(
        "server {{
  listen 80;
  listen [::]:80;
  server_name {host};
  location /.well-known/acme-challenge/ {{ root {root}; }}
  location / {{ return 404; }}
}}
"
    );
    tokio::fs::write(nginx_site(), site).await.map_err(io)?;
    if !exists(&nginx_enabled()).await {
        exec_file("ln", &["-sfn".into(), nginx_site(), nginx_enabled()], LXC_TIMEOUT).await?;
    }
    exec_file("nginx", &strings(&["-t"]), 30_000).await?;
    exec_file("systemctl", &strings(&["reload", "nginx"]), 30_000).await?;
    let certbot = if exists("/snap/bin/certbot").await { "/snap/bin/certbot" } else { "/usr/bin/certbot" };
    let email =
        crate::config::env("YTS_ACME_EMAIL").or_else(|| crate::config::env("MAILTRAP_SENDER_EMAIL")).unwrap_or_else(|| "support@kmerhosting.com".into());
    let args = strings(&[
        "certonly",
        "--webroot",
        "--webroot-path",
        &root,
        "--domain",
        host,
        "--cert-name",
        host,
        "--non-interactive",
        "--agree-tos",
        "--email",
        &email,
        "--keep-until-expiring",
    ]);
    exec_file(certbot, &args, 180_000).await?;
    Ok(())
}

async fn self_signed() -> Result<TlsMaterial> {
    let dir = self_signed_dir();
    let cert = format!("{dir}/cert.pem");
    let key = format!("{dir}/key.pem");
    if !exists(&cert).await {
        tokio::fs::create_dir_all(&dir).await.map_err(io)?;
        #[cfg(unix)]
        private_dir(&dir).await;
        let host = hostname();
        let subject = format!("/CN={host}");
        let san = format!("subjectAltName=DNS:{host}");
        let args =
            strings(&["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "825", "-subj", &subject, "-addext", &san, "-keyout", &key, "-out", &cert]);
        exec_file("openssl", &args, 60_000).await?;
    }
    let cert_pem = tokio::fs::read_to_string(&cert).await.map_err(io)?;
    let key_pem = tokio::fs::read_to_string(&key).await.map_err(io)?;
    Ok(TlsMaterial { fingerprint: fingerprint_of(&cert_pem), cert: cert_pem, key: key_pem, source: "self-signed" })
}

/// The certificate pushed to databases: Let's Encrypt when available, else a self-signed one.
pub async fn database_tls() -> Result<TlsMaterial> {
    let chain = format!("{}/fullchain.pem", le_dir());
    if !exists(&chain).await {
        issue_lets_encrypt().await;
    }
    if exists(&chain).await {
        let cert = tokio::fs::read_to_string(&chain).await.map_err(io)?;
        let key = tokio::fs::read_to_string(format!("{}/privkey.pem", le_dir())).await.map_err(io)?;
        return Ok(TlsMaterial { fingerprint: fingerprint_of(&cert), cert, key, source: "letsencrypt" });
    }
    self_signed().await
}

fn tls_push_script(tls: &TlsMaterial) -> String {
    format!(
        "set -eu
mkdir -p {TLS_DIR}
umask 077
cat > {TLS_DIR}/cert.pem <<'KMHCERT'
{}
KMHCERT
cat > {TLS_DIR}/key.pem <<'KMHKEY'
{}
KMHKEY
",
        tls.cert.trim(),
        tls.key.trim()
    )
}

async fn push_tls(lxd_name: &str, tls: &TlsMaterial) -> Result<()> {
    exec_in_container(lxd_name, &tls_push_script(tls), 60_000).await.map(|_| ())
}

// ---- Firewall -------------------------------------------------------------------------------

static FIREWALL: LazyLock<tokio::sync::Mutex<()>> = LazyLock::new(|| tokio::sync::Mutex::new(()));

/// Rebuilds the nftables table that decides who may reach each database port. Rebuilds run one at
/// a time; a failure is logged, never returned.
pub async fn rebuild_database_firewall(state: &AppState) {
    let _queue = FIREWALL.lock().await;
    if let Err(e) = apply_firewall(state).await {
        tracing::error!("Database firewall rebuild failed {}", e.message);
    }
}

/// The nftables file for the database rows (`port`, `allowAny`, `allowlist`) and the port range.
/// Entries that are not a valid address or range are left out (see `check_entry`).
pub fn firewall_rules(rows: &[Value], start: i64, end: i64) -> String {
    let mut rules: Vec<String> = Vec::new();
    for row in rows {
        let port = crate::util::js_string(row.get("port"));
        if row.get("allowAny").is_some_and(truthy) {
            rules.push(format!("    tcp dport {port} accept"));
            continue;
        }
        let entries: Vec<&str> = row.get("allowlist").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
        let v4: Vec<&str> = entries.iter().copied().filter(|e| check_entry(e) == Ok(4)).collect();
        let v6: Vec<&str> = entries.iter().copied().filter(|e| check_entry(e) == Ok(6)).collect();
        if !v4.is_empty() {
            rules.push(format!("    tcp dport {port} ip saddr {{ {} }} accept", v4.join(", ")));
        }
        if !v6.is_empty() {
            rules.push(format!("    tcp dport {port} ip6 saddr {{ {} }} accept", v6.join(", ")));
        }
    }
    // Everything else in the database port range is dropped (stopped, suspended, not allowed).
    rules.push(format!("    tcp dport {start}-{end} drop"));
    format!(
        "table inet kmh_db {{}}
delete table inet kmh_db
table inet kmh_db {{
  chain input {{
    type filter hook input priority -5; policy accept;
{}
  }}
}}
",
        rules.join("\n")
    )
}

async fn apply_firewall(state: &AppState) -> Result<()> {
    let range =
        state.db.query("select min(ssh_port_start) + $1 as start, max(ssh_port_end) + $1 as end from public.yts_hosts", params![DB_PORT_OFFSET]).await?;
    let row = range.first().cloned().unwrap_or(Value::Null);
    let (start, end) = (num_of(&row, "start"), num_of(&row, "end"));
    if start == 0.0 || end == 0.0 || start.is_nan() || end.is_nan() {
        return Ok(());
    }
    let rows = state
        .db
        .query(
            r#"select d.public_port as port, d.allow_any as "allowAny", d.allowlist
     from public.yts_databases d join public.yts_instances i on i.order_id = d.order_id
     where d.status = 'ready' and d.public_port is not null and i.status <> 'deleted'
       and i.billing_status not in ('suspended', 'cancelled')"#,
            params![],
        )
        .await?;
    let (start, end) = (start as i64, end as i64);
    let dir = state_dir();
    let file = format!("{dir}/kmh_db.nft");
    tokio::fs::create_dir_all(&dir).await.map_err(io)?;
    tokio::fs::write(&file, firewall_rules(&rows.rows, start, end)).await.map_err(io)?;
    exec_file("nft", &["-f".into(), file], 30_000).await?;
    // ufw (the host firewall) must let the range through; the table above does the filtering.
    let range = format!("{start}:{end}/tcp");
    let _ = exec_file("ufw", &strings(&["allow", &range, "comment", "KmerHosting databases"]), 30_000).await;
    Ok(())
}

// ---- Setup worker ---------------------------------------------------------------------------

async fn setup_database(state: &AppState, row: &DatabaseRow) -> Result<()> {
    // Database servers always live on the local host (its nginx, firewall and backup directory).
    let host = crate::hosts::local_host(&state.db).await?;
    let (Some(lxd_name), Some(public_port)) = (row.lxd_name(), row.public_port()) else {
        return Err(Error::msg("The database server is not ready yet"));
    };
    let tls = database_tls().await?;
    push_tls(lxd_name, &tls).await?;
    let mut password = row.s("dbPassword").to_string();
    if row.engine() == "sqlite" {
        let credentials = new_sqld_credentials();
        exec_in_container(lxd_name, &sqld_key_script(&credentials.public_key_pem), 60_000).await?;
        password = credentials.token;
    }
    let ctx = EngineContext { version: row.opt("engineVersion"), ..row.context(&password) };
    exec_in_container(lxd_name, &install_script(row.engine(), &ctx), 1_200_000).await?;
    let device = format!("db{public_port}");
    let _ = run_lxc(&host, &strings(&["config", "device", "remove", lxd_name, &device, "--project", LXD_PROJECT]), LXC_TIMEOUT).await;
    let listen = format!("listen=tcp:0.0.0.0:{public_port}");
    let connect = format!("connect=tcp:127.0.0.1:{}", engine_port(row.engine()));
    run_lxc(&host, &strings(&["config", "device", "add", lxd_name, &device, "proxy", &listen, &connect, "--project", LXD_PROJECT]), LXC_TIMEOUT).await?;
    state
        .db
        .query(
            "update public.yts_databases set status='ready', db_password=$1, tls_source=$2, tls_fingerprint=$3,
       error_message=null, ready_at=coalesce(ready_at, now()), updated_at=now() where id=$4",
            params![password.as_str(), tls.source, tls.fingerprint.as_str(), row.id()],
        )
        .await?;
    rebuild_database_firewall(state).await;
    Ok(())
}

async fn claim_setup(state: &AppState) -> Result<Option<DatabaseRow>> {
    let result = state
        .db
        .query(
            "update public.yts_databases d set status='installing', attempts=attempts+1, updated_at=now()
     where d.id = (
       select d2.id from public.yts_databases d2
       join public.yts_instances i on i.order_id = d2.order_id
       where i.status = 'running' and (d2.status = 'pending'
         or (d2.status = 'installing' and d2.updated_at < now() - interval '30 minutes'))
         and d2.attempts < $1
       order by d2.created_at limit 1 for update of d2 skip locked)
     returning d.id",
            params![MAX_SETUP_ATTEMPTS],
        )
        .await?;
    let Some(claimed) = result.first() else { return Ok(None) };
    let sql = format!("{SELECT} where d.id = $1");
    Ok(state.db.query(&sql, params![str_of(claimed, "id")]).await?.into_first().map(DatabaseRow))
}

pub async fn process_database_setups(state: &AppState, limit: usize) -> Result<()> {
    for _ in 0..limit {
        let Some(row) = claim_setup(state).await? else { return Ok(()) };
        match setup_database(state, &row).await {
            Ok(()) => record_event(state, &row, "info", &format!("{} database ready", row.engine()), json!({})).await,
            Err(e) => {
                let last = num_of(&row.0, "attempts") >= MAX_SETUP_ATTEMPTS as f64;
                let stored = if last {
                    "The database could not be set up. Our team has been notified; contact support for a refund or a new attempt.".to_string()
                } else {
                    js_slice(&e.message, 500)
                };
                state
                    .db
                    .query(
                        "update public.yts_databases set status=$1, error_message=$2, updated_at=now() where id=$3",
                        params![if last { "failed" } else { "pending" }, stored, row.id()],
                    )
                    .await?;
                let attempt = row.0.get("attempts").cloned().unwrap_or(Value::Null);
                record_event(state, &row, "error", "Database setup failed", json!({ "error": js_slice(&e.message, 2000), "attempt": attempt })).await;
            }
        }
    }
    Ok(())
}

async fn record_event(state: &AppState, row: &DatabaseRow, level: &str, message: &str, metadata: Value) {
    let _ = state
        .db
        .query(
            "insert into public.yts_events (user_id, order_id, instance_id, level, message, metadata) values ($1, $2, $3, $4, $5, $6)",
            params![row.s("userId"), row.opt("orderId"), row.instance_id(), level, message, P::json(&metadata)],
        )
        .await;
}

// ---- Actions --------------------------------------------------------------------------------

pub async fn reset_database_password(state: &AppState, row: &DatabaseRow) -> Result<()> {
    let Some(lxd_name) = row.lxd_name() else { return Err(Error::msg("The database server is unavailable")) };
    let password = if row.engine() == "sqlite" {
        let credentials = new_sqld_credentials();
        exec_in_container(lxd_name, &sqld_key_script(&credentials.public_key_pem), 60_000).await?;
        credentials.token
    } else {
        let password = random_database_password();
        exec_in_container(lxd_name, &reset_password_script(row.engine(), &row.context(&password), row.s("dbPassword")), 120_000).await?;
        password
    };
    state.db.query("update public.yts_databases set db_password=$1, updated_at=now() where id=$2", params![password.as_str(), row.id()]).await?;
    record_event(state, row, "info", "Database password reset", json!({})).await;
    Ok(())
}

pub async fn update_database_access(state: &AppState, row: &DatabaseRow, allow_any: bool, allowlist: &[String]) -> Result<()> {
    state
        .db
        .query("update public.yts_databases set allow_any=$1, allowlist=$2, updated_at=now() where id=$3", params![allow_any, P::array(allowlist), row.id()])
        .await?;
    rebuild_database_firewall(state).await;
    record_event(state, row, "info", "Database access list updated", json!({ "allowAny": allow_any, "entries": allowlist.len() })).await;
    Ok(())
}

// ---- Backups --------------------------------------------------------------------------------

pub async fn list_database_backups(state: &AppState, database_id: &str) -> Result<Vec<Value>> {
    let result = state
        .db
        .query(
            r#"select id, kind, size_bytes as "sizeBytes", created_at as "createdAt"
     from public.yts_database_backups where database_id = $1 order by created_at desc"#,
            params![database_id],
        )
        .await?;
    Ok(result.rows)
}

pub async fn backup_file(state: &AppState, database_id: &str, backup_id: &str) -> Result<Option<Value>> {
    let result = state
        .db
        .query(
            r#"select file_path as path, created_at as "createdAt" from public.yts_database_backups where id = $1 and database_id = $2"#,
            params![backup_id, database_id],
        )
        .await?;
    Ok(result.into_first())
}

static RUNNING: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

pub fn database_busy(id: &str) -> bool {
    RUNNING.lock().unwrap_or_else(|p| p.into_inner()).contains(id)
}

/// Marks a database busy until dropped (the TypeScript `running` set and its `finally`).
struct Busy(String);

impl Busy {
    fn claim(id: &str) -> Option<Busy> {
        RUNNING.lock().unwrap_or_else(|p| p.into_inner()).insert(id.to_string()).then(|| Busy(id.to_string()))
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        RUNNING.lock().unwrap_or_else(|p| p.into_inner()).remove(&self.0);
    }
}

/// `new Date().toISOString().replace(/[:.]/g, "-")`.
fn backup_stamp(now: chrono::DateTime<chrono::Utc>) -> String {
    now.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string().replace([':', '.'], "-")
}

pub async fn run_database_backup(state: &AppState, row: &DatabaseRow, kind: &str) -> Result<()> {
    // Database servers always live on the local host (its nginx, firewall and backup directory).
    let host = crate::hosts::local_host(&state.db).await?;
    let lxd_name = match row.lxd_name() {
        Some(name) if row.status() == "ready" => name,
        _ => return Err(Error::msg("The database is not ready")),
    };
    let Some(_busy) = Busy::claim(row.id()) else { return Err(Error::msg("Another backup or restore is in progress")) };
    let ext = backup_extension(row.engine());
    exec_in_container(lxd_name, &backup_script(row.engine(), &row.context(row.s("dbPassword"))), 1_800_000).await?;
    let dir = format!("{}/{}", backup_dir(), row.id());
    tokio::fs::create_dir_all(&dir).await.map_err(io)?;
    #[cfg(unix)]
    private_dir(&dir).await;
    let path = format!("{dir}/{}-{kind}.{ext}", backup_stamp(chrono::Utc::now()));
    let remote = format!("{lxd_name}/root/kmh-backup.{ext}");
    run_lxc(&host, &strings(&["file", "pull", &remote, &path, "--project", LXD_PROJECT]), 1_800_000).await?;
    let _ = exec_in_container(lxd_name, &format!("rm -f /root/kmh-backup.{ext}"), 60_000).await;
    let size = tokio::fs::metadata(&path).await.map_err(io)?.len();
    state
        .db
        .query(
            "insert into public.yts_database_backups (database_id, kind, file_path, size_bytes) values ($1, $2, $3, $4)",
            params![row.id(), kind, path.as_str(), size as i64],
        )
        .await?;
    state.db.query("update public.yts_databases set last_backup_at=now(), updated_at=now() where id=$1", params![row.id()]).await?;
    prune_backups(state, row.id(), kind).await
}

async fn prune_backups(state: &AppState, database_id: &str, kind: &str) -> Result<()> {
    let keep = if kind == "daily" { catalog().daily_backups_kept } else { catalog().manual_backups_kept };
    let old = state
        .db
        .query(
            "select id, file_path as path from public.yts_database_backups
     where database_id = $1 and kind = $2 order by created_at desc offset $3",
            params![database_id, kind, i64::from(keep)],
        )
        .await?;
    for backup in old.rows {
        let _ = tokio::fs::remove_file(str_of(&backup, "path")).await;
        state.db.query("delete from public.yts_database_backups where id = $1", params![str_of(&backup, "id")]).await?;
    }
    Ok(())
}

pub async fn restore_database_backup(state: &AppState, row: &DatabaseRow, backup_id: &str) -> Result<()> {
    // Database servers always live on the local host (its nginx, firewall and backup directory).
    let host = crate::hosts::local_host(&state.db).await?;
    let lxd_name = match row.lxd_name() {
        Some(name) if row.status() == "ready" => name,
        _ => return Err(Error::msg("The database is not ready")),
    };
    let Some(backup) = backup_file(state, row.id(), backup_id).await? else { return Err(Error::msg("Backup not found")) };
    let Some(_busy) = Busy::claim(row.id()) else { return Err(Error::msg("Another backup or restore is in progress")) };
    let ext = backup_extension(row.engine());
    let remote = format!("{lxd_name}/root/kmh-restore.{ext}");
    run_lxc(&host, &strings(&["file", "push", str_of(&backup, "path"), &remote, "--project", LXD_PROJECT]), 1_800_000).await?;
    exec_in_container(lxd_name, &restore_script(row.engine(), &row.context(row.s("dbPassword"))), 1_800_000).await?;
    let taken_at = backup.get("createdAt").cloned().unwrap_or(Value::Null);
    record_event(state, row, "info", "Database restored from a backup", json!({ "backupId": backup_id, "takenAt": taken_at })).await;
    Ok(())
}

pub async fn read_backup(path: &str) -> std::io::Result<Vec<u8>> {
    tokio::fs::read(path).await
}

// ---- Periodic work --------------------------------------------------------------------------

/// Daily backups, renewed certificates pushed to the databases, files of deleted databases removed.
async fn maintenance(state: &AppState) -> Result<()> {
    let tls = database_tls().await.ok();
    let sql = format!("{SELECT} where d.status = 'ready' and i.status = 'running' and i.billing_status not in ('suspended', 'cancelled')");
    let ready = state.db.query(&sql, params![]).await?;
    for row in ready.rows.into_iter().map(DatabaseRow) {
        if let (Some(tls), Some(lxd_name)) = (&tls, row.lxd_name())
            && row.opt("tlsFingerprint") != Some(tls.fingerprint.as_str())
        {
            let refreshed: Result<()> = async {
                push_tls(lxd_name, tls).await?;
                exec_in_container(lxd_name, &tls_reload_script(row.engine()), 120_000).await?;
                state
                    .db
                    .query(
                        "update public.yts_databases set tls_source=$1, tls_fingerprint=$2, updated_at=now() where id=$3",
                        params![tls.source, tls.fingerprint.as_str(), row.id()],
                    )
                    .await?;
                Ok(())
            }
            .await;
            if let Err(e) = refreshed {
                tracing::error!("Database certificate refresh failed {} {}", row.id(), e.message);
            }
        }
        let due = match row.opt("lastBackupAt").filter(|v| !v.is_empty()) {
            None => true,
            Some(at) => crate::billing_events::ms_of(at).is_none_or(|ms| (crate::util::now_ms() - ms) as f64 > 23.5 * 3_600_000.0),
        };
        if due && let Err(e) = run_database_backup(state, &row, "daily").await {
            record_event(state, &row, "error", "Daily database backup failed", json!({ "error": e.message })).await;
        }
    }
    // Backups of deleted databases go with them.
    let gone = state
        .db
        .query(
            "select d.id from public.yts_databases d join public.yts_instances i on i.order_id = d.order_id
     where i.status = 'deleted' and exists (select 1 from public.yts_database_backups b where b.database_id = d.id)",
            params![],
        )
        .await?;
    for row in gone.rows {
        let id = str_of(&row, "id");
        remove_backup_folder(id).await;
        state.db.query("delete from public.yts_database_backups where database_id = $1", params![id]).await?;
    }
    // Leftover folders without a database row (should not happen, kept tidy anyway).
    let mut folders = Vec::new();
    if let Ok(mut entries) = tokio::fs::read_dir(backup_dir()).await {
        while let Ok(Some(entry)) = entries.next_entry().await {
            folders.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    if !folders.is_empty() {
        let known = state.db.query("select id::text from public.yts_databases where id::text = any($1)", params![P::array(&folders)]).await?;
        let keep: HashSet<&str> = known.rows.iter().map(|r| str_of(r, "id")).collect();
        for folder in &folders {
            if !keep.contains(folder.as_str()) {
                remove_backup_folder(folder).await;
            }
        }
    }
    rebuild_database_firewall(state).await;
    Ok(())
}

/// Removes one database's backup folder: a direct child of the backup directory, never a path.
async fn remove_backup_folder(name: &str) {
    if name.is_empty() || name.contains('/') || name == "." || name == ".." {
        return;
    }
    let _ = tokio::fs::remove_dir_all(format!("{}/{name}", backup_dir())).await;
}

fn missing_table(e: &Error) -> bool {
    e.message.contains("yts_databases") || e.message.contains("yts_database_backups")
}

/// Setups now and every 15 seconds; maintenance one minute after start, then hourly.
pub fn start_database_worker(state: &AppState) {
    if !state.start_once("database-worker") {
        return;
    }
    let setups = state.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(WORKER_INTERVAL);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            if let Err(e) = process_database_setups(&setups, 2).await
                && !missing_table(&e)
            {
                tracing::error!("Database setup worker failed {}", e.message);
            }
        }
    });
    let hourly = state.clone();
    tokio::spawn(async move {
        let started = tokio::time::Instant::now();
        tokio::time::sleep(Duration::from_secs(60)).await;
        let mut tick = tokio::time::interval_at(started + Duration::from_secs(3600), Duration::from_secs(3600));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            if let Err(e) = maintenance(&hourly).await
                && !missing_table(&e)
            {
                tracing::error!("Database maintenance failed {}", e.message);
            }
            tick.tick().await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlist_parsing() {
        let list = parse_allowlist(&[" 1.2.3.4 ", "10.0.0.0/8", "1.2.3.4", "", "2001:db8::/32", "10.0.0.0/008"]).unwrap();
        assert_eq!(list, ["1.2.3.4", "10.0.0.0/8", "2001:db8::/32", "10.0.0.0/008"]);
        assert_eq!(parse_allowlist(&["nope"]).unwrap_err(), "nope is not an IP address or range");
        assert_eq!(parse_allowlist(&["/8"]).unwrap_err(), "/8 is not an IP address or range");
        assert_eq!(parse_allowlist(&["10.0.0.0/7"]).unwrap_err(), "10.0.0.0/7: the range is too wide or invalid");
        assert_eq!(parse_allowlist(&["1.2.3.4/33"]).unwrap_err(), "1.2.3.4/33: the range is too wide or invalid");
        assert_eq!(parse_allowlist(&["2001:db8::/15"]).unwrap_err(), "2001:db8::/15: the range is too wide or invalid");
        assert_eq!(parse_allowlist(&["1.2.3.4/"]).unwrap_err(), "1.2.3.4/: the range is too wide or invalid");
        assert_eq!(parse_allowlist(&["1.2.3.4/+8"]).unwrap_err(), "1.2.3.4/+8: the range is too wide or invalid");
        assert_eq!(parse_allowlist(&["1.2.3.4/99999999999999999999"]).unwrap_err(), "1.2.3.4/99999999999999999999: the range is too wide or invalid");
        // Hardening: nothing after a second "/" can reach the nftables file.
        assert_eq!(parse_allowlist(&["1.2.3.4/24/x"]).unwrap_err(), "1.2.3.4/24/x: the range is too wide or invalid");
        let many: Vec<String> = (0..51).map(|i| format!("10.0.0.{i}")).collect();
        assert_eq!(parse_allowlist(&many).unwrap_err(), "Up to 50 addresses or ranges");
        assert_eq!(parse_allowlist(&many[..50]).unwrap().len(), 50);
    }

    #[test]
    fn firewall_rules_follow_rows() {
        let rows = vec![
            json!({ "port": 12100, "allowAny": true, "allowlist": [] }),
            json!({ "port": 12101, "allowAny": false, "allowlist": ["1.2.3.4", "2001:db8::/32", "10.0.0.0/8"] }),
            json!({ "port": 12102, "allowAny": false, "allowlist": ["1.2.3.4/24/x } accept"] }),
        ];
        let text = firewall_rules(&rows, 12020, 12254);
        let expected = "table inet kmh_db {}
delete table inet kmh_db
table inet kmh_db {
  chain input {
    type filter hook input priority -5; policy accept;
    tcp dport 12100 accept
    tcp dport 12101 ip saddr { 1.2.3.4, 10.0.0.0/8 } accept
    tcp dport 12101 ip6 saddr { 2001:db8::/32 } accept
    tcp dport 12020-12254 drop
  }
}
";
        assert_eq!(text, expected);
    }

    #[test]
    fn passwords_use_the_safe_alphabet() {
        for _ in 0..20 {
            let password = random_database_password();
            assert_eq!(password.len(), 28);
            assert!(password.bytes().all(|b| b.is_ascii_alphanumeric() && !b"IOl01".contains(&b)));
        }
    }

    #[test]
    fn fingerprint_matches_node() {
        // Not a certificate: the SHA-256 hex of the text, as the TypeScript fallback.
        assert_eq!(fingerprint_of(""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        let pem = "-----BEGIN CERTIFICATE-----\nMAA=\n-----END CERTIFICATE-----\n";
        let expected = Sha256::digest([0x30, 0x00]).iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":");
        assert_eq!(fingerprint_of(pem), expected);
        assert_eq!(expected.len(), 95);
    }

    #[test]
    fn output_tail_keeps_the_end() {
        let mut text = "a".repeat(9000) + "end";
        keep_tail(&mut text, 8000);
        assert_eq!(text.len(), 8000);
        assert!(text.ends_with("aend"));
        let mut short = "short".to_string();
        keep_tail(&mut short, 8000);
        assert_eq!(short, "short");
    }

    #[test]
    fn backup_stamp_matches_iso_replace() {
        let at = chrono::DateTime::parse_from_rfc3339("2026-03-04T05:06:07.089Z").unwrap().with_timezone(&chrono::Utc);
        assert_eq!(backup_stamp(at), "2026-03-04T05-06-07-089Z");
    }

    #[test]
    fn tls_script_uses_quoted_heredocs() {
        let tls = TlsMaterial { cert: "\nCERT $(x)\n".into(), key: "KEY".into(), source: "self-signed", fingerprint: String::new() };
        let script = tls_push_script(&tls);
        assert!(script.contains("<<'KMHCERT'\nCERT $(x)\nKMHCERT\n"));
        assert!(script.ends_with("<<'KMHKEY'\nKEY\nKMHKEY\n"));
    }

    #[test]
    fn public_view_hides_secrets_until_ready() {
        let row = DatabaseRow(json!({
            "id": "d1", "engine": "postgresql", "name": "shop", "dbUser": "shop", "dbPassword": "secret",
            "status": "installing", "publicPort": 12100, "billingStatus": "active", "price": "3.00", "allowlist": []
        }));
        let view = public_database(&row, true);
        assert_eq!(view["password"], Value::Null);
        assert_eq!(view["connectionString"], Value::Null);
        assert_eq!(view["price"], json!(3));
        assert_eq!(view["host"], json!("db.kmerhosting.com"));
        let mut ready = row.clone();
        ready.0["status"] = json!("ready");
        let view = public_database(&ready, true);
        assert_eq!(view["password"], json!("secret"));
        assert!(view["connectionString"].as_str().unwrap().contains("db.kmerhosting.com:12100"));
        assert_eq!(public_database(&ready, false)["password"], Value::Null);
        ready.0["instanceStatus"] = json!("stopped");
        assert_eq!(public_database(&ready, false)["status"], json!("stopped"));
        ready.0["billingStatus"] = json!("suspended");
        assert_eq!(public_database(&ready, false)["status"], json!("suspended"));
        let mut sqlite = ready.clone();
        sqlite.0["engine"] = json!("sqlite");
        assert_eq!(public_database(&sqlite, false)["user"], Value::Null);
    }
}
