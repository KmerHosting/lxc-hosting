//! `POST /api/admin`: actions of the KmerHosting admin console on any customer LXC server.
//!
//! Only the admin console backend (the `admin-data-tools` edge function, after it has checked the
//! administrator session) can call it: every request carries an HMAC-SHA256 signature over its
//! timestamp, request id, method, path, body hash and admin id, made with
//! KMERHOSTING_ADMIN_API_SECRET (a different secret from the public API gateway). The timestamp
//! must be within 5 minutes and each request id is accepted once.
//!
//! Paths (header `x-kh-admin-path`):
//!   /instances/:id/action          {"action": "start"|"stop"|"restart"|"freeze"|"unfreeze"}
//!   /instances/:id/terminal-ticket  one-time root ticket (60 s) for the admin console terminal
//!   /instances/:id/logs             LXD log, console log, recent errors and boots, action history
//!   /instances/:id/check            {"check": "connections"|"listening"|"processes"|"mailqueue"|"traffic"}
//!
//! No delete, reinstall or password change exists here on purpose. Every call writes a yts_events
//! row naming the admin. Checks only read: their commands are fixed below, time-limited and capped.

use std::sync::LazyLock;

use axum::extract::State;
use axum::response::Response;
use regex::Regex;
use serde_json::{Value, json};

use crate::http::{ApiResult, Req, json as respond};
use crate::instance_access::{Owned, get_owned_instance, list_instance_events, record_instance_event};
use crate::lxd::{self, LXD_PROJECT};
use crate::params;
use crate::routes::internal::{hmac_hex, sha256_hex};
use crate::state::AppState;

pub const ADMIN_CLOCK_SKEW_MS: i64 = 300_000;
/// Output of one check or log section is cut to this many bytes.
pub const OUTPUT_CAP: usize = 64 * 1024;
const CHECK_TIMEOUT_MS: u64 = 15_000;

static ROUTE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^/instances/([0-9a-f-]{36})/(action|terminal-ticket|logs|check)$").expect("regex"));

pub struct AdminIdentity {
    pub admin_id: String,
    pub path: String,
}

fn header(req: &Req, name: &str) -> String {
    req.headers.get(name).and_then(|v| v.to_str().ok()).unwrap_or("").trim().to_string()
}

fn equal(left: &str, right: &str) -> bool {
    use subtle::ConstantTimeEq;
    left.len() == right.len() && bool::from(left.as_bytes().ct_eq(right.as_bytes()))
}

/// The string the admin console backend signs.
pub fn signing_string(timestamp: &str, request_id: &str, method: &str, path: &str, body_hash: &str, admin_id: &str) -> String {
    [timestamp, request_id, method, path, body_hash, admin_id].join(".")
}

/// Checks the admin headers; None for any failure (always answered with the same 401).
pub fn verify_admin(state: &AppState, req: &Req, now_ms: i64) -> Option<AdminIdentity> {
    let secret = state.config.admin_api_secret.clone().unwrap_or_default();
    if secret.chars().count() < 32 {
        return None;
    }
    let timestamp = header(req, "x-kh-admin-timestamp");
    let request_id = header(req, "x-kh-admin-request-id");
    let admin_id = header(req, "x-kh-admin-id");
    let path = header(req, "x-kh-admin-path");
    let body_hash = header(req, "x-kh-admin-body-hash");
    let signature = header(req, "x-kh-admin-signature");
    if [&timestamp, &request_id, &admin_id, &path, &body_hash, &signature].iter().any(|v| v.is_empty()) || request_id.len() > 128 || admin_id.len() > 64 {
        return None;
    }
    let seconds: i64 = timestamp.parse().ok()?;
    if (now_ms - seconds * 1000).abs() > ADMIN_CLOCK_SKEW_MS {
        return None;
    }
    if !equal(&body_hash, &sha256_hex(&req.body)) {
        return None;
    }
    let expected = hmac_hex(&secret, &signing_string(&timestamp, &request_id, req.method.as_str(), &path, &body_hash, &admin_id));
    if !equal(&expected, &signature) {
        return None;
    }
    if !state.replay.lock().unwrap_or_else(|p| p.into_inner()).claim(&format!("admin:{request_id}")) {
        return None;
    }
    Some(AdminIdentity { admin_id, path })
}

fn api_error(status: u16, code: &str, message: &str) -> Response {
    respond(status, json!({ "error": { "code": code, "message": message } }))
}

/// Admin actions and the LXD command each runs (`unfreeze` resumes a frozen server with start).
pub fn admin_action(action: &str) -> Option<(&'static str, &'static [&'static str])> {
    match action {
        "start" => Some(("start", &["stopped"])),
        "stop" => Some(("stop", &["running", "frozen"])),
        "restart" => Some(("restart", &["running"])),
        "freeze" => Some(("freeze", &["running"])),
        "unfreeze" => Some(("start", &["frozen"])),
        _ => None,
    }
}

/// The fixed, read-only script of each live check (run inside the container with `sh -c`).
pub fn check_script(check: &str) -> Option<&'static str> {
    match check {
        // Open TCP connections grouped by remote address and port, most first.
        "connections" => Some(
            "if command -v ss >/dev/null 2>&1; then ss -Htn state established 2>/dev/null | awk '{print $4}' | sort | uniq -c | sort -rn | head -n 40; \
             echo; echo \"Total established: $(ss -Htn state established 2>/dev/null | wc -l)\"; \
             else netstat -tn 2>/dev/null | awk '/ESTABLISHED/ {print $5}' | sort | uniq -c | sort -rn | head -n 40; fi",
        ),
        "listening" => Some("ss -tulpn 2>/dev/null || netstat -tulpn 2>/dev/null || echo 'Neither ss nor netstat is installed.'"),
        "processes" => Some("ps -eo pid,user,pcpu,pmem,etime,comm --sort=-pcpu 2>/dev/null | head -n 25 || ps aux | head -n 25"),
        "mailqueue" => Some(
            "if command -v postqueue >/dev/null 2>&1; then echo 'Postfix:'; postqueue -p 2>/dev/null | tail -n 1; \
             elif command -v exim >/dev/null 2>&1; then echo \"Exim queue: $(exim -bpc 2>/dev/null)\"; \
             elif command -v exim4 >/dev/null 2>&1; then echo \"Exim queue: $(exim4 -bpc 2>/dev/null)\"; \
             else echo 'No Postfix or Exim found in this server.'; fi",
        ),
        _ => None,
    }
}

/// Cuts text to `OUTPUT_CAP` bytes on a character boundary.
pub fn cap(text: &str) -> String {
    if text.len() <= OUTPUT_CAP {
        return text.to_string();
    }
    let mut end = OUTPUT_CAP;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}\n[output cut at {} KB]", &text[..end], OUTPUT_CAP / 1024)
}

async fn instance_by_id(state: &AppState, id: &str) -> crate::error::Result<Option<Owned>> {
    let owner = state.db.query("select user_id from public.yts_instances where id=$1 and status <> 'deleted' limit 1", params![id]).await?;
    let Some(user_id) = owner.rows.first().and_then(|r| r.get("user_id")).and_then(Value::as_str).map(str::to_string) else {
        return Ok(None);
    };
    get_owned_instance(&state.db, &user_id, id).await
}

async fn audit(state: &AppState, instance: &Owned, admin_id: &str, level: &str, message: &str, extra: Value) {
    let mut metadata = json!({ "adminId": admin_id, "byAdmin": true });
    if let (Some(m), Value::Object(e)) = (metadata.as_object_mut(), extra) {
        m.extend(e);
    }
    if let Err(e) = record_instance_event(&state.db, instance, level, message, metadata).await {
        tracing::error!("admin event not recorded: {}", e.message);
    }
}

async fn run(host: &crate::hosts::HostRef, args: Vec<String>, timeout_ms: u64) -> String {
    match lxd::lxc_t(host, args, timeout_ms).await {
        Ok(out) => {
            let text = if out.stdout.trim().is_empty() { out.stderr } else { out.stdout };
            cap(&text)
        }
        Err(e) => cap(&format!("Unavailable: {}", e.message)),
    }
}

fn exec(name: &str, script: &str) -> Vec<String> {
    crate::args!["exec", name, "--project", LXD_PROJECT, "--", "timeout", "12", "sh", "-c", script]
}

pub async fn post(State(state): State<AppState>, req: Req) -> ApiResult {
    let Some(identity) = verify_admin(&state, &req, crate::util::now_ms()) else {
        return Ok(api_error(401, "admin_auth_invalid", "Invalid admin authentication."));
    };
    let Some(m) = ROUTE.captures(&identity.path) else { return Ok(api_error(404, "not_found", "Unsupported admin route.")) };
    let (id, route) = (m[1].to_lowercase(), m[2].to_lowercase());
    let body: Value = serde_json::from_slice(&req.body).ok().filter(Value::is_object).unwrap_or_else(|| json!({}));
    let Some(instance) = instance_by_id(&state, &id).await? else {
        return Ok(api_error(404, "instance_not_found", "Instance not found."));
    };
    let admin_id = identity.admin_id.as_str();
    match route.as_str() {
        "action" => action(&state, &instance, admin_id, &body).await,
        "terminal-ticket" => terminal_ticket(&state, &instance, admin_id).await,
        "logs" => logs(&state, &instance, admin_id).await,
        _ => check(&state, &instance, admin_id, &body).await,
    }
}

async fn action(state: &AppState, instance: &Owned, admin_id: &str, body: &Value) -> ApiResult {
    let requested = body.get("action").and_then(Value::as_str).unwrap_or("");
    let Some((lxd_action, allowed)) = admin_action(requested) else {
        return Ok(api_error(400, "invalid_action", "Choose start, stop, restart, freeze or unfreeze."));
    };
    let host = instance.host(&state.db).await?;
    // A stop always works: it ends rescue mode first. Anything else waits for its end.
    let guard = if lxd_action == "stop" { state.instance_operation_in_rescue(instance.id()) } else { state.instance_operation(instance.id()) };
    let Some(_guard) = guard else {
        let rescue = state.rescue.known(instance.id()).then_some(crate::customer_text::RESCUE_ACTIVE);
        return Ok(api_error(409, "busy", rescue.unwrap_or("Another action is already in progress on this server.")));
    };
    if lxd_action == "stop" && state.rescue.known(instance.id()) {
        crate::rescue::end_before(state, instance.id(), crate::rescue::End::Administrator).await?;
        audit(state, instance, admin_id, "warning", crate::customer_text::RESCUE_ENDED, json!({ "action": requested, "status": "stopped" })).await;
        return Ok(respond(200, json!({ "ok": true, "status": "stopped" })));
    }
    let Some(runtime) = lxd::get_lxd_instance(&host, instance.lxd_name()).await? else {
        return Ok(api_error(503, "lxd_unavailable", "The LXD instance is unavailable."));
    };
    let current = lxd::status_of(&runtime);
    if !allowed.contains(&current) {
        return Ok(api_error(409, "invalid_state", &format!("Cannot {requested} a server that is {current}.")));
    }
    if let Err(e) = lxd::perform_instance_action(&host, instance.lxd_name(), lxd_action).await {
        audit(state, instance, admin_id, "error", &format!("Admin {requested} failed"), json!({ "action": requested, "error": e.message })).await;
        return Ok(api_error(502, "action_failed", &format!("Unable to {requested} the server.")));
    }
    let next = lxd::get_lxd_instance(&host, instance.lxd_name()).await?;
    let status = next.as_ref().map(lxd::status_of).unwrap_or(current);
    state.db.query("update public.yts_instances set status=$1, updated_at=now() where id=$2", params![status, instance.id()]).await?;
    audit(
        state,
        instance,
        admin_id,
        "warning",
        &format!("Instance {requested} by a KmerHosting administrator"),
        json!({ "action": requested, "status": status }),
    )
    .await;
    Ok(respond(200, json!({ "ok": true, "status": status })))
}

async fn terminal_ticket(state: &AppState, instance: &Owned, admin_id: &str) -> ApiResult {
    let container = match crate::rescue::terminal_target(state, instance).await? {
        Ok(name) => name,
        Err(_) => return Ok(api_error(409, "not_running", "The server must be running to open a terminal.")),
    };
    let secret = state.config.terminal_secret.as_deref().filter(|s| !s.is_empty());
    let (token, payload) = match crate::terminal_ticket::create_admin_terminal_ticket(secret, instance.user_id(), instance.id(), &container, admin_id) {
        Ok(t) => t,
        Err(e) => {
            tracing::error!("admin terminal ticket: {e}");
            return Ok(api_error(500, "ticket_failed", "Unable to open the terminal."));
        }
    };
    state
        .db
        .query(
            "insert into public.yts_terminal_tickets (nonce, user_id, instance_id, lxd_name, expires_at) values ($1,$2,$3,$4,to_timestamp($5))",
            params![&payload.nonce, &payload.user_id, &payload.instance_id, &payload.lxd_name, payload.exp],
        )
        .await?;
    audit(state, instance, admin_id, "warning", "Web terminal ticket issued to a KmerHosting administrator", json!({})).await;
    let origin = state.config.public_origin.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| "https://lxc.kmerhosting.com".into());
    let ws = format!("{}/terminal-ws", origin.replacen("https://", "wss://", 1).replacen("http://", "ws://", 1));
    Ok(respond(200, json!({ "ticket": token, "wsUrl": ws, "expiresAt": payload.exp })))
}

async fn logs(state: &AppState, instance: &Owned, admin_id: &str) -> ApiResult {
    let host = instance.host(&state.db).await?;
    let name = instance.lxd_name();
    let running = instance.status() == "running";
    let lxd_log = run(&host, crate::args!["info", name, "--project", LXD_PROJECT, "--show-log"], CHECK_TIMEOUT_MS).await;
    let console = run(&host, crate::args!["console", name, "--project", LXD_PROJECT, "--show-log"], CHECK_TIMEOUT_MS).await;
    let (errors, boots) = if running {
        (
            run(
                &host,
                exec(
                    name,
                    "journalctl -p err -n 60 --no-pager -q 2>/dev/null || tail -n 60 /var/log/syslog 2>/dev/null || tail -n 60 /var/log/messages 2>/dev/null",
                ),
                CHECK_TIMEOUT_MS,
            )
            .await,
            run(&host, exec(name, "journalctl --list-boots --no-pager 2>/dev/null | tail -n 8 || last -x reboot 2>/dev/null | head -n 8"), CHECK_TIMEOUT_MS)
                .await,
        )
    } else {
        ("The server is not running.".to_string(), "The server is not running.".to_string())
    };
    let history = list_instance_events(&state.db, instance.id(), 50, None).await?;
    audit(state, instance, admin_id, "info", "Logs viewed by a KmerHosting administrator", json!({})).await;
    Ok(respond(200, json!({ "lxdLog": lxd_log, "console": console, "errors": errors, "boots": boots, "history": history })))
}

async fn check(state: &AppState, instance: &Owned, admin_id: &str, body: &Value) -> ApiResult {
    let name = body.get("check").and_then(Value::as_str).unwrap_or("");
    let host = instance.host(&state.db).await?;
    let output = if name == "traffic" {
        let lxd_name = instance.lxd_name();
        let live = run(&host, crate::args!["query", format!("/1.0/instances/{lxd_name}/state?project={LXD_PROJECT}")], CHECK_TIMEOUT_MS).await;
        let counters = serde_json::from_str::<Value>(&live).ok().and_then(|v| v.get("network").cloned()).map(|n| traffic_summary(&n)).unwrap_or(live);
        let samples = state
            .db
            .query(
                r#"select sampled_at as "sampledAt", network_rx_bps as "rxBps", network_tx_bps as "txBps"
                   from public.yts_instance_metrics where instance_id=$1 order by sampled_at desc limit 12"#,
                params![instance.id()],
            )
            .await?;
        let lines: Vec<String> = samples
            .rows
            .iter()
            .map(|r| {
                format!(
                    "{}  rx {} bit/s  tx {} bit/s",
                    r.get("sampledAt").and_then(Value::as_str).unwrap_or(""),
                    r.get("rxBps").cloned().unwrap_or(Value::Null),
                    r.get("txBps").cloned().unwrap_or(Value::Null)
                )
            })
            .collect();
        cap(&format!("Live counters (since boot):\n{counters}\n\nRecent samples (5 min):\n{}", lines.join("\n")))
    } else {
        let Some(script) = check_script(name) else {
            return Ok(api_error(400, "invalid_check", "Choose connections, listening, processes, mailqueue or traffic."));
        };
        if instance.status() != "running" {
            return Ok(api_error(409, "not_running", "The server must be running for this check."));
        }
        run(&host, exec(instance.lxd_name(), script), CHECK_TIMEOUT_MS).await
    };
    audit(state, instance, admin_id, "info", "Live check run by a KmerHosting administrator", json!({ "check": name })).await;
    Ok(respond(200, json!({ "check": name, "output": output, "ranAt": chrono::Utc::now().to_rfc3339() })))
}

/// `eth0  rx 1.2 GB (3456 packets)  tx …` for every interface but lo.
pub fn traffic_summary(network: &Value) -> String {
    let Some(map) = network.as_object() else { return String::new() };
    let mut lines = Vec::new();
    for (iface, data) in map {
        if iface == "lo" {
            continue;
        }
        let c = &data["counters"];
        let n = |k: &str| c.get(k).and_then(Value::as_i64).unwrap_or(0);
        lines.push(format!(
            "{iface}  rx {:.2} GB ({} packets)  tx {:.2} GB ({} packets)",
            n("bytes_received") as f64 / 1e9,
            n("packets_received"),
            n("bytes_sent") as f64 / 1e9,
            n("packets_sent")
        ));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signed(state: &AppState, body: &str, ts: i64, id: &str, path: &str, tamper: bool) -> Req {
        let hash = sha256_hex(body.as_bytes());
        let secret = state.config.admin_api_secret.clone().unwrap();
        let ts = ts.to_string();
        let mut signature = hmac_hex(&secret, &signing_string(&ts, id, "POST", path, &hash, "admin-1"));
        if tamper {
            signature.replace_range(0..1, if signature.starts_with('0') { "1" } else { "0" });
        }
        let request = axum::http::Request::builder()
            .method("POST")
            .uri("/api/admin")
            .header("x-kh-admin-timestamp", ts)
            .header("x-kh-admin-request-id", id)
            .header("x-kh-admin-id", "admin-1")
            .header("x-kh-admin-signature", signature)
            .header("x-kh-admin-path", path)
            .header("x-kh-admin-body-hash", hash)
            .body(())
            .unwrap();
        let (parts, ()) = request.into_parts();
        Req { method: parts.method, uri: parts.uri, headers: parts.headers, body: bytes::Bytes::from(body.to_string()) }
    }

    const PATH: &str = "/instances/00000000-0000-0000-0000-000000000001/action";

    #[tokio::test]
    async fn admin_auth_checks_signature_body_clock_replay_and_secret() {
        let state = AppState::new(crate::config::Config::for_tests());
        let now = 1_800_000_000_000_i64;
        let ts = now / 1000;
        let ok = signed(&state, "{\"action\":\"stop\"}", ts, "a-1", PATH, false);
        let id = verify_admin(&state, &ok, now).expect("valid");
        assert_eq!((id.admin_id.as_str(), id.path.as_str()), ("admin-1", PATH));
        assert!(verify_admin(&state, &ok, now).is_none(), "replay");
        assert!(verify_admin(&state, &signed(&state, "{}", ts, "a-2", PATH, true), now).is_none(), "tampered");
        let mut changed = signed(&state, "{}", ts, "a-3", PATH, false);
        changed.body = bytes::Bytes::from_static(b"{\"action\":\"start\"}");
        assert!(verify_admin(&state, &changed, now).is_none(), "body changed");
        assert!(verify_admin(&state, &signed(&state, "{}", ts - 301, "a-4", PATH, false), now).is_none(), "too old");
        assert!(verify_admin(&state, &signed(&state, "{}", ts - 300, "a-5", PATH, false), now).is_some());
        // The public API gateway secret does not open admin routes.
        let gateway_secret = state.config.gateway_secret.clone().unwrap();
        let mut forged = signed(&state, "{}", ts, "a-6", PATH, false);
        let hash = sha256_hex(b"{}");
        let sig = hmac_hex(&gateway_secret, &signing_string(&ts.to_string(), "a-6", "POST", PATH, &hash, "admin-1"));
        forged.headers.insert("x-kh-admin-signature", sig.parse().unwrap());
        assert!(verify_admin(&state, &forged, now).is_none(), "gateway secret");
        // Missing or short secret turns the routes off.
        for secret in [None, Some("short".to_string())] {
            let mut config = crate::config::Config::for_tests();
            config.admin_api_secret = secret;
            let off = AppState::new(config);
            assert!(verify_admin(&off, &signed(&state, "{}", ts, "a-7", PATH, false), now).is_none());
        }
    }

    #[test]
    fn only_power_actions_exist() {
        assert_eq!(admin_action("unfreeze"), Some(("start", &["frozen"][..])));
        assert_eq!(admin_action("start").unwrap().1, &["stopped"]);
        for refused in ["delete", "reinstall", "root-password", "", "STOP"] {
            assert!(admin_action(refused).is_none(), "{refused}");
        }
        assert!(ROUTE.is_match(PATH));
        assert!(!ROUTE.is_match("/instances/00000000-0000-0000-0000-000000000001/reinstall"));
    }

    #[test]
    fn checks_are_fixed_and_capped() {
        for name in ["connections", "listening", "processes", "mailqueue"] {
            assert!(check_script(name).is_some(), "{name}");
        }
        assert!(check_script("rm -rf /").is_none());
        let big = "é".repeat(OUTPUT_CAP);
        let out = cap(&big);
        assert!(out.len() < OUTPUT_CAP + 64);
        assert!(out.ends_with("KB]"));
    }

    #[test]
    fn traffic_summary_skips_loopback() {
        let net = json!({ "lo": { "counters": { "bytes_sent": 1 } }, "eth0": { "counters": { "bytes_received": 2_000_000_000_i64, "bytes_sent": 1_000_000_000_i64, "packets_received": 5, "packets_sent": 6 } } });
        let s = traffic_summary(&net);
        assert!(s.starts_with("eth0  rx 2.00 GB (5 packets)  tx 1.00 GB (6 packets)"));
        assert!(!s.contains("lo "));
    }
}
