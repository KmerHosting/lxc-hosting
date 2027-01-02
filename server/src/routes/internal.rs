//! /api/internal (src/routes/api.internal.ts): the public API of the dash reaches the LXC portal
//! through this signed gateway. Every request carries an HMAC-SHA256 signature over its timestamp,
//! request id, method, path, body hash and user id, made with KMERHOSTING_GATEWAY_SECRET; the body
//! hash must match the raw body, the timestamp must be within 5 minutes, and each request id is
//! accepted once (replay guard over the 10-minute span).

use std::sync::LazyLock;

use axum::extract::State;
use axum::response::Response;
use hmac::{Hmac, KeyInit, Mac};
use regex::Regex;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::billing_actions::{storage_purchase_action, storage_quote_action, upgrade_purchase_action, upgrade_quote_action};
use crate::domain_proxy::{domain_dns_target, resolve4};
use crate::error::Error;
use crate::http::{ApiResult, AppError, Req, json as respond};
use crate::instance_access::{Owned, get_owned_instance, record_instance_event};
use crate::instance_domains::{MAX_FREE_SUBDOMAINS, check_instance_domain, create_domain, delete_domain, list_domains, update_domain};
use crate::lxd;
use crate::reseller_pools;
use crate::ssh_keys::{MAX_SSH_KEYS, add_ssh_key, list_ssh_keys, remove_ssh_key};
use crate::state::AppState;
use crate::util::{js_string, truthy};
use crate::{customer_text, params, system_images};

/// API-key scope required by each internal gateway path (internal-scopes.ts). The gateway (dash)
/// enforces scopes before it signs a request to /api/internal; this map is the contract the dash
/// scope list must mirror.
pub const INTERNAL_SCOPES: [(&str, &str); 19] = [
    ("/instances", "lxc:read"),
    ("/instances/:id", "lxc:read"),
    ("/instances/:id/metrics", "lxc:read"),
    ("/instances/:id/actions", "power:write"),
    ("/instances/:id/snapshots", "snapshots:write"),
    ("/instances/:id/root-password", "credentials:write"),
    ("/instances/:id/reinstall", "reinstall"),
    ("/instances/:id/terminal-ticket", "terminal:access"),
    ("/instances/:id/subscription", "subscription:write"),
    ("/instances/:id/domains", "domains:write"),
    ("/instances/:id/upgrade", "upgrade:write"),
    ("/instances/:id/storage-addon", "storage:write"),
    ("/instances/:id/ssh-keys", "ssh-keys:write"),
    ("/instances/:id/backups", "backups:write"),
    ("/instances/:id/rescue", "power:write"),
    // Reseller VPS pools: called by the dash itself (Reseller view and admin activation), not by API keys.
    ("/pools", "reseller:pools"),
    ("/pools/:id/instances", "reseller:pools"),
    ("/pools/:id/instances/:instanceId", "reseller:pools"),
    ("/pools/:id/status", "reseller:pools"),
];

pub const NEW_INTERNAL_SCOPES: [&str; 4] = ["domains:write", "upgrade:write", "storage:write", "ssh-keys:write"];

pub fn internal_scope(path: &str) -> Option<&'static str> {
    INTERNAL_SCOPES.iter().find(|(p, _)| *p == path).map(|(_, s)| *s)
}

pub const GATEWAY_CLOCK_SKEW_MS: i64 = 300_000;
const INSTANCE_COLUMNS: &str = r#"id,plan_code as "planCode",hostname,status,ipv4,ipv6,coalesce((select h.country_code from public.yts_hosts h where h.id=host_id),region) as region,distribution,created_at as "createdAt",renews_at as "renewsAt",billing_status as "billingStatus",auto_renew as "autoRenew",pool_id as "poolId""#;

/// `String(value ?? "").trim()`
fn clean(value: Option<&Value>) -> String {
    js_string(value).trim().to_string()
}

fn header(req: &Req, name: &str) -> String {
    // `Headers.get` joins repeated values with ", ".
    let values: Vec<&str> = req.headers.get_all(name).iter().filter_map(|v| v.to_str().ok()).collect();
    values.join(", ").trim().to_string()
}

pub fn sha256_hex(value: &[u8]) -> String {
    hex::encode(Sha256::digest(value))
}

pub fn hmac_hex(secret: &str, value: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("HMAC takes any key length");
    mac.update(value.as_bytes());
    hex::encode(mac.finalize().into_bytes())
}

/// Constant-time comparison (the TypeScript `equal`).
fn equal(left: &str, right: &str) -> bool {
    use subtle::ConstantTimeEq;
    left.len() == right.len() && bool::from(left.as_bytes().ct_eq(right.as_bytes()))
}

pub struct Identity {
    pub user_id: String,
    pub path: String,
}

/// Checks the gateway headers; None for any failure (always answered with the same 401).
pub fn verify_gateway(state: &AppState, req: &Req, raw: &[u8], now_ms: i64) -> Option<Identity> {
    let timestamp = header(req, "x-kmerhosting-gateway-timestamp");
    let request_id = header(req, "x-kmerhosting-gateway-request-id");
    let user_id = header(req, "x-kmerhosting-gateway-user-id");
    let signature = header(req, "x-kmerhosting-gateway-signature");
    let path = header(req, "x-kmerhosting-gateway-path");
    let body_hash = header(req, "x-kmerhosting-gateway-body-hash");
    let secret = state.config.gateway_secret.clone().unwrap_or_default();
    let seconds = crate::zod::js_number(&Value::String(timestamp.clone()));
    let skew_ok = ((now_ms as f64) - seconds * 1000.0).abs() <= GATEWAY_CLOCK_SKEW_MS as f64;
    if timestamp.is_empty()
        || request_id.is_empty()
        || user_id.is_empty()
        || signature.is_empty()
        || path.is_empty()
        || body_hash.is_empty()
        || crate::zod::len16(&secret) < 32
        || !skew_ok
    {
        return None;
    }
    if !equal(&body_hash, &sha256_hex(raw)) {
        return None;
    }
    let expected = hmac_hex(&secret, &[timestamp.as_str(), &request_id, req.method.as_str(), &path, &body_hash, &user_id].join("."));
    if !equal(&expected, &signature) {
        return None;
    }
    // A signed request is valid for 5 minutes either side of its timestamp: remember its id for the
    // whole 10-minute span so the same request cannot be sent twice. Only verified ids are stored.
    if !state.replay.lock().unwrap_or_else(|p| p.into_inner()).claim(&request_id) {
        return None;
    }
    Some(Identity { user_id, path })
}

fn api_error(status: u16, code: &str, message: &str) -> Response {
    respond(status, json!({ "error": { "code": code, "message": message } }))
}

fn auth_invalid() -> Response {
    api_error(401, "gateway_auth_invalid", "Invalid API gateway authentication.")
}

fn not_found() -> Response {
    api_error(404, "not_found", "Unsupported internal API route.")
}

fn invalid_body() -> Response {
    api_error(400, "invalid_request", "Request body must be a JSON object.")
}

/// Portal handlers return `{ error: "message" }`; the public API contract is `{ error: { code, message } }`.
fn gateway_result((status, body): (u16, Value)) -> Response {
    let Some(message) = body.get("error").and_then(Value::as_str).map(str::to_string) else { return respond(status, body) };
    let code = match status {
        400 => "invalid_request",
        404 => "not_found",
        409 => "conflict",
        502 => "upstream_failed",
        _ => "request_failed",
    };
    let mut rest = body;
    if let Some(map) = rest.as_object_mut() {
        map.remove("error");
        map.insert("error".into(), json!({ "code": code, "message": message }));
    }
    respond(status, rest)
}

/// `JSON.parse(raw || "{}")`, kept only when it is a plain object.
fn parse_body(raw: &str) -> Option<Value> {
    let body: Value = serde_json::from_str(if raw.is_empty() { "{}" } else { raw }).ok()?;
    body.is_object().then_some(body)
}

/// `JSON.parse(raw || "{}") as {...}` where the handler then reads fields: invalid JSON or `null`
/// throw (500 in the TypeScript server); any other non-object reads every field as undefined.
fn parse_loose(raw: &str) -> Result<Value, AppError> {
    let body: Value = serde_json::from_str(if raw.is_empty() { "{}" } else { raw }).map_err(AppError::internal)?;
    if body.is_null() {
        return Err(AppError::internal("Cannot read properties of null"));
    }
    Ok(body)
}

fn field<'a>(body: &'a Value, key: &str) -> Option<&'a Value> {
    body.as_object().and_then(|m| m.get(key))
}

fn field_is(body: &Value, key: &str, value: &str) -> bool {
    field(body, key).and_then(Value::as_str) == Some(value)
}

static POOL_STATUS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^/pools/([0-9a-f-]{36})/status$").expect("regex"));
static POOL_INSTANCES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^/pools/([0-9a-f-]{36})/instances$").expect("regex"));
static POOL_INSTANCE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^/pools/([0-9a-f-]{36})/instances/([0-9a-f-]{36})$").expect("regex"));
static INSTANCE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^/instances/([0-9a-f-]{36})$").expect("regex"));
static INSTANCE_ROUTE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^/instances/([0-9a-f-]{36})/(actions|metrics|snapshots|root-password|reinstall|terminal-ticket|subscription|domains|upgrade|storage-addon|ssh-keys|backups|rescue)$").expect("regex")
});
static SNAPSHOT_NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9-]{0,47}$").expect("regex"));

/// Reseller VPS pools (dash Reseller view): POST /pools, GET /pools, POST /pools/:id/instances,
/// DELETE /pools/:id/instances/:instanceId, POST /pools/:id/status. The signed user id is the pool owner.
async fn pool_route(state: &AppState, method: &str, identity: &Identity, raw: &str) -> Result<Option<Response>, AppError> {
    let mut parts = identity.path.split('?');
    let path = parts.next().unwrap_or("");
    let search = parts.next().unwrap_or("");
    if !path.starts_with("/pools") {
        return Ok(None);
    }
    let asked_user = url::form_urlencoded::parse(search.as_bytes()).find(|(k, _)| k == "userId").map(|(_, v)| v.into_owned());
    if let Some(asked) = asked_user.filter(|a| !a.is_empty())
        && asked != identity.user_id
    {
        return Ok(Some(api_error(403, "forbidden", "userId does not match the signed user.")));
    }
    let reply = |(status, body): reseller_pools::PoolResult| Some(respond(status, body));
    let user = identity.user_id.as_str();
    if path == "/pools" && method == "GET" {
        return Ok(reply(reseller_pools::list_pools(state, user).await?));
    }
    let body = if method == "POST" { parse_body(raw) } else { Some(json!({})) };
    let Some(body) = body else { return Ok(Some(invalid_body())) };
    if path == "/pools" && method == "POST" {
        return Ok(reply(reseller_pools::create_pool(state, user, &body).await?));
    }
    if let Some(m) = POOL_STATUS.captures(path)
        && method == "POST"
    {
        return Ok(reply(reseller_pools::set_pool_status(state, user, &m[1], &body).await?));
    }
    if let Some(m) = POOL_INSTANCES.captures(path)
        && method == "POST"
    {
        return Ok(reply(reseller_pools::create_pool_instance(state, user, &m[1], &body).await?));
    }
    if let Some(m) = POOL_INSTANCE.captures(path)
        && method == "DELETE"
    {
        return Ok(reply(reseller_pools::delete_pool_instance(state, user, &m[1], &m[2]).await?));
    }
    Ok(Some(not_found()))
}

/// GET and DELETE /api/internal: pool routes only.
pub async fn pool_only(State(state): State<AppState>, req: Req) -> ApiResult {
    let Some(identity) = verify_gateway(&state, &req, &req.body, crate::util::now_ms()) else { return Ok(auth_invalid()) };
    let raw = req.text();
    Ok(pool_route(&state, req.method.as_str(), &identity, &raw).await?.unwrap_or_else(not_found))
}

/// POST /api/internal.
pub async fn post(State(state): State<AppState>, req: Req) -> ApiResult {
    let Some(identity) = verify_gateway(&state, &req, &req.body, crate::util::now_ms()) else { return Ok(auth_invalid()) };
    let raw = req.text();
    if let Some(response) = pool_route(&state, "POST", &identity, &raw).await? {
        return Ok(response);
    }
    let user_id = identity.user_id.as_str();
    if identity.path == "/instances" {
        let result =
            state.db.query(&format!("select {INSTANCE_COLUMNS} from public.yts_instances where user_id=$1 order by created_at desc"), params![user_id]).await?;
        return Ok(respond(200, Value::Array(result.rows)));
    }
    if let Some(m) = INSTANCE.captures(&identity.path) {
        let result =
            state.db.query(&format!("select {INSTANCE_COLUMNS} from public.yts_instances where id=$1 and user_id=$2 limit 1"), params![&m[1], user_id]).await?;
        return Ok(match result.into_first() {
            Some(row) => respond(200, row),
            None => api_error(404, "instance_not_found", "Instance not found."),
        });
    }
    let Some(m) = INSTANCE_ROUTE.captures(&identity.path) else { return Ok(not_found()) };
    let instance_id = m[1].to_string();
    let route = m[2].to_lowercase();
    let Some(instance) = get_owned_instance(&state.db, user_id, &instance_id).await? else {
        return Ok(api_error(404, "instance_not_found", "Instance not found."));
    };
    // A Free VPS is managed from the Dashboard: the API reads it, and can only move it to a paid plan.
    // API calls are not a use either (crate::free_usage), so a script cannot keep one alive.
    if free_plan_refuses(instance.plan_code(), &route, &raw) {
        return Ok(free_plan_dashboard_only());
    }
    match route.as_str() {
        "actions" => actions(&state, &instance, &raw).await,
        "metrics" => metrics(&state, &instance).await,
        "snapshots" => snapshots(&state, &instance, &raw).await,
        "root-password" => root_password(&state, &instance, &raw).await,
        "reinstall" => reinstall(&state, instance, &raw).await,
        "terminal-ticket" => terminal_ticket(&state, user_id, &instance).await,
        "subscription" => subscription(&state, &instance, &raw).await,
        "backups" => backups(&state, instance, &raw).await,
        "rescue" => rescue(&state, instance, &raw).await,
        feature => feature_route(&state, user_id, &instance, feature, &raw).await,
    }
}

fn free_plan_dashboard_only() -> Response {
    api_error(403, "free_plan_dashboard_only", "Manage a Free VPS from the KmerHosting Dashboard. The API can only read it.")
}

fn free_plan_refuses(plan: &str, route: &str, raw: &str) -> bool {
    plan == "free" && !free_plan_api_allowed(route, raw)
}

/// What the API may do on a Free VPS: reads, and the paid upgrade. Each test reads the action the
/// way its handler does, so a request the handler treats as a write is never let through.
fn free_plan_api_allowed(route: &str, raw: &str) -> bool {
    let body: Value = serde_json::from_str(if raw.is_empty() { "{}" } else { raw }).unwrap_or(Value::Null);
    let action = clean(field(&body, "action"));
    match route {
        "metrics" | "upgrade" => true,
        // snapshots(): a missing or falsy action, or "list", lists.
        "snapshots" => !field(&body, "action").is_some_and(truthy) || field_is(&body, "action", "list"),
        "domains" => matches!(action.as_str(), "" | "list" | "check"),
        "ssh-keys" => matches!(action.as_str(), "" | "list"),
        "storage-addon" => action == "quote",
        "backups" | "rescue" => matches!(action.as_str(), "" | "read"),
        _ => false,
    }
}

fn billing_blocked(instance: &Owned) -> bool {
    matches!(instance.billing_status(), "suspended" | "cancelled")
}

fn busy(state: &AppState, instance: &Owned) -> Response {
    if state.rescue.known(instance.id()) {
        return api_error(409, "rescue_mode", customer_text::RESCUE_ACTIVE);
    }
    api_error(409, "operation_in_progress", "Another action is already in progress.")
}

async fn actions(state: &AppState, instance: &Owned, raw: &str) -> ApiResult {
    let host = instance.host(&state.db).await?;
    let body = parse_loose(raw)?;
    let action = field(&body, "action").and_then(Value::as_str).filter(|a| ["start", "restart", "freeze", "stop"].contains(a));
    let Some(action) = action else { return Ok(api_error(400, "invalid_action", "Unsupported instance action.")) };
    if billing_blocked(instance) {
        return Ok(api_error(409, "billing_blocked", "Renew or reactivate billing before controlling this instance."));
    }
    let Some(_guard) = state.instance_operation(instance.id()) else { return Ok(busy(state, instance)) };
    let Some(runtime) = lxd::reachable_instance(&host, instance.lxd_name()).await else {
        return Ok(api_error(503, "runtime_unavailable", customer_text::NOT_RESPONDING));
    };
    lxd::perform_instance_action(&host, instance.lxd_name(), action).await?;
    // The action is done: a slow answer here is not a failure.
    let next = lxd::reachable_instance(&host, instance.lxd_name()).await;
    let status = lxd::map_lxd_status(next.as_ref().unwrap_or(&runtime).get("status").and_then(Value::as_str));
    state.db.query("update public.yts_instances set status=$1, updated_at=now() where id=$2", params![status, instance.id()]).await?;
    record_instance_event(&state.db, instance, "info", &format!("Instance {action} completed"), json!({ "action": action, "status": status })).await?;
    Ok(respond(200, json!({ "ok": true, "status": status })))
}

async fn metrics(state: &AppState, instance: &Owned) -> ApiResult {
    let result = state
        .db
        .query(
            r#"select sampled_at as "sampledAt", status, cpu_percent as "cpuPercent", memory_used_bytes as "memoryUsedBytes", memory_total_bytes as "memoryTotalBytes", disk_used_bytes as "diskUsedBytes", disk_total_bytes as "diskTotalBytes", network_rx_bytes as "networkRxBytes", network_tx_bytes as "networkTxBytes", network_rx_bps as "networkRxBps", network_tx_bps as "networkTxBps", processes, uptime_seconds as "uptimeSeconds" from public.yts_instance_metrics where instance_id=$1 and sampled_at >= now() - interval '24 hours' order by sampled_at asc"#,
            params![instance.id()],
        )
        .await?;
    Ok(respond(200, json!({ "metrics": result.rows })))
}

async fn snapshots(state: &AppState, instance: &Owned, raw: &str) -> ApiResult {
    let host = instance.host(&state.db).await?;
    let body = parse_loose(raw)?;
    let snapshots = lxd::list_instance_snapshots(&host, instance.lxd_name()).await?;
    let action = field(&body, "action");
    if !action.is_some_and(truthy) || field_is(&body, "action", "list") {
        return Ok(respond(200, json!({ "snapshots": snapshots, "limit": instance.v("snapshots") })));
    }
    if billing_blocked(instance) {
        return Ok(api_error(409, "billing_blocked", "Renew or reactivate billing before changing snapshots."));
    }
    let name = clean(field(&body, "name"));
    if name.is_empty() || !SNAPSHOT_NAME.is_match(&name) {
        return Ok(api_error(400, "invalid_snapshot", "Use 1-48 lowercase letters, numbers or hyphens."));
    }
    let Some(_guard) = state.instance_operation(instance.id()) else { return Ok(busy(state, instance)) };
    let exists = snapshots.iter().any(|s| s.get("name").and_then(Value::as_str) == Some(name.as_str()));
    if field_is(&body, "action", "create") {
        if exists {
            return Ok(api_error(409, "snapshot_exists", "A snapshot with this name already exists."));
        }
        // `snapshots.length >= instance.snapshots` (null reads as 0).
        if snapshots.len() as f64 >= instance.n("snapshots") {
            return Ok(api_error(409, "snapshot_limit", "Snapshot limit reached."));
        }
        if !crate::snapshot_space::has_room(&state.db, &host, instance).await? {
            return Ok(api_error(409, "snapshot_no_space", crate::snapshot_space::NO_ROOM));
        }
        lxd::create_instance_snapshot(&host, instance.lxd_name(), &name).await?;
        record_instance_event(&state.db, instance, "info", "Snapshot created", json!({ "snapshot": name })).await?;
        return Ok(respond(201, json!({ "ok": true, "name": name })));
    }
    if !exists {
        return Ok(api_error(404, "snapshot_not_found", "Snapshot not found."));
    }
    if field_is(&body, "action", "delete") {
        lxd::delete_instance_snapshot(&host, instance.lxd_name(), &name).await?;
        record_instance_event(&state.db, instance, "warning", "Snapshot deleted", json!({ "snapshot": name })).await?;
        return Ok(respond(200, json!({ "ok": true, "name": name })));
    }
    if field_is(&body, "action", "restore") {
        state.db.query("update public.yts_instances set status='deploying', updated_at=now() where id=$1", params![instance.id()]).await?;
        let status = lxd::restore_instance_snapshot(state, &host, instance.lxd_name(), &name).await?;
        state.db.query("update public.yts_instances set status=$1, updated_at=now() where id=$2", params![status, instance.id()]).await?;
        record_instance_event(&state.db, instance, "warning", "Snapshot restored", json!({ "snapshot": name, "status": status })).await?;
        return Ok(respond(202, json!({ "ok": true, "name": name, "status": status })));
    }
    Ok(api_error(400, "invalid_snapshot_action", "Use list, create, delete or restore."))
}

async fn root_password(state: &AppState, instance: &Owned, raw: &str) -> ApiResult {
    let host = instance.host(&state.db).await?;
    let body = parse_loose(raw)?;
    let password = clean(field(&body, "password"));
    let length = crate::zod::len16(&password);
    if !(10..=128).contains(&length) || password.contains(['\r', '\n']) {
        return Ok(api_error(400, "invalid_password", "Use a password containing 10 to 128 characters without line breaks."));
    }
    if billing_blocked(instance) {
        return Ok(api_error(409, "billing_blocked", "Renew the instance before changing its root password."));
    }
    let Some(_guard) = state.instance_operation(instance.id()) else { return Ok(busy(state, instance)) };
    let changed: Result<Option<Response>, Error> = async {
        let runtime = lxd::get_lxd_instance(&host, instance.lxd_name()).await?;
        let running = runtime.as_ref().is_some_and(|r| lxd::map_lxd_status(r.get("status").and_then(Value::as_str)) == "running");
        if !running {
            return Ok(Some(api_error(409, "instance_not_running", "Start the instance before changing its root password.")));
        }
        lxd::change_instance_root_password(&host, instance.lxd_name(), &password).await?;
        record_instance_event(&state.db, instance, "warning", "Root password changed through the public API", json!({})).await?;
        Ok(None)
    }
    .await;
    match changed {
        Ok(Some(refused)) => Ok(refused),
        Ok(None) => Ok(respond(200, json!({ "ok": true }))),
        Err(e) => {
            tracing::error!("Gateway root password rotation failed: {e}");
            Ok(api_error(502, "password_change_failed", "Unable to change the root password."))
        }
    }
}

async fn reinstall(state: &AppState, instance: Owned, raw: &str) -> ApiResult {
    let host = instance.host(&state.db).await?;
    let body = parse_loose(raw)?;
    let distribution = clean(field(&body, "distribution"));
    if !crate::catalog::is_supported_distribution(&distribution) {
        return Ok(api_error(400, "unsupported_distribution", "Unsupported Linux distribution."));
    }
    if !matches!(instance.billing_status(), "active" | "cancellation_scheduled") {
        return Ok(api_error(409, "billing_blocked", "Renew the instance before reinstalling its operating system."));
    }
    let Some(guard) = state.instance_operation(instance.id()) else { return Ok(busy(state, &instance)) };
    if system_images::is_unavailable(&distribution) {
        return Ok(api_error(409, "distribution_unavailable", customer_text::SYSTEM_UNAVAILABLE));
    }
    if lxd::reachable_instance(&host, instance.lxd_name()).await.is_none() {
        return Ok(api_error(503, "runtime_unavailable", customer_text::NOT_RESPONDING));
    }
    let ssh_key = match instance.order_id() {
        Some(order_id) => state
            .db
            .query(
                r#"select ssh_public_key as "sshPublicKey" from public.yts_orders where id=$1 and user_id=$2 limit 1"#,
                params![order_id, instance.user_id()],
            )
            .await?
            .first()
            .and_then(|r| r.get("sshPublicKey").and_then(Value::as_str).filter(|k| !k.is_empty()).map(str::to_string)),
        None => None,
    };
    state.db.query("update public.yts_instances set status='deploying', updated_at=now() where id=$1", params![instance.id()]).await?;
    record_instance_event(
        &state.db,
        &instance,
        "warning",
        "Operating system reinstall started through the public API",
        json!({ "from": instance.v("distribution"), "to": distribution, "reinstall": "started" }),
    )
    .await?;
    let worker = state.clone();
    let target = distribution.clone();
    tokio::spawn(async move {
        let _guard = guard;
        reinstall_and_wipe_logged(&worker, &instance, &target, ssh_key.as_deref()).await;
    });
    Ok(respond(202, json!({ "ok": true, "status": "deploying", "distribution": distribution })))
}

async fn reinstall_and_wipe_logged(state: &AppState, instance: &Owned, distribution: &str, ssh_key: Option<&str>) {
    crate::instance_reinstall::reinstall_and_wipe(state, instance, distribution, ssh_key, "api").await;
}

async fn terminal_ticket(state: &AppState, user_id: &str, instance: &Owned) -> ApiResult {
    if billing_blocked(instance) {
        return Ok(api_error(409, "billing_blocked", "Renew or reactivate billing before opening the terminal."));
    }
    let container = match crate::rescue::terminal_target(state, instance).await? {
        Ok(name) => name,
        Err(_) => return Ok(api_error(409, "instance_not_running", "The instance must be running to open a terminal.")),
    };
    let issued: Result<String, Error> = async {
        let secret = state.config.terminal_secret.as_deref().filter(|s| !s.is_empty());
        let (token, payload) = crate::terminal_ticket::create_terminal_ticket(secret, user_id, instance.id(), &container, None).map_err(Error::msg)?;
        state
            .db
            .query(
                "insert into public.yts_terminal_tickets (nonce,user_id,instance_id,lxd_name,expires_at) values ($1,$2,$3,$4,to_timestamp($5))",
                params![&payload.nonce, &payload.user_id, &payload.instance_id, &payload.lxd_name, payload.exp],
            )
            .await?;
        record_instance_event(&state.db, instance, "warning", "Web terminal ticket issued through the public API", json!({})).await?;
        Ok(token)
    }
    .await;
    match issued {
        Ok(token) => Ok(respond(200, json!({ "ticket": token, "expiresIn": 60 }))),
        Err(e) => {
            tracing::error!("Gateway terminal ticket creation failed: {e}");
            Ok(api_error(503, "terminal_unavailable", "Terminal service is not configured."))
        }
    }
}

async fn subscription(state: &AppState, instance: &Owned, raw: &str) -> ApiResult {
    if instance.pool_id().is_some() {
        return Ok(api_error(409, "pool_billed", "This VPS is billed through its reseller pool."));
    }
    let body = parse_loose(raw)?;
    let Some(_guard) = state.instance_operation_in_rescue(instance.id()) else { return Ok(busy(state, instance)) };
    if field_is(&body, "action", "set_billing_period") {
        let months = field(&body, "billingMonths").cloned();
        let number = months.as_ref().map(crate::zod::js_number).unwrap_or(f64::NAN);
        if ![1.0, 3.0, 6.0, 12.0].contains(&number) {
            return Ok(api_error(400, "invalid_billing_period", "Choose 1, 3, 6 or 12 months."));
        }
        if instance.billing_status() != "active" || !truthy(&instance.v("autoRenew")) {
            return Ok(api_error(409, "billing_period_locked", "Restore active automatic renewal before changing its period."));
        }
        let months = months.unwrap_or(Value::Null);
        state.db.query("update public.yts_instances set billing_months=$1,updated_at=now() where id=$2", params![&months, instance.id()]).await?;
        record_instance_event(&state.db, instance, "info", "Billing period changed through the public API", json!({ "billingMonths": months })).await?;
        return Ok(respond(200, json!({ "ok": true, "billingMonths": months, "renewsAt": instance.v("renewsAt") })));
    }
    let enabled = field(&body, "enabled").and_then(Value::as_bool);
    let (true, Some(enabled)) = (field_is(&body, "action", "set_auto_renew"), enabled) else {
        return Ok(api_error(400, "invalid_subscription_action", "Unsupported subscription action."));
    };
    if instance.plan_code() == "free" {
        return Ok(api_error(409, "free_vps_no_renewal", "A Free VPS is free indefinitely: it has no renewal to change."));
    }
    if !enabled {
        if billing_blocked(instance) {
            return Ok(api_error(409, "service_inactive", "This instance is already inactive."));
        }
        state
            .db
            .query(
                "update public.yts_instances set auto_renew=false,billing_status='cancellation_scheduled',cancellation_requested_at=now(),cancel_at=renews_at,next_renewal_attempt_at=null,updated_at=now() where id=$1",
                params![instance.id()],
            )
            .await?;
        record_instance_event(
            &state.db,
            instance,
            "warning",
            "Automatic renewal disabled through the public API",
            json!({ "cancelAt": instance.v("renewsAt") }),
        )
        .await?;
        return Ok(respond(200, json!({ "ok": true, "autoRenew": false, "billingStatus": "cancellation_scheduled", "cancelAt": instance.v("renewsAt") })));
    }
    if instance.billing_status() != "cancellation_scheduled" {
        return Ok(api_error(409, "no_scheduled_cancellation", "No scheduled cancellation exists."));
    }
    if let Some(cancel_at) = instance.opt("cancelAt").filter(|c| !c.is_empty())
        && crate::billing_events::ms_of(cancel_at).is_some_and(|ms| ms <= crate::util::now_ms())
    {
        return Ok(api_error(409, "cancellation_already_due", "The cancellation date has already passed."));
    }
    state
        .db
        .query(
            "update public.yts_instances set auto_renew=true,billing_status='active',cancellation_requested_at=null,cancel_at=null,updated_at=now() where id=$1",
            params![instance.id()],
        )
        .await?;
    record_instance_event(&state.db, instance, "info", "Automatic renewal restored through the public API", json!({})).await?;
    Ok(respond(200, json!({ "ok": true, "autoRenew": true, "billingStatus": "active", "cancelAt": null })))
}

/// The paid backups of a server: the same functions as the portal's own page.
async fn backups(state: &AppState, instance: Owned, raw: &str) -> ApiResult {
    use crate::server_backups::{self as paid, HostEngine};
    let Some(mut body) = parse_body(raw) else { return Ok(invalid_body()) };
    let not_available = || Ok(api_error(404, "backups_not_available", "Backups are not available for this server."));
    if !paid::enabled() {
        return not_available();
    }
    let result = match clean(body.get("action")).as_str() {
        "" | "read" => match paid::overview(state, &instance).await? {
            Some(overview) => (200, json!({ "backups": overview })),
            None => return not_available(),
        },
        "quote" => paid::quote_action(state, &HostEngine, &instance).await?,
        "enable" => paid::turn_on_action(state, &HostEngine, &instance, &body).await?,
        "disable" => paid::turn_off_action(state, &instance).await?,
        "run" => paid::request_backup(state, &instance).await?,
        "restore" => {
            let id = body.get("backupId").cloned().unwrap_or(Value::Null);
            body["id"] = id;
            paid::start_restore(state, std::sync::Arc::new(HostEngine), instance, &body).await?
        }
        _ => return Ok(api_error(400, "invalid_action", "Use read, quote, enable, disable, run or restore.")),
    };
    Ok(gateway_result(result))
}

async fn rescue(state: &AppState, instance: Owned, raw: &str) -> ApiResult {
    let Some(body) = parse_body(raw) else { return Ok(invalid_body()) };
    let Some(info) = crate::rescue::page_info(state, &instance).await else {
        return Ok(api_error(404, "rescue_not_available", "Rescue mode is not available for this server."));
    };
    let result = match clean(body.get("action")).as_str() {
        "" | "read" => return Ok(respond(200, json!({ "rescue": info }))),
        "start" => crate::rescue::start(state, instance).await?,
        "leave" => crate::rescue::leave(state, instance).await?,
        _ => return Ok(api_error(400, "invalid_action", "Use read, start or leave.")),
    };
    Ok(gateway_result(match result {
        Ok(rescue) => (202, json!({ "ok": true, "rescue": rescue })),
        Err((status, text)) => (status, json!({ "error": text })),
    }))
}

async fn feature_route(state: &AppState, user_id: &str, instance: &Owned, feature: &str, raw: &str) -> ApiResult {
    let Some(body) = parse_body(raw) else { return Ok(invalid_body()) };
    let action = clean(body.get("action"));
    let invalid_action = |allowed: &str| Ok(api_error(400, "invalid_action", &format!("Use {allowed}.")));
    if feature == "domains" && matches!(action.as_str(), "create" | "update" | "delete") && crate::rescue::refusal(state, instance.id()).is_some() {
        return Ok(busy(state, instance));
    }
    match feature {
        "domains" => match action.as_str() {
            // dnsTarget: the IPv4 an own domain's A record must point to; maxFreeSubdomains: free subdomain limit.
            "" | "list" => {
                let domains = list_domains(state, user_id, instance.id()).await?;
                let dns_target = domain_dns_target(instance.opt("sshHost"), &resolve4()).await;
                Ok(respond(200, json!({ "domains": domains, "maxFreeSubdomains": MAX_FREE_SUBDOMAINS, "dnsTarget": dns_target })))
            }
            "check" => Ok(gateway_result(check_instance_domain(instance, &body).await)),
            "create" => Ok(gateway_result(create_domain(state, user_id, instance, &body).await?)),
            "update" => Ok(gateway_result(update_domain(state, user_id, instance, &body).await?)),
            "delete" => Ok(gateway_result(delete_domain(state, user_id, instance, &body).await?)),
            _ => invalid_action("list, check, create, update or delete"),
        },
        "upgrade" => match action.as_str() {
            "quote" => Ok(gateway_result(upgrade_quote_action(state, user_id, instance.id(), body.get("targetPlan")).await?)),
            "purchase" => Ok(gateway_result(upgrade_purchase_action(state, user_id, instance.id(), &body).await?)),
            _ => invalid_action("quote or purchase"),
        },
        "storage-addon" => match action.as_str() {
            "quote" => {
                // `body.blocks === undefined ? null : String(body.blocks)` (String(null) is "null").
                let blocks = body.get("blocks").map(|b| if b.is_null() { "null".to_string() } else { js_string(Some(b)) });
                Ok(gateway_result(storage_quote_action(state, user_id, instance.id(), blocks.as_deref()).await?))
            }
            "purchase" => Ok(gateway_result(storage_purchase_action(state, user_id, instance.id(), &body).await?)),
            _ => invalid_action("quote or purchase"),
        },
        _ => {
            let managed: Result<Response, Error> = async {
                match action.as_str() {
                    "" | "list" => {
                        Ok(respond(200, json!({ "keys": list_ssh_keys(&*instance.host(&state.db).await?, instance).await?, "limit": MAX_SSH_KEYS })))
                    }
                    "add" => Ok(respond(201, json!({ "key": add_ssh_key(state, instance, body.get("publicKey")).await? }))),
                    "remove" => {
                        remove_ssh_key(state, instance, body.get("fingerprint")).await?;
                        Ok(respond(200, json!({ "ok": true })))
                    }
                    _ => Ok(api_error(400, "invalid_action", "Use list, add or remove.")),
                }
            }
            .await;
            match managed {
                Ok(response) => Ok(response),
                Err(e) if e.is("SshKeyError") => Ok(api_error(e.status.unwrap_or(400), e.code(), &e.message)),
                Err(e) => {
                    tracing::error!("Gateway SSH key management failed: {e}");
                    Ok(api_error(502, "ssh_keys_failed", "Unable to manage SSH keys."))
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gateway_result_maps_portal_errors() {
        let (status, body) = (409, json!({ "error": "Taken", "needsTopup": true }));
        let response = gateway_result((status, body));
        assert_eq!(response.status().as_u16(), 409);
        let response = gateway_result((418, json!({ "error": "x" })));
        assert_eq!(response.status().as_u16(), 418);
    }

    #[test]
    fn body_parsing_follows_json_parse() {
        assert!(parse_body("").is_some());
        assert!(parse_body("[]").is_none());
        assert!(parse_body("null").is_none());
        assert!(parse_body("{").is_none());
        assert!(parse_loose("null").is_err());
        assert!(parse_loose("{").is_err());
        assert_eq!(field(&parse_loose("[1]").unwrap(), "action"), None);
    }

    #[test]
    fn signature_helpers_match_web_crypto() {
        assert_eq!(sha256_hex(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        // RFC 4231 test case 2.
        assert_eq!(hmac_hex("Jefe", "what do ya want for nothing?"), "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843");
        assert!(equal("abc", "abc"));
        assert!(!equal("abc", "abd"));
        assert!(!equal("abc", "ab"));
    }

    fn signed(state: &AppState, body: &str, ts: i64, id: &str, path: &str, tamper: bool) -> Req {
        let hash = sha256_hex(body.as_bytes());
        let secret = state.config.gateway_secret.clone().unwrap();
        let ts = ts.to_string();
        let mut signature = hmac_hex(&secret, &[ts.as_str(), id, "POST", path, &hash, "user-1"].join("."));
        if tamper {
            signature.replace_range(0..1, if signature.starts_with('0') { "1" } else { "0" });
        }
        let request = axum::http::Request::builder()
            .method("POST")
            .uri("/api/internal")
            .header("x-kmerhosting-gateway-timestamp", ts)
            .header("x-kmerhosting-gateway-request-id", id)
            .header("x-kmerhosting-gateway-user-id", "user-1")
            .header("x-kmerhosting-gateway-signature", signature)
            .header("x-kmerhosting-gateway-path", path)
            .header("x-kmerhosting-gateway-body-hash", hash)
            .body(())
            .unwrap();
        let (parts, ()) = request.into_parts();
        Req { method: parts.method, uri: parts.uri, headers: parts.headers, body: bytes::Bytes::from(body.to_string()) }
    }

    #[tokio::test]
    async fn gateway_checks_signature_body_clock_and_replay() {
        let state = AppState::new(crate::config::Config::for_tests());
        let now = 1_800_000_000_000_i64;
        let ts = now / 1000;
        let ok = signed(&state, "{}", ts, "req-1", "/instances", false);
        let identity = verify_gateway(&state, &ok, &ok.body, now).expect("valid request");
        assert_eq!((identity.user_id.as_str(), identity.path.as_str()), ("user-1", "/instances"));
        // The same request id is accepted once.
        assert!(verify_gateway(&state, &ok, &ok.body, now).is_none());
        // Wrong signature, changed body, old timestamp.
        let bad = signed(&state, "{}", ts, "req-2", "/instances", true);
        assert!(verify_gateway(&state, &bad, &bad.body, now).is_none());
        let changed = signed(&state, "{}", ts, "req-3", "/instances", false);
        assert!(verify_gateway(&state, &changed, b"{\"a\":1}", now).is_none());
        let old = signed(&state, "{}", ts - 301, "req-4", "/instances", false);
        assert!(verify_gateway(&state, &old, &old.body, now).is_none());
        let edge = signed(&state, "{}", ts - 300, "req-5", "/instances", false);
        assert!(verify_gateway(&state, &edge, &edge.body, now).is_some());
        // A short secret disables the gateway.
        let mut config = crate::config::Config::for_tests();
        config.gateway_secret = Some("short".into());
        let weak = AppState::new(config);
        let req = signed(&state, "{}", ts, "req-6", "/instances", false);
        assert!(verify_gateway(&weak, &req, &req.body, now).is_none());
    }

    #[test]
    fn scopes_match_the_dash_contract() {
        assert_eq!(internal_scope("/instances/:id/actions"), Some("power:write"));
        assert_eq!(internal_scope("/instances/:id/snapshots"), Some("snapshots:write"));
        assert_eq!(internal_scope("/instances/:id/root-password"), Some("credentials:write"));
        assert_eq!(internal_scope("/instances/:id/reinstall"), Some("reinstall"));
        assert_eq!(internal_scope("/instances/:id/terminal-ticket"), Some("terminal:access"));
        assert_eq!(internal_scope("/instances/:id/subscription"), Some("subscription:write"));
        assert_eq!(internal_scope("/instances/:id/metrics"), Some("lxc:read"));
        assert_eq!(NEW_INTERNAL_SCOPES, ["domains:write", "upgrade:write", "storage:write", "ssh-keys:write"]);
        assert_eq!(internal_scope("/instances/:id/domains"), Some("domains:write"));
        assert_eq!(internal_scope("/instances/:id/ssh-keys"), Some("ssh-keys:write"));
        assert_eq!(internal_scope("/pools"), Some("reseller:pools"));
        assert_eq!(internal_scope("/pools/:id/status"), Some("reseller:pools"));
        // Every routed instance feature has a scope.
        for feature in [
            "actions",
            "metrics",
            "snapshots",
            "root-password",
            "reinstall",
            "terminal-ticket",
            "subscription",
            "domains",
            "upgrade",
            "storage-addon",
            "backups",
            "rescue",
            "ssh-keys",
        ] {
            assert!(internal_scope(&format!("/instances/:id/{feature}")).is_some(), "{feature}");
        }
    }

    #[test]
    fn a_free_vps_is_read_only_through_the_api() {
        for (route, raw) in [
            ("metrics", ""),
            ("snapshots", ""),
            ("snapshots", r#"{"action":"list"}"#),
            ("snapshots", r#"{"action":""}"#),
            ("domains", "{}"),
            ("domains", r#"{"action":" list "}"#),
            ("domains", r#"{"action":"check","domain":"example.com"}"#),
            ("ssh-keys", ""),
            ("ssh-keys", r#"{"action":"list"}"#),
            ("storage-addon", r#"{"action":"quote","blocks":1}"#),
            ("backups", ""),
            ("backups", r#"{"action":"read"}"#),
            ("rescue", r#"{"action":"read"}"#),
            ("upgrade", r#"{"action":"quote","targetPlan":"t512"}"#),
            ("upgrade", r#"{"action":"purchase","targetPlan":"t512"}"#),
        ] {
            assert!(free_plan_api_allowed(route, raw), "{route} {raw}");
        }
        for (route, raw) in [
            ("actions", r#"{"action":"start"}"#),
            ("actions", ""),
            ("snapshots", r#"{"action":"create","name":"a"}"#),
            ("snapshots", r#"{"action":"restore","name":"a"}"#),
            ("snapshots", r#"{"action":"delete","name":"a"}"#),
            ("snapshots", r#"{"action":"other"}"#),
            ("root-password", ""),
            ("reinstall", r#"{"distribution":"debian-12"}"#),
            ("terminal-ticket", ""),
            ("subscription", r#"{"action":"set_auto_renew","enabled":true}"#),
            ("domains", r#"{"action":"create","domain":"example.com"}"#),
            ("domains", r#"{"action":"update"}"#),
            ("domains", r#"{"action":"delete"}"#),
            ("ssh-keys", r#"{"action":"add","publicKey":"ssh-ed25519 AAAA"}"#),
            ("ssh-keys", r#"{"action":"remove","fingerprint":"x"}"#),
            ("storage-addon", r#"{"action":"purchase","blocks":1}"#),
            ("storage-addon", ""),
            ("backups", r#"{"action":"enable"}"#),
            ("backups", r#"{"action":"quote"}"#),
            ("backups", r#"{"action":"restore"}"#),
            ("rescue", r#"{"action":"start"}"#),
            ("rescue", r#"{"action":"leave"}"#),
        ] {
            assert!(!free_plan_api_allowed(route, raw), "{route} {raw}");
        }
        // Paid servers keep every route.
        for route in ["actions", "root-password", "reinstall", "terminal-ticket", "subscription", "snapshots", "domains", "ssh-keys"] {
            assert!(!free_plan_refuses("t512", route, r#"{"action":"create","name":"a"}"#), "{route}");
            assert!(free_plan_refuses("free", route, r#"{"action":"create","name":"a"}"#), "{route}");
        }
        let response = free_plan_dashboard_only();
        assert_eq!(response.status().as_u16(), 403);
    }

    #[test]
    fn route_patterns() {
        assert!(INSTANCE_ROUTE.is_match("/instances/6F1C2B9A-8E4D-1F30-02AB-45CD00000000/SSH-KEYS"));
        assert!(!INSTANCE_ROUTE.is_match("/instances/6f1c2b9a-8e4d-1f30-02ab-45cd00000000/ssh-keys?x=1"));
        assert!(POOL_INSTANCE.is_match("/pools/6f1c2b9a-8e4d-1f30-02ab-45cd00000000/instances/6f1c2b9a-8e4d-1f30-02ab-45cd00000001"));
    }
}
