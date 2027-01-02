//! `GET /api/hosts`: the server locations a customer can choose when ordering.

use std::time::{Duration, Instant};

use axum::extract::State;
use serde_json::{Value, json};

use crate::http::{ApiResult, json as respond, with_header};
use crate::params;
use crate::state::AppState;

const CACHE_KEY: &str = "api-hosts";
const CACHE_TTL: Duration = Duration::from_secs(30);

/// Enabled hosts sorted by sortOrder, each with the active plans that still fit on it.
pub async fn hosts_payload(state: &AppState) -> crate::error::Result<Value> {
    if let Some((value, until)) = state.caches.lock().unwrap_or_else(|p| p.into_inner()).get(CACHE_KEY).cloned()
        && until > Instant::now()
    {
        return Ok(value);
    }
    let hosts = crate::hosts::enabled(&state.db).await?;
    let plans = state.db.query("select code from public.yts_plans where active=true order by code", params![]).await?;
    let codes: Vec<String> = plans.rows.iter().filter_map(|r| r.get("code").and_then(Value::as_str).map(str::to_string)).collect();
    let fits = crate::capacity::plans_fit_per_host(state, &codes).await?;
    let default_id = crate::hosts::pick_default(&hosts).map(|h| h.id.clone());
    let list: Vec<Value> = hosts
        .iter()
        .map(|host| {
            let mut entry = host.to_public_json();
            entry["isDefault"] = Value::Bool(default_id.as_deref() == Some(host.id.as_str()));
            entry["plans"] = Value::Object(fits.get(&host.id).cloned().unwrap_or_default());
            entry
        })
        .collect();
    let mut value = json!({ "hosts": list, "unavailableSystems": crate::system_images::unavailable() });
    if crate::storage_addons::checkout_storage_enabled() {
        value["storageAtCheckout"] = Value::Bool(true);
    }
    if crate::server_backups::enabled() {
        value["backupsAtCheckout"] = Value::Bool(true);
    }
    state.caches.lock().unwrap_or_else(|p| p.into_inner()).insert(CACHE_KEY.into(), (value.clone(), Instant::now() + CACHE_TTL));
    Ok(value)
}

pub async fn list(State(state): State<AppState>) -> ApiResult {
    let payload = hosts_payload(&state).await?;
    Ok(with_header(respond(200, payload), "cache-control", "public, max-age=30"))
}
