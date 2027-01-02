//! LXD: every container operation, through the `lxc` command (src/lib/server/lxd.ts).
//!
//! Commands are built from an argument list, each argument single-quoted
//! (`lxc 'arg' 'arg' </dev/null`), and run with `bash -lc`, exactly as the TypeScript runLxc did.
//! No argument is ever spliced into the command line unquoted, so customer input (host names,
//! keys, passwords, snapshot names) cannot inject shell syntax.

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::io::AsyncReadExt;

use crate::catalog;
use crate::db::Db;
use crate::error::{Error, Result};
use crate::guest;
use crate::hosts::{self, Host};
use crate::network::{self, ExtraPortsPlan, UdpPortPlan};
use crate::params;
use crate::state::AppState;
use crate::util::shell_quote;

pub const LXD_PROJECT: &str = "lxc-vps-hosting";
const PRIVATE_GATEWAY: &str = "10.241.35.1";
const MAX_BUFFER: usize = 1024 * 1024 * 4;

/// A failed command: the message node's execFile gave (`Command failed: ...`) and its output.
#[derive(Debug, Clone)]
pub struct CommandError {
    pub message: String,
    /// The exit code (`error.code` of node's execFile), when the command ran and failed.
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl std::fmt::Display for CommandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for CommandError {}

impl CommandError {
    pub fn new(message: impl Into<String>) -> CommandError {
        CommandError { message: message.into(), code: None, stdout: String::new(), stderr: String::new() }
    }
}

#[derive(Debug, Clone)]
pub struct Output {
    pub stdout: String,
    pub stderr: String,
}

/// Host programs a test copy may run: they only read or compute (disk usage, key generation).
pub const TEST_MODE_PROGRAMS: &[&str] = &["du", "openssl", "/usr/bin/openssl"];

/// The refusal of a command in test mode (DEPLOY-TEST.md).
pub fn test_mode_refusal(display: &str) -> CommandError {
    CommandError::new(format!("Test mode: this test copy does not run commands that change servers ({display})"))
}

/// `lxc` commands that only read: listing, inspection and GET queries. Everything else (create,
/// start, stop, delete, exec, file push, config set, snapshot, …) is refused in test mode.
pub fn lxc_reads_only(args: &[String]) -> bool {
    let first = args.first().map(String::as_str).unwrap_or_default();
    let second = args.get(1).map(String::as_str).unwrap_or_default();
    match first {
        "list" | "info" => true,
        "query" => {
            let mut method = "GET".to_string();
            for (index, arg) in args.iter().enumerate() {
                if arg == "-X" || arg == "--request" {
                    method = args.get(index + 1).cloned().unwrap_or_default();
                } else if let Some(value) = arg.strip_prefix("--request=").or_else(|| arg.strip_prefix("-X").filter(|v| !v.is_empty())) {
                    method = value.to_string();
                }
            }
            method.eq_ignore_ascii_case("GET")
        }
        "config" | "profile" | "network" | "storage" | "image" | "project" | "operation" => {
            matches!(second, "show" | "get" | "list" | "info" | "list-leases")
        }
        _ => false,
    }
}

/// Runs a program with arguments (no shell), a timeout and a 4 MB output cap (`execFile`).
/// In test mode only the programs of `TEST_MODE_PROGRAMS` run (`lxc` goes through `run_lxc`).
pub async fn exec_file(program: &str, args: &[String], timeout_ms: u64) -> Result<Output, CommandError> {
    if crate::config::test_mode() && !TEST_MODE_PROGRAMS.contains(&program) {
        return Err(test_mode_refusal(program));
    }
    exec_unchecked(program, args, None, timeout_ms).await
}

/// Runs a program on this machine with no test mode check, optionally feeding `input` on stdin
/// (hosts.rs runs every host command through it, after its own checks).
pub(crate) async fn exec_unchecked(program: &str, args: &[String], input: Option<&[u8]>, timeout_ms: u64) -> Result<Output, CommandError> {
    let display = std::iter::once(program.to_string()).chain(args.iter().cloned()).collect::<Vec<_>>().join(" ");
    let mut child = tokio::process::Command::new(program)
        .args(args)
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| CommandError::new(format!("spawn {program} ENOENT: {e}")))?;
    let mut out = child.stdout.take().expect("stdout");
    let mut err = child.stderr.take().expect("stderr");
    let stdin = child.stdin.take();
    let input = input.map(<[u8]>::to_vec);
    let work = async {
        let mut o = Vec::new();
        let mut e = Vec::new();
        let feed = async move {
            use tokio::io::AsyncWriteExt;
            if let (Some(mut stdin), Some(bytes)) = (stdin, input) {
                let _ = stdin.write_all(&bytes).await;
                let _ = stdin.shutdown().await;
            }
        };
        let (ro, re, ()) = tokio::join!(read_capped(&mut out, &mut o), read_capped(&mut err, &mut e), feed);
        let status = child.wait().await;
        (ro, re, status, o, e)
    };
    match tokio::time::timeout(Duration::from_millis(timeout_ms), work).await {
        Err(_) => Err(CommandError::new(format!("Command failed: {display}\n"))),
        Ok((ro, re, status, o, e)) => {
            let stdout = String::from_utf8_lossy(&o).into_owned();
            let stderr = String::from_utf8_lossy(&e).into_owned();
            if ro.is_err() || re.is_err() {
                return Err(CommandError { message: "stdout maxBuffer length exceeded".into(), code: None, stdout, stderr });
            }
            match status {
                Ok(s) if s.success() => Ok(Output { stdout, stderr }),
                Ok(s) => Err(CommandError { message: format!("Command failed: {display}\n{stderr}"), code: s.code(), stdout, stderr }),
                Err(_) => Err(CommandError { message: format!("Command failed: {display}\n{stderr}"), code: None, stdout, stderr }),
            }
        }
    }
}

async fn read_capped<R: tokio::io::AsyncRead + Unpin>(r: &mut R, buf: &mut Vec<u8>) -> Result<(), ()> {
    let mut chunk = [0u8; 16384];
    loop {
        match r.read(&mut chunk).await {
            Ok(0) => return Ok(()),
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if buf.len() > MAX_BUFFER {
                    return Err(());
                }
            }
            Err(_) => return Ok(()),
        }
    }
}

/// The exact shell command runLxc builds: every argument single-quoted.
pub fn lxc_command_line(args: &[String]) -> String {
    format!("lxc {} </dev/null", args.iter().map(|a| shell_quote(a)).collect::<Vec<_>>().join(" "))
}

/// `runLxc(args, timeout)` on `host` (locally, or over SSH for a remote host).
pub async fn run_lxc(host: &Host, args: &[String], timeout_ms: u64) -> Result<Output> {
    host.lxc(args, timeout_ms).await
}

/// `args!["a", b, ...]` builds a `Vec<String>`.
#[macro_export]
macro_rules! args {
    ($($x:expr),* $(,)?) => { ::std::vec::Vec::<::std::string::String>::from([$(::std::string::ToString::to_string(&$x)),*]) };
}

pub async fn lxc(host: &Host, args: Vec<String>) -> Result<Output> {
    host.lxc(&args, 120_000).await
}

pub async fn lxc_t(host: &Host, args: Vec<String>, timeout_ms: u64) -> Result<Output> {
    host.lxc(&args, timeout_ms).await
}

fn exec_sh(name: &str, script: &str) -> Vec<String> {
    args!["exec", name, "--project", LXD_PROJECT, "--", "sh", "-lc", script]
}

/// Sets root's password inside the container. The password never reaches an error: a failure
/// names the command without its script, so it stays out of events, API answers and logs.
async fn set_root_password(host: &Host, name: &str, password: &str, unlock: bool, timeout_ms: u64) -> Result<()> {
    if crate::config::test_mode() {
        return Err(test_mode_refusal("lxc exec").into());
    }
    let args = exec_sh(name, &guest::root_password_script(password, unlock));
    match host.lxc_unchecked(&args, timeout_ms).await {
        Ok(_) => Ok(()),
        Err(e) => Err(redact_root_password_error(e, name, password).into()),
    }
}

const REDACTED: &str = "[redacted]";

fn redact_root_password_error(e: CommandError, name: &str, password: &str) -> CommandError {
    // The password as typed, as the shell quotes it, and each run between quotes or backslashes
    // (what is left of it once quoted inside the script).
    let mut forms = vec![password.to_string(), shell_quote(password), password.replace('\'', "'\\''")];
    forms.extend(password.split(['\'', '"', '\\']).filter(|part| part.chars().count() >= 4).map(str::to_string));
    forms.retain(|form| !form.is_empty());
    forms.sort_by_key(|form| std::cmp::Reverse(form.len()));
    let scrub = |s: &str| forms.iter().fold(s.to_string(), |s, form| s.replace(form.as_str(), REDACTED));
    let stdout = scrub(&e.stdout);
    let stderr = scrub(&e.stderr);
    let message = if e.message.starts_with("Command failed:") {
        let shown = lxc_command_line(&exec_sh(name, "[root password script redacted]"));
        format!("Command failed: bash -lc {shown}\n{stderr}")
    } else {
        scrub(&e.message)
    };
    CommandError { message, code: e.code, stdout, stderr }
}

// The welcome message is cosmetic: it must never fail a deployment.
async fn apply_default_motd(host: &Host, name: &str) {
    if let Err(e) = lxc_t(host, exec_sh(name, guest::MOTD_BOOTSTRAP), 60_000).await {
        tracing::warn!("Unable to set the MOTD on {name}: {e}");
    }
}

pub fn private_ipv4_for_port(ssh_port: i64) -> Result<String> {
    let last = ssh_port - 2100;
    if !(20..=254).contains(&last) {
        return Err(Error::msg("No private IPv4 address is available"));
    }
    Ok(format!("10.241.35.{last}"))
}

/// running | frozen | stopped | failed | deploying.
pub fn map_lxd_status(status: Option<&str>) -> &'static str {
    match status.map(str::to_lowercase).as_deref() {
        Some("running") => "running",
        Some("frozen") => "frozen",
        Some("stopped") => "stopped",
        Some("error") => "failed",
        _ => "deploying",
    }
}

pub fn status_of(instance: &Value) -> &'static str {
    map_lxd_status(instance.get("status").and_then(Value::as_str))
}

pub async fn list_lxd_instances(host: &Host) -> Result<Vec<Value>> {
    let result = lxc_t(host, args!["list", "--project", LXD_PROJECT, "--format", "json"], 30_000).await?;
    let text = if result.stdout.is_empty() { "[]" } else { result.stdout.as_str() };
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Array(items)) => Ok(items),
        Ok(_) => Ok(vec![]),
        Err(e) => Err(Error::msg(e.to_string())),
    }
}

/// How long a listing is shared between pages, and how long a failed one is not tried again.
const SHARED_LIST_TTL: Duration = Duration::from_secs(3);
const SHARED_LIST_ERROR_TTL: Duration = Duration::from_secs(5);

struct SharedList {
    started: Instant,
    finished: Instant,
    result: std::result::Result<Arc<Vec<Value>>, String>,
}

impl SharedList {
    /// A listing started before the last change on the host is out of date. A failure is kept
    /// whatever changed, so a slow host is not asked again by every waiting page.
    fn is_fresh(&self, now: Instant, last_change: Option<Instant>) -> bool {
        let age = now.saturating_duration_since(self.finished);
        match self.result {
            Ok(_) => age < SHARED_LIST_TTL && last_change.is_none_or(|change| self.started > change),
            Err(_) => age < SHARED_LIST_ERROR_TTL,
        }
    }
}

type SharedListSlot = Arc<tokio::sync::Mutex<Option<SharedList>>>;
static SHARED_LISTS: LazyLock<Mutex<HashMap<String, SharedListSlot>>> = LazyLock::new(Default::default);
static LAST_CHANGES: LazyLock<Mutex<HashMap<String, Instant>>> = LazyLock::new(Default::default);

/// Called after every `lxc` command that can change something on the host.
pub(crate) fn note_host_change(host_id: &str) {
    LAST_CHANGES.lock().unwrap_or_else(|p| p.into_inner()).insert(host_id.to_string(), Instant::now());
}

/// The listing for pages that refresh by themselves: one `lxc list` at a time per host, shared by
/// everyone who asks meanwhile. Listing a host reads the state of all its servers, so one listing
/// per open page overloads it. Operations that need the exact state use `list_lxd_instances`.
pub async fn shared_lxd_instances(host: &Host) -> Result<Arc<Vec<Value>>> {
    let slot = SHARED_LISTS.lock().unwrap_or_else(|p| p.into_inner()).entry(host.id.clone()).or_default().clone();
    let host = host.clone();
    // Its own task: a visitor who leaves must not cancel the listing others wait for.
    let listing = tokio::spawn(async move {
        let mut cached = slot.lock().await;
        let last_change = LAST_CHANGES.lock().unwrap_or_else(|p| p.into_inner()).get(&host.id).copied();
        if let Some(list) = cached.as_ref().filter(|list| list.is_fresh(Instant::now(), last_change)) {
            return list.result.clone();
        }
        let started = Instant::now();
        let result = list_lxd_instances(&host).await.map(Arc::new).map_err(|e| e.to_string());
        *cached = Some(SharedList { started, finished: Instant::now(), result: result.clone() });
        result
    });
    listing.await.map_err(|e| Error::msg(e.to_string()))?.map_err(Error::msg)
}

/// One server, read alone: listing a host reads the state of all its servers and takes many times
/// longer. None only when it does not exist; a host that does not answer is an error.
pub async fn get_lxd_instance(host: &Host, name: &str) -> Result<Option<Value>> {
    if name.is_empty() {
        return Ok(None);
    }
    let endpoint = format!("/1.0/instances/{name}?project={LXD_PROJECT}&recursion=1");
    let mut retried = false;
    loop {
        match lxc_t(host, args!["query", &endpoint], 20_000).await {
            Ok(out) => return serde_json::from_str(&out.stdout).map(Some).map_err(|e| Error::msg(e.to_string())),
            Err(e) if e.detail().contains("Instance not found") => return Ok(None),
            Err(e) if retried => return Err(e),
            Err(e) => tracing::warn!("Reading {name} again: {e}"),
        }
        retried = true;
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

/// The server before a customer's action. None when it cannot be reached now, for any reason: the
/// action is then refused with `customer_text::NOT_RESPONDING` and nothing is changed.
pub async fn reachable_instance(host: &Host, name: &str) -> Option<Value> {
    match get_lxd_instance(host, name).await {
        Ok(Some(instance)) => Some(instance),
        Ok(None) => {
            tracing::error!("{name} does not exist on {}", host.id);
            None
        }
        Err(e) => {
            tracing::warn!("{name} cannot be reached: {e}");
            None
        }
    }
}

// Interfaces created inside the server by Docker, bridges or VPNs (`VIRTUAL_INTERFACE`).
fn is_virtual_interface(name: &str) -> bool {
    const PREFIXES: [&str; 18] =
        ["lo", "docker", "br-", "veth", "virbr", "lxcbr", "lxdbr", "cni", "flannel", "cali", "podman", "tailscale", "wg", "tun", "tap", "zt", "kube", "vxlan"];
    PREFIXES.iter().any(|p| name.starts_with(p))
}

/// Private IPv4/IPv6 of an LXD instance: eth0 first, then the first non-virtual interface.
pub fn get_lxd_addresses(instance: Option<&Value>) -> (Option<String>, Option<String>) {
    let networks: Vec<(&String, &Value)> =
        instance.and_then(|i| i.pointer("/state/network")).and_then(Value::as_object).map(|m| m.iter().collect()).unwrap_or_default();
    let ordered =
        networks.iter().filter(|(n, _)| n.as_str() == "eth0").chain(networks.iter().filter(|(n, _)| n.as_str() != "eth0" && !is_virtual_interface(n)));
    let addresses: Vec<&Value> = ordered.flat_map(|(_, net)| net.get("addresses").and_then(Value::as_array).into_iter().flatten()).collect();
    let pick = |family: &str, bad_prefix: &str| {
        addresses
            .iter()
            .find(|a| {
                let addr = a.get("address").and_then(Value::as_str).unwrap_or("");
                let scope = a.get("scope").and_then(Value::as_str).unwrap_or("");
                a.get("family").and_then(Value::as_str) == Some(family) && !addr.starts_with(bad_prefix) && (scope.is_empty() || scope == "global")
            })
            .and_then(|a| a.get("address").and_then(Value::as_str))
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    (pick("inet", "127."), pick("inet6", "fe80:"))
}

pub async fn perform_instance_action(host: &Host, name: &str, action: &str) -> Result<Output> {
    match action {
        "start" => lxc_t(host, args!["start", name, "--project", LXD_PROJECT], 60_000).await,
        "restart" => lxc_t(host, args!["restart", name, "--project", LXD_PROJECT, "--timeout", "30", "--force"], 75_000).await,
        "freeze" => lxc_t(host, args!["pause", name, "--project", LXD_PROJECT], 60_000).await,
        "stop" => lxc_t(host, args!["stop", name, "--project", LXD_PROJECT, "--timeout", "30", "--force"], 75_000).await,
        other => Err(Error::msg(format!("Unsupported action {other}"))),
    }
}

pub async fn list_instance_snapshots(host: &Host, name: &str) -> Result<Vec<Value>> {
    let endpoint = format!("/1.0/instances/{name}/snapshots?recursion=1&project={LXD_PROJECT}");
    let result = lxc_t(host, args!["query", endpoint], 30_000).await?;
    let text = if result.stdout.is_empty() { "[]" } else { result.stdout.as_str() };
    let items: Vec<Value> = serde_json::from_str(text).map_err(|e| Error::msg(e.to_string()))?;
    let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string);
    let mut snapshots: Vec<Value> = items
        .iter()
        .map(|snap| {
            json!({
                "name": snap.get("name").cloned().unwrap_or(Value::Null),
                "createdAt": s(snap, "created_at"),
                "expiresAt": s(snap, "expires_at"),
                "stateful": snap.get("stateful").map(crate::util::truthy).unwrap_or(false),
                "description": s(snap, "description"),
            })
        })
        .collect();
    // String(b.createdAt).localeCompare(String(a.createdAt)): newest first, null as "null".
    let key = |v: &Value| v.get("createdAt").and_then(Value::as_str).unwrap_or("null").to_string();
    snapshots.sort_by_key(|s| std::cmp::Reverse(key(s)));
    Ok(snapshots)
}

pub async fn create_instance_snapshot(host: &Host, name: &str, snapshot: &str) -> Result<Output> {
    lxc_t(host, args!["snapshot", name, snapshot, "--project", LXD_PROJECT], 180_000).await
}

pub async fn delete_instance_snapshot(host: &Host, name: &str, snapshot: &str) -> Result<Output> {
    lxc_t(host, args!["delete", format!("{name}/{snapshot}"), "--project", LXD_PROJECT], 180_000).await
}

/// Adds (or repairs) the server's UDP port. Safe to run again.
pub async fn ensure_instance_udp_port(state: &AppState, host: &Host, name: &str) -> Result<UdpPortPlan> {
    let Some(instance) = get_lxd_instance(host, name).await? else {
        return Ok(UdpPortPlan::Skip("not found in LXD".into()));
    };
    let row =
        state.db.query(r#"select ssh_host as "sshHost" from public.yts_instances where lxd_name=$1 and status <> 'deleted' limit 1"#, params![name]).await?;
    let ssh_host = row.first().and_then(|r| r.get("sshHost")).and_then(Value::as_str).map(str::to_string);
    let devices = instance.get("expanded_devices").cloned().unwrap_or_else(|| json!({}));
    let plan = network::plan_udp_port(&devices, ssh_host.as_deref());
    if let UdpPortPlan::Apply { device, replace, settings } = &plan {
        if *replace {
            lxc(host, args!["config", "device", "remove", name, device, "--project", LXD_PROJECT]).await?;
        }
        let mut a = args!["config", "device", "add", name, device, "proxy"];
        a.extend(settings.iter().cloned());
        a.extend(args!["--project", LXD_PROJECT]);
        lxc(host, a).await?;
    }
    Ok(plan)
}

/// Adds, repairs or removes the server's extra public ports, as its plan includes them.
pub async fn ensure_instance_extra_ports(state: &AppState, host: &Host, name: &str) -> Result<ExtraPortsPlan> {
    let Some(instance) = get_lxd_instance(host, name).await? else {
        return Ok(ExtraPortsPlan::Skip("not found in LXD".into()));
    };
    let row = state
        .db
        .query(
            r#"select i.ssh_host as "sshHost", i.ssh_port as "sshPort", i.plan_code as "planCode",
            (select min(h.ssh_port_start) from public.yts_hosts h where host(h.public_ipv4) = i.ssh_host) as "sshPortStart"
     from public.yts_instances i where i.lxd_name=$1 and i.status <> 'deleted' limit 1"#,
            params![name],
        )
        .await?;
    let Some(current) = row.into_first() else {
        return Ok(ExtraPortsPlan::Skip("no server record".into()));
    };
    let range = catalog::extra_port_range(
        current.get("planCode").and_then(Value::as_str),
        current.get("sshPort").and_then(Value::as_i64),
        current.get("sshPortStart").and_then(Value::as_i64),
    );
    let devices = instance.get("expanded_devices").cloned().unwrap_or_else(|| json!({}));
    let plan = network::plan_extra_ports(&devices, current.get("sshHost").and_then(Value::as_str), range.map(|r| (r.start, r.end)));
    if let ExtraPortsPlan::Apply { remove, add } = &plan {
        for device in remove {
            lxc(host, args!["config", "device", "remove", name, device, "--project", LXD_PROJECT]).await?;
        }
        for (device, settings) in add {
            let mut a = args!["config", "device", "add", name, device, "proxy"];
            a.extend(settings.iter().cloned());
            a.extend(args!["--project", LXD_PROJECT]);
            lxc(host, a).await?;
        }
    }
    Ok(plan)
}

pub async fn restore_instance_snapshot(state: &AppState, host: &Host, name: &str, snapshot: &str) -> Result<&'static str> {
    let before = get_lxd_instance(host, name).await?.ok_or_else(|| Error::msg(crate::customer_text::NOT_RESPONDING))?;
    let previous = status_of(&before);
    if previous == "running" || previous == "frozen" {
        lxc_t(host, args!["stop", name, "--project", LXD_PROJECT, "--force"], 75_000).await?;
    }
    lxc_t(host, args!["restore", name, snapshot, "--project", LXD_PROJECT], 240_000).await?;
    // A snapshot taken before the UDP port existed brings back the old device list.
    if let Err(e) = ensure_instance_udp_port(state, host, name).await {
        tracing::warn!("Unable to restore the UDP port of {name}: {e}");
    }
    if let Err(e) = ensure_instance_extra_ports(state, host, name).await {
        tracing::warn!("Unable to restore the extra ports of {name}: {e}");
    }
    if previous == "running" || previous == "frozen" {
        lxc_t(host, args!["start", name, "--project", LXD_PROJECT], 120_000).await?;
    }
    if previous == "frozen" {
        lxc_t(host, args!["pause", name, "--project", LXD_PROJECT], 60_000).await?;
    }
    let after = get_lxd_instance(host, name).await?;
    Ok(after.as_ref().map(status_of).unwrap_or("failed"))
}

pub struct ReinstallOptions<'a> {
    pub name: &'a str,
    pub distribution: &'a str,
    pub ipv4: Option<&'a str>,
    pub ssh_port: Option<i64>,
    pub ssh_public_key: Option<&'a str>,
    pub storage_gb: Option<i64>,
}

pub struct ReinstallResult {
    pub status: &'static str,
    pub ipv4: String,
    pub ipv6: Option<String>,
    pub snapshots_deleted: usize,
}

const SSH_RESTART: &str = "systemctl restart ssh >/dev/null 2>&1 || systemctl restart sshd >/dev/null 2>&1 || service ssh restart >/dev/null 2>&1 || service sshd restart >/dev/null 2>&1 || rc-service sshd restart >/dev/null 2>&1 || /usr/sbin/sshd >/dev/null 2>&1 || true";
const SSH_VERIFY: &str = "/usr/sbin/sshd -T | grep -qix 'permitrootlogin yes' && /usr/sbin/sshd -T | grep -qix 'passwordauthentication yes' && /usr/sbin/sshd -T | grep -qix 'kbdinteractiveauthentication no' && ip -4 route get 1.1.1.1 >/dev/null && (pgrep -x sshd >/dev/null || systemctl is-active --quiet ssh || systemctl is-active --quiet sshd)";

const SETUP_ATTEMPTS: u32 = 2;
const SETUP_PAUSE: Duration = Duration::from_secs(10);

/// Runs a setup script inside the server, twice at most: just after its first start a new system can
/// be too busy to answer in time. The scripts are safe to run again.
async fn setup_step(host: &Host, name: &str, what: &str, script: &str, timeout_ms: u64) -> Result<()> {
    let mut attempt = 1;
    loop {
        match lxc_t(host, exec_sh(name, script), timeout_ms).await {
            Ok(_) => return Ok(()),
            Err(e) if attempt >= SETUP_ATTEMPTS => return Err(e),
            Err(e) => tracing::warn!("{what} setup of {name} failed, trying again: {e}"),
        }
        attempt += 1;
        tokio::time::sleep(SETUP_PAUSE).await;
    }
}

/// Network, SSH, welcome message, root password and key of a system that just started, then a check
/// that SSH accepts connections. Safe to run again; without `password` the current one is kept.
async fn set_up_system(host: &Host, name: &str, ipv4: &str, password: Option<&str>, ssh_public_key: Option<&str>) -> Result<()> {
    // The network script itself waits up to 180 s for a slow system.
    setup_step(host, name, "Network", &guest::network_bootstrap(ipv4), 210_000).await?;
    setup_step(host, name, "SSH", guest::SSH_BOOTSTRAP, 240_000).await?;
    apply_default_motd(host, name).await;
    if let Some(password) = password
        && let Err(e) = set_root_password(host, name, password, true, 120_000).await
    {
        tracing::warn!("Password setup of {name} failed, trying again: {e}");
        tokio::time::sleep(SETUP_PAUSE).await;
        set_root_password(host, name, password, true, 120_000).await?;
    }
    if let Some(key) = ssh_public_key.filter(|k| !k.is_empty()) {
        let key = shell_quote(key);
        let script = format!(
            "mkdir -p /root/.ssh && touch {AUTHORIZED_KEYS} && {{ grep -qxF -- {key} {AUTHORIZED_KEYS} || printf '%s\\n' {key} >> {AUTHORIZED_KEYS}; }} && chmod 700 /root/.ssh && chmod 600 {AUTHORIZED_KEYS}"
        );
        setup_step(host, name, "Key", &script, 60_000).await?;
    }
    setup_step(host, name, "SSH service", &format!("{{ {SSH_RESTART}; }}; sleep 1; {SSH_VERIFY}"), 120_000).await
}

/// Whether SSH already accepts connections with the settings of a new server.
pub async fn is_ssh_ready(host: &Host, name: &str) -> bool {
    lxc_t(host, exec_sh(name, SSH_VERIFY), 60_000).await.is_ok()
}

/// The kind of an error raised before anything was erased.
pub const NOTHING_CHANGED: &str = "NothingChanged";
/// Its code when the image of the system does not exist any more.
pub const IMAGE_MISSING: &str = "image_missing";

/// The image must answer from the host before the old system is erased.
async fn require_image(host: &Host, image: &str) -> Result<()> {
    let mut retried = false;
    loop {
        match lxc_t(host, args!["image", "info", image], 60_000).await {
            Ok(_) => return Ok(()),
            Err(e) if e.detail().contains("couldn't be found") => return Err(Error::coded(NOTHING_CHANGED, IMAGE_MISSING, e.message)),
            Err(e) if retried => return Err(Error::coded(NOTHING_CHANGED, "image_unreachable", e.message)),
            Err(e) => tracing::warn!("Looking for the image {image} again: {e}"),
        }
        retried = true;
        tokio::time::sleep(SETUP_PAUSE).await;
    }
}

fn reinstall_ipv4(options: &ReinstallOptions<'_>) -> Result<String> {
    match (options.ipv4.filter(|s| !s.is_empty()), options.ssh_port) {
        (Some(ip), _) => Ok(ip.to_string()),
        (None, Some(port)) if port != 0 => private_ipv4_for_port(port),
        _ => Err(Error::msg("The instance network configuration is unavailable")),
    }
}

/// Erases the server and installs `distribution`. `on_rebuilt` runs as soon as the new system is on
/// the disk, before network and SSH setup (`finish_reinstall`, which can run again later).
pub async fn reinstall_instance<F, Fut>(host: &Host, options: ReinstallOptions<'_>, on_rebuilt: F) -> Result<ReinstallResult>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    let name = options.name;
    let before_erasing = |e: Error| Error::coded(NOTHING_CHANGED, "", e.message);
    let image = catalog::distro_alias(options.distribution).ok_or_else(|| before_erasing(Error::msg("Unsupported Linux distribution")))?;
    reinstall_ipv4(&options).map_err(before_erasing)?;
    require_image(host, image).await?;
    let snapshots = list_instance_snapshots(host, name).await.map_err(before_erasing)?;
    for snapshot in &snapshots {
        delete_instance_snapshot(host, name, snapshot.get("name").and_then(Value::as_str).unwrap_or("")).await?;
    }
    let rebuild = || lxc_t(host, args!["rebuild", image, name, "--project", LXD_PROJECT, "--force"], 360_000);
    if let Err(e) = rebuild().await {
        tracing::warn!("Reinstall of {name} failed, trying again: {e}");
        tokio::time::sleep(SETUP_PAUSE).await;
        rebuild().await?;
    }
    on_rebuilt().await;
    let password = random_password();
    let result = finish_reinstall(host, &options, Some(&password)).await?;
    Ok(ReinstallResult { snapshots_deleted: snapshots.len(), ..result })
}

/// Everything after the new system is on the disk: size, network, start, SSH. Safe to run again.
pub async fn finish_reinstall(host: &Host, options: &ReinstallOptions<'_>, password: Option<&str>) -> Result<ReinstallResult> {
    let name = options.name;
    let ipv4 = reinstall_ipv4(options)?;
    if let Some(gb) = options.storage_gb.filter(|g| *g != 0) {
        resize_instance_root_disk(host, name, gb).await?;
    }
    lxc(host, args!["config", "set", name, "user.network-config", guest::cloud_init_network_config(&ipv4), "--project", LXD_PROJECT]).await?;
    ensure_instance_network_isolation(host, name, &ipv4).await?;
    let rebuilt = get_lxd_instance(host, name).await?;
    if rebuilt.as_ref().map(status_of) != Some("running") {
        lxc_t(host, args!["start", name, "--project", LXD_PROJECT], 120_000).await?;
    }
    set_up_system(host, name, &ipv4, password, options.ssh_public_key).await?;
    let runtime = get_lxd_instance(host, name).await?.ok_or_else(|| Error::msg("Reinstalled instance is unavailable"))?;
    let (_, ipv6) = get_lxd_addresses(Some(&runtime));
    Ok(ReinstallResult {
        status: status_of(&runtime),
        // The configured address, never the one the reinstalled system reports.
        ipv4,
        ipv6,
        snapshots_deleted: 0,
    })
}

pub async fn apply_instance_plan_profile(host: &Host, name: &str, profile: &str) -> Result<Output> {
    lxc_t(host, args!["profile", "assign", name, format!("default,{profile}"), "--project", LXD_PROJECT], 180_000).await
}

/// The lxc arguments that set the root disk size: "override" copies the profile's root device onto
/// the instance; once the instance has its own root device the size must be changed with "set".
pub fn root_disk_resize_args(name: &str, size_gb: i64, has_local_root: bool) -> Vec<String> {
    if has_local_root {
        args!["config", "device", "set", name, "root", format!("size={size_gb}GiB"), "--project", LXD_PROJECT]
    } else {
        args!["config", "device", "override", name, "root", format!("size={size_gb}GiB"), "--project", LXD_PROJECT]
    }
}

pub async fn resize_instance_root_disk(host: &Host, name: &str, size_gb: i64) -> Result<()> {
    if size_gb <= 0 || size_gb > 2000 {
        return Err(Error::msg("Invalid LXC storage size"));
    }
    let instance = get_lxd_instance(host, name).await?;
    let has_local_root = instance.as_ref().and_then(|i| i.pointer("/devices/root")).is_some_and(crate::util::truthy);
    match lxc(host, root_disk_resize_args(name, size_gb, has_local_root)).await {
        Ok(_) => Ok(()),
        Err(e) if !has_local_root && e.detail().contains("already exists") => lxc(host, root_disk_resize_args(name, size_gb, true)).await.map(|_| ()),
        Err(e) => Err(e),
    }
}

pub async fn delete_managed_instance(host: &Host, name: &str, ssh_port: Option<i64>) -> Result<()> {
    lxc_t(host, args!["delete", name, "--project", LXD_PROJECT, "--force"], 240_000).await?;
    if let Some(port) = ssh_port.filter(|p| *p != 0) {
        let _ = host.exec("ufw", &args!["delete", "allow", format!("{port}/tcp")], 30_000).await;
    }
    Ok(())
}

pub async fn change_instance_root_password(host: &Host, name: &str, password: &str) -> Result<()> {
    set_root_password(host, name, password, false, 60_000).await
}

const AUTHORIZED_KEYS: &str = "/root/.ssh/authorized_keys";

pub async fn read_instance_authorized_keys(host: &Host, name: &str) -> Result<String> {
    Ok(lxc_t(host, exec_sh(name, &format!("cat {AUTHORIZED_KEYS} 2>/dev/null || true")), 30_000).await?.stdout)
}

pub async fn write_instance_authorized_keys(host: &Host, name: &str, content: &str) -> Result<()> {
    let script = format!(
        "mkdir -p /root/.ssh && chmod 700 /root/.ssh && printf '%s' {} > {AUTHORIZED_KEYS}.tmp && chmod 600 {AUTHORIZED_KEYS}.tmp && mv {AUTHORIZED_KEYS}.tmp {AUTHORIZED_KEYS}",
        shell_quote(content)
    );
    lxc_t(host, exec_sh(name, &script), 30_000).await.map(|_| ())
}

/// Rate of a server above its monthly traffic quota. The kernel refuses anything under about
/// 31 kbit/s with the burst LXD uses ("burst out of range"): 1kbit was never applied.
const QUOTA_RATE: &str = "64kbit";

pub async fn set_instance_traffic_blocked(host: &Host, name: &str, blocked: bool) -> Result<()> {
    if blocked {
        let _ = lxc_t(host, args!["config", "device", "override", name, "eth0", "--project", LXD_PROJECT], 30_000).await;
        let (ingress, egress) = (format!("limits.ingress={QUOTA_RATE}"), format!("limits.egress={QUOTA_RATE}"));
        lxc_t(host, args!["config", "device", "set", name, "eth0", ingress, egress, "--project", LXD_PROJECT], 30_000).await?;
        return Ok(());
    }
    // Only lift the block: the eth0 override also holds the network isolation keys. Put back the
    // plan's own limits (or none when the plan sets none).
    let limits = match profile_nic_limits(host, name).await {
        Ok(l) => Some(l),
        Err(e) => {
            tracing::warn!("Unable to read the plan NIC limits of {name}: {e}");
            None
        }
    };
    for key in ["limits.ingress", "limits.egress"] {
        let value = limits.as_ref().and_then(|l| l.iter().find(|(k, _)| k == key)).and_then(|(_, v)| v.clone());
        let a = match value.filter(|v| !v.is_empty()) {
            Some(v) => args!["config", "device", "set", name, "eth0", format!("{key}={v}"), "--project", LXD_PROJECT],
            None => args!["config", "device", "unset", name, "eth0", key, "--project", LXD_PROJECT],
        };
        let _ = lxc_t(host, a, 30_000).await;
    }
    Ok(())
}

/// limits.ingress/egress of the eth0 the instance's profiles define (the last profile wins).
async fn profile_nic_limits(host: &Host, name: &str) -> Result<Vec<(String, Option<String>)>> {
    let out = lxc_t(host, args!["list", name, "--project", LXD_PROJECT, "--format", "json"], 30_000).await?;
    let list: Vec<Value> = serde_json::from_str(if out.stdout.is_empty() { "[]" } else { &out.stdout }).map_err(|e| Error::msg(e.to_string()))?;
    let instance = list.iter().find(|i| i.get("name").and_then(Value::as_str) == Some(name));
    let mut limits = Vec::new();
    let profiles: Vec<String> = instance
        .and_then(|i| i.get("profiles"))
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|p| p.as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    for profile in profiles {
        let endpoint = format!("/1.0/profiles/{}?project={}", encode_uri_component(&profile), encode_uri_component(LXD_PROJECT));
        let result = lxc_t(host, args!["query", endpoint], 30_000).await?;
        let parsed: Value = serde_json::from_str(if result.stdout.is_empty() { "{}" } else { &result.stdout }).map_err(|e| Error::msg(e.to_string()))?;
        if let Some(eth0) = parsed.pointer("/devices/eth0") {
            let get = |k: &str| eth0.get(k).and_then(Value::as_str).map(str::to_string);
            limits = vec![("limits.ingress".into(), get("limits.ingress")), ("limits.egress".into(), get("limits.egress"))];
        }
    }
    Ok(limits)
}

/// `encodeURIComponent`.
pub fn encode_uri_component(s: &str) -> String {
    const KEEP: &percent_encoding_lite::AsciiSet = &percent_encoding_lite::KEEP;
    percent_encoding_lite::encode(s, KEEP)
}

mod percent_encoding_lite {
    pub struct AsciiSet;
    pub const KEEP: AsciiSet = AsciiSet;
    pub fn encode(s: &str, _: &AsciiSet) -> String {
        let mut out = String::new();
        for b in s.as_bytes() {
            let c = *b as char;
            if c.is_ascii_alphanumeric() || "-_.!~*'()".contains(c) {
                out.push(c);
            } else {
                out.push_str(&format!("%{b:02X}"));
            }
        }
        out
    }
}

/// IPv4 addresses LXD currently reports on eth0 inside the instance.
pub fn eth0_ipv4_addresses(instance: Option<&Value>) -> Vec<String> {
    instance
        .and_then(|i| i.pointer("/state/network/eth0/addresses"))
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter(|addr| {
                    let scope = addr.get("scope").and_then(Value::as_str).unwrap_or("");
                    addr.get("family").and_then(Value::as_str) == Some("inet") && (scope.is_empty() || scope == "global")
                })
                .filter_map(|addr| addr.get("address").and_then(Value::as_str).map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn looks_like_ipv4(s: &str) -> bool {
    let parts: Vec<&str> = s.split('.').collect();
    parts.len() == 4 && parts.iter().all(|p| (1..=3).contains(&p.len()) && p.bytes().all(|c| c.is_ascii_digit()))
}

/// Locks the instance NIC to its allocated private IPv4. Idempotent.
pub async fn ensure_instance_network_isolation(host: &Host, name: &str, ipv4: &str) -> Result<bool> {
    if !looks_like_ipv4(ipv4) {
        return Err(Error::msg(format!("Invalid private IPv4 for {name}")));
    }
    let instance = get_lxd_instance(host, name).await?.ok_or_else(|| Error::msg(format!("LXD instance {name} is unavailable")))?;
    let device = instance.pointer("/expanded_devices/eth0");
    if !network::is_bridged_nic(device) {
        return Err(Error::msg(format!("eth0 of {name} is not a bridged NIC")));
    }
    let settings = network::missing_isolation_settings(device, ipv4);
    if settings.is_empty() {
        return Ok(false);
    }
    let with_settings = |verb: &str| {
        let mut a = args!["config", "device", verb, name, "eth0"];
        a.extend(settings.iter().cloned());
        a.extend(args!["--project", LXD_PROJECT]);
        a
    };
    if instance.pointer("/devices/eth0").is_some_and(crate::util::truthy) {
        lxc_t(host, with_settings("set"), 60_000).await?;
    } else if let Err(e) = lxc_t(host, with_settings("override"), 60_000).await {
        // Created meanwhile (e.g. by a traffic block): set the keys on it instead.
        if !e.detail().contains("already exists") {
            return Err(e);
        }
        lxc_t(host, with_settings("set"), 60_000).await?;
    }
    if status_of(&instance) == "running" {
        restore_eth0_address(host, name, ipv4).await?;
    }
    Ok(true)
}

async fn restore_eth0_address(host: &Host, name: &str, ipv4: &str) -> Result<()> {
    for _ in 0..8 {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let current = get_lxd_instance(host, name).await.ok().flatten();
        if eth0_ipv4_addresses(current.as_ref()).iter().any(|a| a == ipv4) {
            return Ok(());
        }
    }
    tracing::warn!("Re-adding {ipv4} on eth0 of {name} after the NIC update");
    lxc_t(
        host,
        args![
            "exec",
            name,
            "--project",
            LXD_PROJECT,
            "--",
            "sh",
            "-c",
            format!("ip address add {ipv4}/24 dev eth0 2>/dev/null || true; ip link set eth0 up; ip route replace default via {PRIVATE_GATEWAY} dev eth0")
        ],
        30_000,
    )
    .await
    .map(|_| ())
}

/// Instance names from host names: lowercase, [a-z0-9-] only, 32 characters at most.
pub fn safe_name(value: &str) -> String {
    let replaced: String = value.to_lowercase().chars().map(|c| if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' { c } else { '-' }).collect();
    let trimmed = replaced.trim_matches('-');
    let cut: String = trimmed.chars().take(32).collect();
    if cut.is_empty() { "server".into() } else { cut }
}

pub fn random_password() -> String {
    const ALPHABET: &[u8] = b"abcdefghijkmnopqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let bytes: [u8; 18] = rand::random();
    bytes.iter().map(|b| ALPHABET[(*b as usize) % 57] as char).collect()
}

/// Remembers the root password chosen for a pool VPS until its provisioning job runs.
pub fn set_pending_root_password(state: &AppState, order_id: &str, password: &str) {
    let mut map = state.pending_root_passwords.lock().unwrap_or_else(|p| p.into_inner());
    map.insert(order_id.to_string(), (password.to_string(), std::time::Instant::now() + Duration::from_secs(3600)));
}

fn take_pending_root_password(state: &AppState, order_id: &str) -> Option<String> {
    let mut map = state.pending_root_passwords.lock().unwrap_or_else(|p| p.into_inner());
    let entry = map.remove(order_id);
    let now = std::time::Instant::now();
    map.retain(|_, (_, until)| *until >= now);
    entry.filter(|(_, until)| *until >= now).map(|(p, _)| p)
}

/// The settings (`key=value`) of `wanted` that the profile does not have yet.
fn profile_changes(profile: &Value, wanted: &[(&str, String)]) -> Vec<String> {
    let config = profile.get("config");
    wanted
        .iter()
        .filter(|(key, value)| config.and_then(|c| c.get(key)).and_then(Value::as_str) != Some(value.as_str()))
        .map(|(key, value)| format!("{key}={value}"))
        .collect()
}

/// Gives a shared profile these settings and root disk size, creating it from "LXC 512" the first
/// time. LXD applies each profile change to every server that uses it, which takes minutes on a
/// full host: nothing is written when the profile is already right.
pub async fn ensure_shared_profile(host: &Host, profile: &str, wanted: &[(&str, String)], root_size: &str, unset: &[&str]) -> Result<()> {
    let path = format!("/1.0/profiles/{}?project={LXD_PROJECT}", profile.replace(' ', "%20"));
    if lxc(host, args!["profile", "show", profile, "--project", LXD_PROJECT]).await.is_err() {
        lxc(host, args!["profile", "copy", "LXC 512", profile, "--project", LXD_PROJECT]).await?;
    }
    let current: Value = serde_json::from_str(&lxc(host, args!["query", path]).await?.stdout).map_err(|e| Error::msg(e.to_string()))?;
    let changes = profile_changes(&current, wanted);
    if !changes.is_empty() {
        let mut command = args!["profile", "set", profile];
        command.extend(changes);
        command.extend(args!["--project", LXD_PROJECT]);
        lxc(host, command).await?;
    }
    for key in unset {
        if current.get("config").and_then(|c| c.get(key)).is_some() {
            let _ = lxc(host, args!["profile", "unset", profile, key, "--project", LXD_PROJECT]).await;
        }
    }
    if current.pointer("/devices/root/size").and_then(Value::as_str) != Some(root_size) {
        lxc(host, args!["profile", "device", "set", profile, "root", "size", root_size, "--project", LXD_PROJECT]).await?;
    }
    Ok(())
}

/// Creates a profile by copying `from` and marking it as `product`, CPU allowance removed.
async fn ensure_sized_profile(host: &Host, profile: &str, from: &str, product: &str) -> Result<()> {
    if lxc(host, args!["profile", "show", profile, "--project", LXD_PROJECT]).await.is_ok() {
        return Ok(());
    }
    lxc(host, args!["profile", "copy", from, profile, "--project", LXD_PROJECT]).await?;
    lxc(host, args!["profile", "set", profile, "user.product", product, "--project", LXD_PROJECT]).await?;
    let _ = lxc(host, args!["profile", "unset", profile, "user.price", "--project", LXD_PROJECT]).await;
    // Full cores: the instance limits.cpu is the cap.
    let _ = lxc(host, args!["profile", "unset", profile, "limits.cpu.allowance", "--project", LXD_PROJECT]).await;
    Ok(())
}

/// Reseller VPS profile from "LXC 512": each pool VPS sets its own CPU, RAM and disk.
pub async fn ensure_reseller_vps_profile(host: &Host, profile: &str) -> Result<()> {
    ensure_sized_profile(host, profile, "LXC 512", "reseller-vps").await
}

/// Custom plan profile from "LXC 16G": each server sets its own CPU, RAM and disk.
pub async fn ensure_custom_plan_profile(host: &Host, profile: &str) -> Result<()> {
    ensure_sized_profile(host, profile, "LXC 16G", "custom-plan").await
}

/// Free VPS profile from "LXC 512": one full core, 256 MB RAM, 3 GB disk.
pub async fn ensure_free_vps_profile(host: &Host, profile: &str) -> Result<()> {
    let wanted = [("limits.memory", "256MiB"), ("limits.cpu", "1"), ("limits.processes", "300"), ("user.price", "$0/month"), ("user.product", "free-vps")]
        .map(|(key, value)| (key, value.to_string()));
    ensure_shared_profile(host, profile, &wanted, "3GiB", &["limits.cpu.allowance"]).await
}

fn s(v: &Value, k: &str) -> String {
    crate::util::str_of(v, k).to_string()
}

/// Provisions a paid order: reserves nothing (the allocation exists), creates the container and
/// sets up network, SSH, the welcome message and the root password. Returns the instance id.
pub async fn provision_order(state: &AppState, order_id: &str) -> Result<String> {
    let client = state.db.connect_client().await?;
    let prepared = prepare_provisioning(state, &client, order_id).await;
    let (order, allocation, instance_id, existing) = match prepared {
        Ok(Prepared::AlreadyRunning(id)) => return Ok(id),
        Ok(Prepared::Ready { order, allocation, instance_id, existing }) => (order, allocation, instance_id, existing),
        Err(e) => {
            client.rollback().await;
            return Err(e);
        }
    };
    drop(client);

    // The order's host (chosen at order time, never moved).
    let host = &*hosts::get(&state.db, order.get("host_id").and_then(Value::as_str).unwrap_or(hosts::LEGACY_HOST_ID)).await?;
    let lxd_name = safe_name(&s(&order, "hostname"));
    let ssh_port = allocation.get("sshPort").and_then(Value::as_i64).unwrap_or(0);
    let private_ipv4 = s(&allocation, "privateIpv4");
    let password = take_pending_root_password(state, order_id).unwrap_or_else(random_password);
    let plan_code = s(&order, "plan_code");
    let image = catalog::distro_alias(&s(&order, "distribution")).unwrap_or("ubuntu:24.04");
    let profile = s(&order, "lxd_profile");
    let database_plan = plan_code.starts_with("db-");
    if database_plan {
        crate::databases::ensure_database_profile(host, &plan_code, &profile).await?;
    }
    if plan_code == "free" {
        ensure_free_vps_profile(host, &profile).await?;
    }
    if order.get("pool_id").is_some_and(crate::util::truthy) {
        ensure_reseller_vps_profile(host, &profile).await?;
    }
    if catalog::is_custom_plan(Some(&plan_code)) {
        ensure_custom_plan_profile(host, &profile).await?;
    }

    let result = async {
        let partial = get_lxd_instance(host, &lxd_name).await?;
        if partial.is_some() && !existing {
            return Err(Error::msg("Generated LXD instance name already exists"));
        }
        if partial.is_some() {
            delete_managed_instance(host, &lxd_name, Some(ssh_port)).await?;
        }
        lxc_t(host, args!["init", image, &lxd_name, "--project", LXD_PROJECT, "--profile", &profile], 240_000).await?;
        let vcpu = order.get("vcpu").and_then(Value::as_i64).filter(|v| *v != 0);
        let ram = order.get("ram_mb").and_then(Value::as_i64).filter(|v| *v != 0);
        let disk = order.get("disk_gb").and_then(Value::as_i64).filter(|v| *v != 0);
        let storage = order.get("storage_blocks").and_then(Value::as_i64).unwrap_or(0);
        if let (Some(vcpu), Some(ram), Some(disk)) = (vcpu, ram, disk) {
            // Pool VPS and custom plans: the order's own size, on top of their shared profile.
            lxc(host, args!["config", "set", &lxd_name, "limits.cpu", vcpu, "limits.memory", format!("{ram}MiB"), "--project", LXD_PROJECT]).await?;
            resize_instance_root_disk(host, &lxd_name, disk).await?;
        } else if storage > 0 {
            // Extra storage bought with the server: the disk has its full size before the first start.
            let plan_disk = order.get("plan_disk_gb").and_then(Value::as_i64).filter(|v| *v > 0).ok_or_else(|| Error::msg("The plan has no disk size"))?;
            resize_instance_root_disk(host, &lxd_name, plan_disk + storage * crate::storage_addons::STORAGE_ADDON_GB_PER_BLOCK).await?;
        }
        lxc(host, args!["config", "set", &lxd_name, "user.network-config", guest::cloud_init_network_config(&private_ipv4), "--project", LXD_PROJECT]).await?;
        ensure_instance_network_isolation(host, &lxd_name, &private_ipv4).await?;
        lxc_t(host, args!["start", &lxd_name, "--project", LXD_PROJECT], 120_000).await?;
        set_up_system(host, &lxd_name, &private_ipv4, Some(&password), order.get("ssh_public_key").and_then(Value::as_str)).await?;
        if !database_plan {
            lxc(
                host,
                args![
                    "config",
                    "device",
                    "add",
                    &lxd_name,
                    format!("ssh{ssh_port}"),
                    "proxy",
                    format!("listen=tcp:0.0.0.0:{ssh_port}"),
                    "connect=tcp:127.0.0.1:22",
                    "--project",
                    LXD_PROJECT
                ],
            )
            .await?;
            let _ = host.exec("ufw", &args!["allow", format!("{ssh_port}/tcp")], 30_000).await;
            // Never fail a deployment over these ports: after a second try, the port check repairs them.
            for last in [false, true] {
                let udp = ensure_instance_udp_port(state, host, &lxd_name).await.err();
                let extra = ensure_instance_extra_ports(state, host, &lxd_name).await.err();
                let Some(e) = udp.or(extra) else { break };
                tracing::warn!("Unable to open the public ports of {lxd_name}: {e}");
                if !last {
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
            }
        }
        let list = lxc(host, args!["list", &lxd_name, "--project", LXD_PROJECT, "--format", "json"]).await?;
        let parsed: Value = serde_json::from_str(if list.stdout.is_empty() { "[]" } else { &list.stdout }).unwrap_or(Value::Null);
        let ipv6 = parsed
            .pointer("/0/state/network")
            .and_then(Value::as_object)
            .into_iter()
            .flat_map(|m| m.values())
            .flat_map(|net| net.get("addresses").and_then(Value::as_array).into_iter().flatten())
            .find(|a| a.get("family").and_then(Value::as_str) == Some("inet6") && !a.get("address").and_then(Value::as_str).unwrap_or("").starts_with("fe80:"))
            .and_then(|a| a.get("address").and_then(Value::as_str))
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        // The allocated address is the server's address, whatever it reports.
        state
            .db
            .query("update public.yts_instances set status='running',ipv4=$1,ipv6=$2,updated_at=now() where id=$3", params![&private_ipv4, ipv6, &instance_id])
            .await?;
        Ok::<(), Error>(())
    }
    .await;

    match result {
        Ok(()) => Ok(instance_id),
        Err(error) => {
            let _ = state.db.query("update public.yts_instances set status='failed',updated_at=now() where id=$1", params![&instance_id]).await;
            let _ = state
                .db
                .query(
                    "insert into public.yts_events (user_id, order_id, instance_id, level, message, metadata) values ($1, $2, $3, 'error', $4, $5)",
                    params![
                        s(&order, "user_id"),
                        s(&order, "id"),
                        &instance_id,
                        crate::customer_text::CREATION_ATTEMPT_FAILED,
                        json!({ "error": error.message })
                    ],
                )
                .await;
            Err(error)
        }
    }
}

enum Prepared {
    AlreadyRunning(String),
    Ready { order: Value, allocation: Value, instance_id: String, existing: bool },
}

async fn prepare_provisioning(state: &AppState, client: &Db, order_id: &str) -> Result<Prepared> {
    client.begin().await?;
    let order = client
        .query(
            "select o.id,o.user_id,o.plan_code,o.hostname,o.distribution,o.region,o.ssh_public_key,p.lxd_profile,o.billing_months,o.managed,
              o.pool_id,o.vcpu,o.ram_mb,o.disk_gb,p.disk_gb as plan_disk_gb,
              coalesce((to_jsonb(o)->>'storage_addon_blocks')::int,0) as storage_blocks,coalesce(o.host_id,$2) as host_id,
              coalesce((to_jsonb(o)->>'backups')::boolean,false) as backups
       from public.yts_orders o join public.yts_plans p on p.code=o.plan_code
       where o.id=$1 and o.status in ('paid','provisioning') for update of o",
            params![order_id, hosts::LEGACY_HOST_ID],
        )
        .await?
        .into_first()
        .ok_or_else(|| Error::msg("Order is not ready for provisioning"))?;
    let allocation = crate::capacity::get_order_allocation(client, order_id, true)
        .await?
        .filter(|a| crate::util::str_of(a, "status") != "released")
        .ok_or_else(|| Error::msg("Order network allocation is unavailable"))?;
    let current =
        client.query(r#"select id,status,lxd_name as "lxdName" from public.yts_instances where order_id=$1 for update"#, params![order_id]).await?.into_first();
    let (instance_id, existing) = if let Some(current) = current {
        let id = s(&current, "id");
        let host = hosts::get(&state.db, &s(&order, "host_id")).await?;
        let runtime = get_lxd_instance(&host, &s(&current, "lxdName")).await?;
        // Running in LXD is not enough: a start that timed out leaves a running container that
        // never got its SSH port (reconcile then marks it running). Finished means the port is there.
        let ssh_ready = s(&order, "plan_code").starts_with("db-")
            || allocation
                .get("sshPort")
                .and_then(Value::as_i64)
                .is_some_and(|port| runtime.as_ref().and_then(|r| r.pointer(&format!("/expanded_devices/ssh{port}"))).is_some());
        if s(&current, "status") == "running" && runtime.as_ref().map(status_of) == Some("running") && ssh_ready {
            client.commit().await?;
            return Ok(Prepared::AlreadyRunning(id));
        }
        client
            .query(
                "update public.yts_instances set status='deploying',ssh_host=$1,ssh_port=$2,ipv4=$3,host_id=$5,updated_at=now() where id=$4",
                params![
                    allocation.get("publicIpv4").cloned(),
                    allocation.get("sshPort").cloned(),
                    allocation.get("privateIpv4").cloned(),
                    &id,
                    order.get("host_id").cloned()
                ],
            )
            .await?;
        (id, true)
    } else {
        let inserted = client
            .query(
                "insert into public.yts_instances
          (user_id,order_id,plan_code,lxd_name,hostname,status,ssh_host,ssh_port,region,distribution,root_password,ipv4,
           billing_months,managed,billing_cycle_started_at,renews_at,auto_renew,pool_id,host_id,storage_addon_blocks)
         values ($1,$2,$3,$4,$5,'deploying',$6,$7,$8,$9,$10,$11,$12::smallint,$13,now(),now()+make_interval(months => $14::integer),
           -- A free-grant order never renews by itself: the customer chooses to pay when it ends.
           -- A Free VPS neither: it is free indefinitely.
           -- A pool VPS is billed through its pool in the dash, never renewed here.
           not (coalesce((select o.free_grant from public.yts_orders o where o.id=$2),false) or $3 = 'free' or $15::uuid is not null),
           $15::uuid,$16,$17::int) returning id",
                params![
                    order.get("user_id").cloned(),
                    order.get("id").cloned(),
                    order.get("plan_code").cloned(),
                    safe_name(&s(&order, "hostname")),
                    order.get("hostname").cloned(),
                    allocation.get("publicIpv4").cloned(),
                    allocation.get("sshPort").cloned(),
                    order.get("region").cloned(),
                    order.get("distribution").cloned(),
                    None::<String>,
                    allocation.get("privateIpv4").cloned(),
                    order.get("billing_months").cloned(),
                    order.get("managed").cloned(),
                    order.get("billing_months").cloned(),
                    order.get("pool_id").cloned(),
                    order.get("host_id").cloned(),
                    order.get("storage_blocks").cloned()
                ],
            )
            .await?;
        (inserted.first().map(|r| s(r, "id")).unwrap_or_default(), false)
    };
    crate::capacity::attach_allocation(client, &s(&allocation, "id"), &instance_id).await?;
    if order.get("backups").is_some_and(crate::util::truthy) {
        crate::server_backups::start_with_server(client, &instance_id).await?;
    }
    client.query("update public.yts_orders set status='provisioning',provisioning_error=null,updated_at=now() where id=$1", params![order_id]).await?;
    client.commit().await?;
    Ok(Prepared::Ready { order, allocation, instance_id, existing })
}

pub async fn cleanup_failed_provisioning(state: &AppState, order_id: &str) -> Result<()> {
    let result = state
        .db
        .query(
            r#"select i.lxd_name as "lxdName",a.ssh_port as "sshPort"
     from public.yts_instances i left join public.yts_allocations a on a.order_id=i.order_id
     where i.order_id=$1 limit 1"#,
            params![order_id],
        )
        .await?;
    let Some(instance) = result.into_first() else { return Ok(()) };
    let host = &*hosts::for_order(&state.db, order_id).await?;
    let name = s(&instance, "lxdName");
    if get_lxd_instance(host, &name).await?.is_some() {
        delete_managed_instance(host, &name, instance.get("sshPort").and_then(Value::as_i64)).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn a_failed_root_password_change_never_shows_the_password() {
        let password = "It's-S3cret pass";
        let script = guest::root_password_script(password, false);
        // The real command line, run so that it fails (no container): what the error would carry.
        let failing = format!("printf '%s\\n' {} >&2; echo {} ; exit 3", shell_quote(&script), shell_quote(password));
        let e = exec_file("bash", &["-lc".to_string(), failing], 10_000).await.expect_err("the command fails");
        assert!(e.message.contains("S3cret"), "the raw error shows the password, which is why it is redacted");
        let redacted = redact_root_password_error(e, "kh-test", password);
        let error: Error = redacted.clone().into();
        for text in [&redacted.message, &redacted.stdout, &redacted.stderr, &error.message, &error.stderr, &error.to_string()] {
            assert!(!text.contains("S3cret"), "password leaked: {text}");
        }
        assert!(redacted.message.starts_with("Command failed: bash -lc lxc 'exec' 'kh-test'"));
        assert!(redacted.message.contains("[root password script redacted]"));
        assert_eq!(redacted.code, Some(3));
    }

    #[test]
    fn redaction_also_covers_timeouts_and_other_messages() {
        let password = "another-S3cret";
        let timeout = CommandError::new(format!("Command failed: bash -lc lxc 'exec' 'kh' -- {password}\n"));
        assert!(!redact_root_password_error(timeout, "kh", password).message.contains("S3cret"));
        let other = CommandError::new(format!("stdout maxBuffer length exceeded {password}"));
        assert!(!redact_root_password_error(other, "kh", password).message.contains("S3cret"));
    }

    use super::*;

    #[test]
    fn command_line_quotes_every_argument() {
        let line = lxc_command_line(&args!["exec", "abc", "--", "sh", "-lc", "echo 'x'; $(id)"]);
        assert_eq!(line, "lxc 'exec' 'abc' '--' 'sh' '-lc' 'echo '\\''x'\\''; $(id)' </dev/null");
    }

    #[test]
    fn statuses_map_like_lxd_ts() {
        assert_eq!(map_lxd_status(Some("Running")), "running");
        assert_eq!(map_lxd_status(Some("Error")), "failed");
        assert_eq!(map_lxd_status(None), "deploying");
    }

    // tests/lxd-addresses.test.ts
    #[test]
    fn addresses_ignore_docker_bridges() {
        let instance = json!({ "state": { "network": {
            "docker0": { "addresses": [{ "family": "inet", "address": "172.17.0.1", "scope": "global" }] },
            "br-1234": { "addresses": [{ "family": "inet", "address": "172.18.0.1", "scope": "global" }] },
            "eth0": { "addresses": [
                { "family": "inet", "address": "10.241.35.104", "scope": "global" },
                { "family": "inet6", "address": "fe80::1", "scope": "link" },
                { "family": "inet6", "address": "fd42::104", "scope": "global" }
            ] },
            "lo": { "addresses": [{ "family": "inet", "address": "127.0.0.1", "scope": "local" }] }
        } } });
        assert_eq!(get_lxd_addresses(Some(&instance)), (Some("10.241.35.104".into()), Some("fd42::104".into())));
        let only_docker = json!({ "state": { "network": { "docker0": { "addresses": [{ "family": "inet", "address": "172.17.0.1" }] } } } });
        assert_eq!(get_lxd_addresses(Some(&only_docker)), (None, None));
        let ens = json!({ "state": { "network": { "ens3": { "addresses": [{ "family": "inet", "address": "10.241.35.9" }] } } } });
        assert_eq!(get_lxd_addresses(Some(&ens)).0.as_deref(), Some("10.241.35.9"));
    }

    // tests/reinstall-root-disk.test.ts
    #[test]
    fn root_disk_resize_uses_set_once_local() {
        assert_eq!(root_disk_resize_args("abc", 40, false), args!["config", "device", "override", "abc", "root", "size=40GiB", "--project", LXD_PROJECT]);
        assert_eq!(root_disk_resize_args("abc", 40, true), args!["config", "device", "set", "abc", "root", "size=40GiB", "--project", LXD_PROJECT]);
    }

    #[test]
    fn safe_names_and_passwords() {
        assert_eq!(safe_name("My Server!"), "my-server");
        assert_eq!(safe_name("---"), "server");
        assert_eq!(safe_name(&"a".repeat(40)).len(), 32);
        let p = random_password();
        assert_eq!(p.len(), 18);
        assert!(p.chars().all(|c| c.is_ascii_alphanumeric() && !"lIO01".contains(c)));
        assert_eq!(private_ipv4_for_port(2204).unwrap(), "10.241.35.104");
        assert!(private_ipv4_for_port(2100).is_err());
    }

    #[test]
    fn uri_component_encoding() {
        assert_eq!(encode_uri_component("LXC 512"), "LXC%20512");
        assert_eq!(encode_uri_component("a/b?c"), "a%2Fb%3Fc");
    }
}

#[cfg(test)]
mod shared_state_tests {
    use super::*;

    #[test]
    fn a_profile_that_is_already_right_needs_no_change() {
        let profile = json!({ "config": { "limits.cpu": "1", "limits.memory": "256MiB" } });
        let wanted = |memory: &str| [("limits.cpu", "1".to_string()), ("limits.memory", memory.to_string())];
        assert!(profile_changes(&profile, &wanted("256MiB")).is_empty());
        assert_eq!(profile_changes(&profile, &wanted("512MiB")), ["limits.memory=512MiB"]);
        assert_eq!(profile_changes(&json!({}), &wanted("256MiB")).len(), 2);
    }

    #[test]
    fn a_shared_listing_expires_and_never_hides_a_change() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let list = |result| SharedList { started: at(1000), finished: at(2000), result };
        let ok = list(Ok(Arc::new(vec![])));
        assert!(ok.is_fresh(at(4000), None));
        assert!(!ok.is_fresh(at(5000), None));
        assert!(ok.is_fresh(at(3000), Some(at(500))));
        // The change ended while the listing was running, or after it.
        assert!(!ok.is_fresh(at(3000), Some(at(1500))));
        assert!(!ok.is_fresh(at(3000), Some(at(2500))));
        let failed = list(Err("slow".into()));
        assert!(failed.is_fresh(at(6000), Some(at(2500))));
        assert!(!failed.is_fresh(at(7000), None));
    }
}
