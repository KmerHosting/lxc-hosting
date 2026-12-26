//! LXD hosts (`public.yts_hosts`) and the per-host command executor.
//!
//! Every container lives on one host. A host whose `ssh_target` is null is this machine: its
//! commands run locally, exactly as before multi-host. Any other host is reached over SSH:
//!
//! ```text
//! ssh -o BatchMode=yes -o ControlMaster=auto -o ControlPath=/run/lxc-hosting-ssh-%C \
//!     -o ControlPersist=10m -- <ssh_target> <remote command line>
//! ```
//!
//! `ssh` is started without a local shell; the remote command line is parsed once by the remote
//! login shell. That line is built from shell-quoted words only (`lxc` commands are wrapped in
//! `bash -lc '<quoted lxc line>'`, so they are quoted once more), so customer input (host names,
//! keys, scripts) never becomes shell syntax on either side.
//!
//! Test mode (DEPLOY-TEST.md) is checked before anything is sent to a host: a test copy only runs
//! `lxc` reads and the read-only programs of `lxd::TEST_MODE_PROGRAMS`, locally or remotely.

use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::db::Database;
use crate::error::{Error, Result};
use crate::lxd::{self, CommandError, Output};
use crate::params;
use crate::util::shell_quote;

/// The first host (host173). Used when the table has no default host, and for rows written before
/// `yts_instances.host_id` existed.
pub const LEGACY_HOST_ID: &str = "kmerhosting-server-1";

/// Region code stored on every order and server: the country of the hosts. Customers see the place of
/// their own host (`country_code`, `continent_code`, `location` in `yts_hosts`).
pub const DEFAULT_REGION: &str = "FR";

/// The code used until December 26, 2026. Still accepted from pages opened before the change.
pub const FORMER_REGION: &str = "DE-FRA";

const CACHE_TTL: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq)]
pub struct Host {
    pub id: String,
    pub name: String,
    pub public_ipv4: Option<String>,
    pub public_ipv6: Option<String>,
    /// Zone of the free addresses on this host (`<4 hex>.<free_domain>`), e.g. host77.kmerhosting.com.
    pub free_domain: Option<String>,
    /// `user@address` for SSH; None runs the commands on this machine.
    pub ssh_target: Option<String>,
    /// nginx `sites-available` directory on the host (None: env YTS_NGINX_SITES_* as before).
    pub nginx_sites_dir: Option<String>,
    pub enabled: bool,
    pub is_default: bool,
    /// recommended | high_demand | maintenance
    pub status: String,
    pub sort_order: i64,
    /// ISO country code, e.g. FR.
    pub country_code: Option<String>,
    /// AF | AS | EU | NA | OC | SA
    pub continent_code: Option<String>,
}

pub type HostRef = Arc<Host>;

impl Host {
    /// A host that runs its commands on this machine (tests, legacy fallback).
    pub fn local(id: &str) -> Host {
        Host {
            id: id.to_string(),
            name: id.to_string(),
            public_ipv4: None,
            public_ipv6: None,
            free_domain: None,
            ssh_target: None,
            nginx_sites_dir: None,
            enabled: true,
            is_default: false,
            status: "recommended".into(),
            sort_order: 100,
            country_code: None,
            continent_code: None,
        }
    }

    pub fn from_row(row: &Value) -> Host {
        let s = |k: &str| row.get(k).and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty()).map(str::to_string);
        let status = s("status").filter(|v| ["recommended", "high_demand", "maintenance"].contains(&v.as_str())).unwrap_or_else(|| "recommended".into());
        Host {
            id: s("id").unwrap_or_default(),
            name: s("name").or_else(|| s("id")).unwrap_or_default(),
            public_ipv4: s("publicIpv4"),
            public_ipv6: s("publicIpv6"),
            free_domain: s("freeDomain").map(|d| d.trim_matches('.').to_lowercase()),
            ssh_target: s("sshTarget"),
            nginx_sites_dir: s("nginxSitesDir"),
            enabled: row.get("enabled").is_none_or(crate::util::truthy),
            is_default: row.get("isDefault").is_some_and(crate::util::truthy),
            status,
            sort_order: row.get("sortOrder").map(crate::util::number_or_zero).unwrap_or(100.0) as i64,
            country_code: s("countryCode"),
            continent_code: s("continentCode"),
        }
    }

    pub fn is_local(&self) -> bool {
        self.ssh_target.is_none()
    }

    /// Public view for `GET /api/hosts` (without plans).
    pub fn to_public_json(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "status": self.status,
            "isDefault": self.is_default,
            "sortOrder": self.sort_order,
            "region": DEFAULT_REGION,
            "countryCode": self.country_code,
            "continentCode": self.continent_code,
        })
    }

    /// Zone of the free addresses on this host: its `free_domain`, else the configured zone
    /// (YTS_APP_DOMAIN_ZONE, host173.kmerhosting.com).
    pub fn free_zone(&self) -> String {
        self.free_domain.clone().unwrap_or_else(crate::subdomains::subdomain_zone)
    }

    /// nginx sites-available / sites-enabled directories on this host.
    pub fn nginx_dirs(&self) -> (String, String) {
        match &self.nginx_sites_dir {
            Some(dir) => {
                let available = dir.trim_end_matches('/').to_string();
                let enabled = match available.strip_suffix("sites-available") {
                    Some(base) => format!("{base}sites-enabled"),
                    None => format!("{available}/../sites-enabled"),
                };
                (available, enabled)
            }
            None => (
                crate::config::env("YTS_NGINX_SITES_AVAILABLE").unwrap_or_else(|| "/etc/nginx/sites-available".into()),
                crate::config::env("YTS_NGINX_SITES_ENABLED").unwrap_or_else(|| "/etc/nginx/sites-enabled".into()),
            ),
        }
    }

    /// The `ssh` arguments that run `remote_line` on this host (None for a local host).
    fn ssh_args(&self, remote_line: &str, tty: bool) -> Result<Option<Vec<String>>, CommandError> {
        let Some(target) = &self.ssh_target else { return Ok(None) };
        Ok(Some(ssh_args(target, remote_line, tty)?))
    }

    /// Runs `lxc <args>` on this host (`runLxc`). Test mode refuses anything but reads first.
    pub async fn lxc(&self, args: &[String], timeout_ms: u64) -> Result<Output> {
        if crate::config::test_mode() && !lxd::lxc_reads_only(args) {
            return Err(lxd::test_mode_refusal(&format!("lxc {}", args.first().map(String::as_str).unwrap_or_default())).into());
        }
        Ok(self.lxc_unchecked(args, timeout_ms).await?)
    }

    /// Runs `lxc <args>` without the test mode check (callers check it themselves, e.g. root
    /// password changes that redact their own errors).
    pub(crate) async fn lxc_unchecked(&self, args: &[String], timeout_ms: u64) -> Result<Output, CommandError> {
        let line = lxd::lxc_command_line(args);
        let reads_only = lxd::lxc_reads_only(args);
        let mut remote = remote_bash_line(&line);
        if reads_only {
            remote = remote_time_limit(&remote, timeout_ms);
        }
        let result = match self.ssh_args(&remote, false)? {
            None => lxd::exec_unchecked("bash", &["-lc".to_string(), line], None, timeout_ms).await,
            Some(ssh) => lxd::exec_unchecked("ssh", &ssh, None, timeout_ms).await,
        };
        if !reads_only {
            lxd::note_host_change(&self.id);
        }
        result
    }

    /// Runs `lxc <args>` on this host with `input` on its stdin (e.g. a script for `lxc exec ...
    /// sh -c 'cat > file'`). Never a read: refused in test mode.
    pub async fn lxc_input(&self, args: &[String], input: &[u8], timeout_ms: u64) -> Result<Output> {
        if crate::config::test_mode() {
            return Err(lxd::test_mode_refusal(&format!("lxc {}", args.first().map(String::as_str).unwrap_or_default())).into());
        }
        let line = remote_command_line("lxc", args);
        let result = match self.ssh_args(&remote_bash_line(&line), false)? {
            None => lxd::exec_unchecked("bash", &["-lc".to_string(), line], Some(input), timeout_ms).await,
            Some(ssh) => lxd::exec_unchecked("ssh", &ssh, Some(input), timeout_ms).await,
        };
        lxd::note_host_change(&self.id);
        Ok(result?)
    }

    /// Runs a program on this host (`execFile`). In test mode only the read-only programs run.
    pub async fn exec(&self, program: &str, args: &[String], timeout_ms: u64) -> Result<Output, CommandError> {
        if crate::config::test_mode() && !lxd::TEST_MODE_PROGRAMS.contains(&program) {
            return Err(lxd::test_mode_refusal(program));
        }
        self.exec_input(program, args, None, timeout_ms).await
    }

    async fn exec_input(&self, program: &str, args: &[String], input: Option<&[u8]>, timeout_ms: u64) -> Result<Output, CommandError> {
        match self.ssh_args(&remote_command_line(program, args), false)? {
            None => lxd::exec_unchecked(program, args, input, timeout_ms).await,
            Some(ssh) => lxd::exec_unchecked("ssh", &ssh, input, timeout_ms).await,
        }
    }

    /// Writes a file on this host (atomically: temporary file then rename) with `mode` (octal).
    pub async fn write_file(&self, path: &str, content: &[u8], mode: u32) -> Result<()> {
        if crate::config::test_mode() {
            return Err(lxd::test_mode_refusal(&format!("write {path}")).into());
        }
        if self.is_local() {
            use std::os::unix::fs::PermissionsExt;
            let temporary = format!("{path}.tmp-{}", std::process::id());
            let io = |e: std::io::Error| Error::msg(e.to_string());
            tokio::fs::write(&temporary, content).await.map_err(io)?;
            tokio::fs::set_permissions(&temporary, std::fs::Permissions::from_mode(mode)).await.map_err(io)?;
            return tokio::fs::rename(&temporary, path).await.map_err(io);
        }
        let script = r#"t="$1.tmp-$$"; cat > "$t" && chmod "$2" "$t" && mv -f "$t" "$1""#;
        self.exec_input("sh", &sh_args(script, &[path, &format!("{mode:o}")]), Some(content), 60_000).await?;
        Ok(())
    }

    /// Reads a text file on this host; None when it does not exist.
    pub async fn read_file(&self, path: &str) -> Result<Option<String>> {
        if self.is_local() {
            return match tokio::fs::read_to_string(path).await {
                Ok(text) => Ok(Some(text)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(Error::msg(e.to_string())),
            };
        }
        let script = r#"if [ -e "$1" ]; then cat -- "$1"; else exit 44; fi"#;
        match self.exec_input("sh", &sh_args(script, &[path]), None, 30_000).await {
            Ok(out) => Ok(Some(out.stdout)),
            Err(e) if e.code == Some(44) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// Whether a path exists on this host.
    pub async fn path_exists(&self, path: &str) -> bool {
        if self.is_local() {
            return tokio::fs::metadata(path).await.is_ok();
        }
        self.exec_input("test", &["-e".to_string(), path.to_string()], None, 30_000).await.is_ok()
    }

    /// `mkdir -p` on this host.
    pub async fn create_dir_all(&self, path: &str) -> Result<()> {
        if crate::config::test_mode() {
            return Err(lxd::test_mode_refusal(&format!("mkdir {path}")).into());
        }
        if self.is_local() {
            return tokio::fs::create_dir_all(path).await.map_err(|e| Error::msg(e.to_string()));
        }
        self.exec_input("mkdir", &["-p".to_string(), "--".to_string(), path.to_string()], None, 30_000).await?;
        Ok(())
    }

    /// Removes a file on this host; a missing file is not an error.
    pub async fn remove_file(&self, path: &str) -> Result<()> {
        if crate::config::test_mode() {
            return Err(lxd::test_mode_refusal(&format!("rm {path}")).into());
        }
        if self.is_local() {
            return match tokio::fs::remove_file(path).await {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(Error::msg(e.to_string())),
            };
        }
        self.exec_input("rm", &["-f".to_string(), "--".to_string(), path.to_string()], None, 30_000).await?;
        Ok(())
    }

    /// Creates the symlink `link` → `target` on this host; an existing link is kept.
    pub async fn symlink(&self, target: &str, link: &str) -> Result<()> {
        if crate::config::test_mode() {
            return Err(lxd::test_mode_refusal(&format!("ln {link}")).into());
        }
        if self.is_local() {
            return match tokio::fs::symlink(target, link).await {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
                Err(e) => Err(Error::msg(e.to_string())),
            };
        }
        let script = r#"[ -e "$2" ] || [ -L "$2" ] || ln -s -- "$1" "$2""#;
        self.exec_input("sh", &sh_args(script, &[target, link]), None, 30_000).await?;
        Ok(())
    }

    /// File names in a directory of this host (empty when it does not exist).
    pub async fn list_dir(&self, path: &str) -> Vec<String> {
        if self.is_local() {
            let Ok(mut dir) = tokio::fs::read_dir(path).await else { return vec![] };
            let mut names = Vec::new();
            while let Ok(Some(entry)) = dir.next_entry().await {
                names.push(entry.file_name().to_string_lossy().into_owned());
            }
            return names;
        }
        let script = r#"[ -d "$1" ] && ls -1A -- "$1" || true"#;
        match self.exec_input("sh", &sh_args(script, &[path]), None, 30_000).await {
            Ok(out) => out.stdout.lines().map(str::to_string).filter(|l| !l.is_empty()).collect(),
            Err(_) => vec![],
        }
    }

    /// The program and arguments of an interactive `lxc` session (terminal): `lxc <args>` locally,
    /// `ssh -tt <target> lxc <args>` for a remote host.
    pub fn interactive_lxc(&self, args: &[String]) -> Result<(String, Vec<String>), CommandError> {
        match &self.ssh_target {
            None => Ok(("lxc".to_string(), args.to_vec())),
            Some(target) => Ok(("ssh".to_string(), ssh_args(target, &remote_bash_line(&remote_command_line("lxc", args)), true)?)),
        }
    }
}

/// `sh -c <script> sh <args...>`: the values only travel as positional parameters.
fn sh_args(script: &str, values: &[&str]) -> Vec<String> {
    let mut args = vec!["-c".to_string(), script.to_string(), "sh".to_string()];
    args.extend(values.iter().map(|v| v.to_string()));
    args
}

/// `user@host`, `host` or `user@1.2.3.4`: letters, digits, `.`, `-`, `_`, `@`, `:`, starting with a
/// letter or digit (never an option).
pub fn is_valid_ssh_target(target: &str) -> bool {
    !target.is_empty()
        && target.len() <= 255
        && target.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        && target.chars().all(|c| c.is_ascii_alphanumeric() || ".-_@:".contains(c))
        && target.matches('@').count() <= 1
}

/// The remote command line of a program and its arguments: every word single-quoted.
pub fn remote_command_line(program: &str, args: &[String]) -> String {
    std::iter::once(program).chain(args.iter().map(String::as_str)).map(shell_quote).collect::<Vec<_>>().join(" ")
}

/// An already quoted `lxc` line run in a login shell on the remote host, quoted once more.
pub fn remote_bash_line(quoted_line: &str) -> String {
    format!("bash -lc {}", shell_quote(quoted_line))
}

/// Ends a remote command that reads when its time is up. Stopping the local `ssh` does not stop the
/// command on the host, where abandoned listings would pile up. Commands that change something are
/// left to finish.
fn remote_time_limit(remote_line: &str, timeout_ms: u64) -> String {
    format!("timeout -k 5 {} {remote_line}", timeout_ms.div_ceil(1000).max(1))
}

/// The ssh arguments (without the `ssh` program itself).
pub fn ssh_args(target: &str, remote_line: &str, tty: bool) -> Result<Vec<String>, CommandError> {
    if !is_valid_ssh_target(target) {
        return Err(CommandError::new(format!("Invalid SSH target for host: {target:?}")));
    }
    let mut args: Vec<String> = Vec::new();
    if tty {
        args.push("-tt".into());
    }
    // Commands share one connection. A terminal gets its own: sshd limits the sessions per
    // connection (MaxSessions, 10 by default), and long terminals would use them up.
    let sharing: &[&str] =
        if tty { &["ControlMaster=no", "ControlPath=none"] } else { &["ControlMaster=auto", "ControlPath=/run/lxc-hosting-ssh-%C", "ControlPersist=10m"] };
    for &option in ["BatchMode=yes"].iter().chain(sharing).chain(&["ConnectTimeout=15", "ServerAliveInterval=30"]) {
        args.push("-o".into());
        args.push(option.into());
    }
    args.push("--".into());
    args.push(target.to_string());
    args.push(remote_line.to_string());
    Ok(args)
}

// ---- Loading ----

type HostCache = Option<(Vec<HostRef>, Instant)>;

static CACHE: LazyLock<Mutex<HostCache>> = LazyLock::new(|| Mutex::new(None));

const HOSTS_SQL: &str = r#"select id,name,host(public_ipv4) as "publicIpv4",enabled,
       public_ipv6 as "publicIpv6",free_domain as "freeDomain",ssh_target as "sshTarget",
       nginx_sites_dir as "nginxSitesDir",is_default as "isDefault",status,sort_order as "sortOrder",
       to_jsonb(yts_hosts)->>'country_code' as "countryCode",to_jsonb(yts_hosts)->>'continent_code' as "continentCode"
  from public.yts_hosts order by sort_order asc, id asc"#;

/// Before the migration: the original columns only (every host local, as before).
const LEGACY_HOSTS_SQL: &str = r#"select id,name,host(public_ipv4) as "publicIpv4",enabled from public.yts_hosts order by id asc"#;

fn missing_column(e: &crate::db::DbError) -> bool {
    e.code() == "42703" || (e.message.contains("column") && e.message.contains("does not exist"))
}

/// Every host (enabled or not), sorted by `sort_order`, cached for 30 seconds.
pub async fn all(db: &Database) -> Result<Vec<HostRef>> {
    if let Some((hosts, until)) = CACHE.lock().unwrap_or_else(|p| p.into_inner()).clone()
        && until > Instant::now()
    {
        return Ok(hosts);
    }
    let rows = match db.query(HOSTS_SQL, params![]).await {
        Ok(r) => r.rows,
        Err(e) if missing_column(&e) => db.query(LEGACY_HOSTS_SQL, params![]).await?.rows,
        Err(e) => return Err(e.into()),
    };
    // LXC_LOCAL_HOST_ID: the portal runs on that host, so its commands run locally (no SSH).
    let local_id = crate::config::env("LXC_LOCAL_HOST_ID").filter(|s| !s.is_empty());
    let hosts: Vec<HostRef> = rows
        .iter()
        .map(|r| {
            let mut h = Host::from_row(r);
            if local_id.as_deref() == Some(h.id.as_str()) {
                h.ssh_target = None;
            }
            Arc::new(h)
        })
        .filter(|h| !h.id.is_empty())
        .collect();
    *CACHE.lock().unwrap_or_else(|p| p.into_inner()) = Some((hosts.clone(), Instant::now() + CACHE_TTL));
    Ok(hosts)
}

/// The `public_ipv6` of the (cached) host whose public IPv4 is `ipv4`, if known.
pub fn cached_public_ipv6_of(ipv4: &str) -> Option<String> {
    let cache = CACHE.lock().unwrap_or_else(|p| p.into_inner());
    cache.as_ref()?.0.iter().find(|h| h.public_ipv4.as_deref() == Some(ipv4)).and_then(|h| h.public_ipv6.clone())
}

/// Free zones of the cached hosts (may be empty before the first load).
pub fn cached_free_zones() -> Vec<String> {
    let cache = CACHE.lock().unwrap_or_else(|p| p.into_inner());
    cache.as_ref().map(|(hosts, _)| hosts.iter().filter_map(|h| h.free_domain.clone()).collect()).unwrap_or_default()
}

/// Forgets the cached hosts (after an admin change, in tests).
pub fn invalidate_cache() {
    *CACHE.lock().unwrap_or_else(|p| p.into_inner()) = None;
}

/// Enabled hosts, in display order.
pub async fn enabled(db: &Database) -> Result<Vec<HostRef>> {
    Ok(all(db).await?.into_iter().filter(|h| h.enabled).collect())
}

/// The host new orders go to when none is chosen: the enabled `is_default` host, else
/// kmerhosting-server-1, else the first enabled host.
pub fn pick_default(hosts: &[HostRef]) -> Option<HostRef> {
    let enabled = || hosts.iter().filter(|h| h.enabled);
    enabled().find(|h| h.is_default).or_else(|| enabled().find(|h| h.id == LEGACY_HOST_ID)).or_else(|| enabled().next()).cloned()
}

pub async fn default_host(db: &Database) -> Result<HostRef> {
    pick_default(&all(db).await?).ok_or_else(|| Error::msg("No LXD host is available"))
}

/// The host whose commands run on this machine (database plans, which rely on this machine's
/// nginx, firewall and backup directory). Falls back to kmerhosting-server-1.
pub async fn local_host(db: &Database) -> Result<HostRef> {
    let hosts = all(db).await?;
    Ok(hosts
        .iter()
        .find(|h| h.enabled && h.is_local() && h.id == LEGACY_HOST_ID)
        .or_else(|| hosts.iter().find(|h| h.enabled && h.is_local()))
        .cloned()
        .unwrap_or_else(|| Arc::new(Host::local(LEGACY_HOST_ID))))
}

/// A host by id (enabled or not: existing servers keep working on a disabled host).
pub async fn get(db: &Database, id: &str) -> Result<HostRef> {
    let hosts = all(db).await?;
    if let Some(host) = hosts.iter().find(|h| h.id == id) {
        return Ok(host.clone());
    }
    // Removed from the table, or the legacy id before the table has rows: local as before.
    if id == LEGACY_HOST_ID || id.is_empty() {
        return Ok(Arc::new(Host::local(LEGACY_HOST_ID)));
    }
    Err(Error::msg(format!("Unknown LXD host {id}")))
}

/// A host id given by a client for a new order: enabled and not in maintenance.
pub async fn orderable(db: &Database, id: &str) -> Result<Option<HostRef>> {
    Ok(all(db).await?.into_iter().find(|h| h.id == id && h.enabled && h.status != "maintenance"))
}

/// The host of an instance row, from `yts_instances.host_id`, else its order's `host_id`.
pub async fn for_instance_id(db: &Database, instance_id: &str) -> Result<HostRef> {
    let sql = r#"select coalesce(i.host_id, o.host_id) as "hostId"
       from public.yts_instances i left join public.yts_orders o on o.id=i.order_id where i.id=$1"#;
    host_from_query(db, sql, instance_id).await
}

/// The host of the server named `lxd_name` (names are unique across instances and orders, see
/// reconcile::allocate_short_instance_name). While provisioning, the order's host.
pub async fn for_lxd_name(db: &Database, lxd_name: &str) -> Result<HostRef> {
    let sql = r#"select coalesce(
         (select coalesce(i.host_id, o.host_id) from public.yts_instances i left join public.yts_orders o on o.id=i.order_id
           where i.lxd_name=$1 order by (i.status='deleted'), i.created_at desc limit 1),
         (select o.host_id from public.yts_orders o where lower(o.hostname)=lower($1) order by o.created_at desc limit 1)
       ) as "hostId""#;
    host_from_query(db, sql, lxd_name).await
}

/// The host of an order (`yts_orders.host_id`).
pub async fn for_order(db: &Database, order_id: &str) -> Result<HostRef> {
    host_from_query(db, r#"select host_id as "hostId" from public.yts_orders where id=$1"#, order_id).await
}

async fn host_from_query(db: &Database, sql: &str, key: &str) -> Result<HostRef> {
    let id = match db.query(sql, params![key]).await {
        Ok(r) => r.first().and_then(|r| r.get("hostId")).and_then(Value::as_str).unwrap_or("").to_string(),
        // Before the migration every server is on the first host.
        Err(e) if missing_column(&e) => String::new(),
        Err(e) => return Err(e.into()),
    };
    get(db, if id.is_empty() { LEGACY_HOST_ID } else { &id }).await
}

/// Seeds the cache (tests).
#[cfg(test)]
pub fn set_cache_for_tests(hosts: Vec<Host>) {
    *CACHE.lock().unwrap_or_else(|p| p.into_inner()) = Some((hosts.into_iter().map(Arc::new).collect(), Instant::now() + Duration::from_secs(3600)));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn remote() -> Host {
        Host { ssh_target: Some("root@77.216.160.185".into()), ..Host::local("host77") }
    }

    fn host(id: &str, enabled: bool, is_default: bool) -> HostRef {
        Arc::new(Host { enabled, is_default, ..Host::local(id) })
    }

    #[test]
    fn default_host_is_the_enabled_default_then_the_legacy_host() {
        let hosts = vec![host(LEGACY_HOST_ID, true, false), host("host77", true, true)];
        assert_eq!(pick_default(&hosts).unwrap().id, "host77");
        let hosts = vec![host("host77", false, true), host(LEGACY_HOST_ID, true, false)];
        assert_eq!(pick_default(&hosts).unwrap().id, LEGACY_HOST_ID);
        let hosts = vec![host("a", true, false), host("b", true, false)];
        assert_eq!(pick_default(&hosts).unwrap().id, "a");
        assert!(pick_default(&[host("a", false, false)]).is_none());
    }

    #[test]
    fn rows_parse_with_and_without_the_new_columns() {
        let h = Host::from_row(&json!({ "id": "host77", "name": "KmerHosting Server 2", "publicIpv4": "77.216.160.185", "enabled": true,
            "sshTarget": "root@77.216.160.185", "freeDomain": "Host77.KmerHosting.com.", "isDefault": true, "status": "recommended", "sortOrder": 1,
            "countryCode": "FR", "continentCode": "EU" }));
        assert_eq!((&h.to_public_json()["countryCode"], &h.to_public_json()["continentCode"]), (&json!("FR"), &json!("EU")));
        assert!(!h.is_local());
        assert_eq!(h.free_domain.as_deref(), Some("host77.kmerhosting.com"));
        assert_eq!(h.sort_order, 1);
        let legacy = Host::from_row(&json!({ "id": LEGACY_HOST_ID, "name": "x", "publicIpv4": "173.212.255.34", "enabled": true }));
        assert!(legacy.is_local());
        assert_eq!(legacy.status, "recommended");
        assert!(!legacy.is_default);
        let bad = Host::from_row(&json!({ "id": "h", "status": "overloaded" }));
        assert_eq!(bad.status, "recommended");
    }

    #[test]
    fn nginx_dirs_follow_the_host() {
        let h = Host { nginx_sites_dir: Some("/etc/nginx/sites-available/".into()), ..Host::local("x") };
        assert_eq!(h.nginx_dirs(), ("/etc/nginx/sites-available".into(), "/etc/nginx/sites-enabled".into()));
    }

    #[test]
    fn ssh_targets_are_validated() {
        for ok in ["root@77.216.160.185", "host77", "admin@host-77.example.com", "root@[::1]".replace(['[', ']'], "").as_str()] {
            assert!(is_valid_ssh_target(ok), "{ok}");
        }
        for bad in ["", "-oProxyCommand=sh", "root@host; rm -rf /", "a b", "root@@x", "$(id)", "x'y"] {
            assert!(!is_valid_ssh_target(bad), "{bad}");
        }
        assert!(ssh_args("-oProxyCommand=id", "true", false).is_err());
    }

    #[test]
    fn ssh_arguments_keep_the_target_after_the_options() {
        let args = ssh_args("root@1.2.3.4", "echo hi", false).unwrap();
        let dash = args.iter().position(|a| a == "--").unwrap();
        assert_eq!(&args[dash + 1..], &["root@1.2.3.4".to_string(), "echo hi".to_string()]);
        assert!(args.contains(&"ControlPath=/run/lxc-hosting-ssh-%C".to_string()));
        assert!(args.contains(&"BatchMode=yes".to_string()));
        let terminal = ssh_args("h", "x", true).unwrap();
        assert_eq!(terminal[0], "-tt");
        assert!(terminal.contains(&"ControlPath=none".to_string()));
    }

    /// What the remote shell receives must give back the exact words, whatever they contain.
    #[test]
    fn remote_lines_survive_the_remote_shell_unchanged() {
        let hostile = ["'; rm -rf / #", "$(touch /tmp/pwned)", "`id`", "a\"b", "x\ny", "back\\slash", "it's", "*", "--force", ""];
        let args: Vec<String> = hostile.iter().map(|s| s.to_string()).collect();
        // Plain program line (exec / file operations): one shell parse on the remote side.
        let line = remote_command_line("printf", &std::iter::once("%s\\0".to_string()).chain(args.iter().cloned()).collect::<Vec<_>>());
        let out = std::process::Command::new("sh").arg("-c").arg(&line).output().expect("sh");
        let words: Vec<String> = String::from_utf8(out.stdout).unwrap().split('\0').map(str::to_string).collect();
        assert_eq!(&words[..args.len()], args.as_slice());
        // lxc lines: quoted by lxc_command_line, then once more for `bash -lc` on the remote side.
        let lxc_line = lxd::lxc_command_line(&args).replacen("lxc ", "printf '%s\\0' ", 1);
        let wrapped = remote_bash_line(&lxc_line).replacen("bash -lc", "bash -c", 1);
        let out = std::process::Command::new("sh").arg("-c").arg(&wrapped).output().expect("sh");
        let words: Vec<String> = String::from_utf8(out.stdout).unwrap().split('\0').map(str::to_string).collect();
        assert_eq!(&words[..args.len()], args.as_slice());
        assert!(!std::path::Path::new("/tmp/pwned").exists());
    }

    #[test]
    fn remote_reads_stop_on_the_host_when_their_time_is_up() {
        assert_eq!(remote_time_limit("bash -lc 'x'", 30_000), "timeout -k 5 30 bash -lc 'x'");
        let started = std::time::Instant::now();
        let line = remote_time_limit(&remote_bash_line("sleep 20 </dev/null"), 900);
        let status = std::process::Command::new("sh").arg("-c").arg(&line).status().expect("sh");
        assert_eq!(status.code(), Some(124));
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn interactive_sessions_go_through_ssh_tt_for_remote_hosts() {
        let args = crate::args!["exec", "abc123", "--project", lxd::LXD_PROJECT, "--", "sh", "-lc", "echo '$1'"];
        let (program, local) = Host::local("x").interactive_lxc(&args).unwrap();
        assert_eq!((program.as_str(), local), ("lxc", args.clone()));
        let (program, ssh) = remote().interactive_lxc(&args).unwrap();
        assert_eq!(program, "ssh");
        assert_eq!(ssh[0], "-tt");
        assert_eq!(ssh.last().unwrap(), &remote_bash_line(&remote_command_line("lxc", &args)));
    }
}
