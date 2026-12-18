//! Server management routes: subscription, upgrade, storage add-on, apps and domains
//! (src/routes/api.instances.$id.{subscription,upgrade,storage-addon,apps,domains,domains.check}.ts
//! and api.domains.check.ts).

use std::sync::LazyLock;

use axum::extract::{Path, State};
use axum::response::Response;
use serde_json::{Value, json};

use crate::billing_actions::{storage_purchase_action, storage_quote_action, upgrade_purchase_action, upgrade_quote_action};
use crate::billing_events::{js_date_string, ms_of};
use crate::capacity::{default_host_public_ipv4, host_public_ipv4};
use crate::domain_proxy::{RateLimiter, check_domain_dns_live};
use crate::email_outbox::{LifecycleEmail, queue_lifecycle_email_now};
use crate::http::{ApiResult, Req, error, json as respond, ok, with_header};
use crate::instance_access::{Owned, get_owned_instance, record_instance_event};
use crate::instance_apps::{
    list_instance_apps, read_app_credentials, request_app_domain_change, request_app_install, request_app_uninstall, retry_app_install,
};
use crate::instance_domains::{check_instance_domain, create_domain, delete_domain, list_domains, update_domain};
use crate::lxd::perform_instance_action;
use crate::session::record_impersonation_action;
use crate::state::AppState;
use crate::util::{now_ms, str_of};
use crate::{auth, params, same_origin};

fn result_response((status, body): (u16, Value)) -> Response {
    respond(status, body)
}

// ---------------------------------------------------------------------------------------------
// Subscription

enum SubscriptionAction {
    ScheduleCancel,
    Resume,
    SetBillingPeriod,
    RenewFree,
}

/// `inputSchema`: action enum and an optional billingMonths of 1, 3, 6 or 12.
fn parse_subscription(raw: &Value) -> Option<(SubscriptionAction, Option<i64>)> {
    let obj = raw.as_object()?;
    let action = match obj.get("action")?.as_str()? {
        "schedule_cancel" => SubscriptionAction::ScheduleCancel,
        "resume" => SubscriptionAction::Resume,
        "set_billing_period" => SubscriptionAction::SetBillingPeriod,
        "renew_free" => SubscriptionAction::RenewFree,
        _ => return None,
    };
    let months = match obj.get("billingMonths") {
        None => None,
        Some(v) => {
            let n = v.as_f64()?;
            if ![1.0, 3.0, 6.0, 12.0].contains(&n) {
                return None;
            }
            Some(n as i64)
        }
    };
    Some((action, months))
}

pub async fn subscription(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    same_origin!(state, req);
    let Some((action, months)) = parse_subscription(&req.json_or_empty()) else {
        return Ok(error(400, "Unsupported subscription action"));
    };
    let Some(instance) = get_owned_instance(&state.db, &user.id, &id).await? else {
        return Ok(error(404, "Instance not found"));
    };
    if instance.pool_id().is_some() {
        return Ok(error(409, "This VPS is billed through its reseller pool"));
    }
    let Some(_guard) = state.instance_operation(instance.id()) else {
        return Ok(error(409, "Another action is already in progress"));
    };
    subscription_locked(&state, &instance, action, months).await
}

async fn subscription_locked(state: &AppState, instance: &Owned, action: SubscriptionAction, months: Option<i64>) -> ApiResult {
    let id = instance.id();
    // Free VPS: renewed for free by the customer, at most 7 days before the end of the month,
    // or while it is stopped for not being renewed (before its deletion date).
    if instance.plan_code() == "free" {
        match action {
            SubscriptionAction::ScheduleCancel => return Ok(error(409, "A Free VPS has no renewal to cancel: delete it from the server page.")),
            SubscriptionAction::RenewFree => {}
            _ => return Ok(error(409, "Billing periods do not apply to a Free VPS.")),
        }
        let now = now_ms();
        let renews_at = instance.opt("renewsAt").and_then(ms_of);
        let stopped = instance.billing_status() == "suspended" && instance.opt("deleteAt").and_then(ms_of).is_none_or(|d| d > now);
        if !stopped && instance.billing_status() != "active" {
            return Ok(error(409, "This Free VPS can no longer be renewed."));
        }
        let window = crate::catalog::catalog().free_vps.renew_window_days as i64;
        // `renewsAt - now > window` is false for an invalid date (NaN).
        if !stopped && renews_at.is_some_and(|r| r - now > window * 86_400_000) {
            return Ok(respond(
                409,
                json!({ "error": format!("You can renew your Free VPS in the last {window} days of the month."), "renewsAt": instance.v("renewsAt") }),
            ));
        }
        let renewed = state
            .db
            .query(
                r#"update public.yts_instances
               set billing_status='active', suspended_at=null, delete_at=null, grace_ends_at=null,
                   billing_cycle_started_at=case when renews_at <= now() then now() else renews_at end,
                   renews_at=greatest(renews_at, now()) + interval '1 month', updated_at=now()
               where id=$1 returning renews_at as "renewsAt""#,
                params![id],
            )
            .await?;
        let renewed_at = renewed.first().and_then(|r| r.get("renewsAt")).cloned().unwrap_or(Value::Null);
        if stopped {
            if let Ok(host) = instance.host(&state.db).await {
                let _ = perform_instance_action(&host, instance.lxd_name(), "start").await;
            }
            state.db.query("update public.yts_instances set status='running', updated_at=now() where id=$1 and status='stopped'", params![id]).await?;
        }
        record_instance_event(&state.db, instance, "info", "Free VPS renewed for one month", json!({ "renewsAt": renewed_at })).await?;
        return Ok(ok(json!({ "ok": true, "billingStatus": "active", "renewsAt": renewed_at })));
    }
    match action {
        SubscriptionAction::RenewFree => Ok(error(409, "Only a Free VPS can be renewed for free.")),
        SubscriptionAction::SetBillingPeriod => {
            let Some(months) = months else { return Ok(error(400, "Choose a valid billing period")) };
            if instance.billing_status() != "active" || !instance.b("autoRenew") {
                return Ok(error(409, "Restore active automatic renewal before changing its period"));
            }
            state.db.query("update public.yts_instances set billing_months=$1, updated_at=now() where id=$2", params![months, id]).await?;
            record_instance_event(
                &state.db,
                instance,
                "info",
                &format!("Next renewals changed to {months} month{}", if months > 1 { "s" } else { "" }),
                json!({ "billingMonths": months, "renewsAt": instance.v("renewsAt") }),
            )
            .await?;
            Ok(ok(json!({ "ok": true, "billingMonths": months, "renewsAt": instance.v("renewsAt") })))
        }
        SubscriptionAction::ScheduleCancel => {
            if matches!(instance.billing_status(), "suspended" | "cancelled") {
                return Ok(error(409, "This server is already inactive"));
            }
            let scheduled = state
                .db
                .query(
                    r#"update public.yts_instances
               set auto_renew=false, billing_status='cancellation_scheduled',
                   cancellation_requested_at=now(), cancel_at=renews_at,
                   next_renewal_attempt_at=null, updated_at=now()
               where id=$1 returning cancellation_requested_at as "requestedAt""#,
                    params![id],
                )
                .await?;
            record_instance_event(
                &state.db,
                instance,
                "warning",
                "Cancellation scheduled for the end of the paid period",
                json!({ "cancelAt": instance.v("renewsAt") }),
            )
            .await?;
            let requested = scheduled.first().map(|r| js_date_string(str_of(r, "requestedAt"))).unwrap_or_default();
            queue_lifecycle_email_now(
                state,
                &LifecycleEmail {
                    user_id: instance.user_id(),
                    instance_id: Some(id),
                    event_key: &format!("cancellation-scheduled:{id}:{requested}"),
                    template: "cancellation-scheduled",
                    subject: &format!("Cancellation scheduled - {}", instance.s("hostname")),
                    payload: json!({ "hostname": instance.v("hostname"), "planName": instance.v("planName"), "cancelAt": instance.v("renewsAt") }),
                },
            )
            .await?;
            Ok(ok(json!({ "ok": true, "billingStatus": "cancellation_scheduled", "cancelAt": instance.v("renewsAt") })))
        }
        SubscriptionAction::Resume => {
            if instance.billing_status() != "cancellation_scheduled" {
                return Ok(error(409, "No scheduled cancellation exists"));
            }
            if instance.opt("cancelAt").and_then(ms_of).is_some_and(|c| c <= now_ms()) {
                return Ok(error(409, "The cancellation date has already passed"));
            }
            state
                .db
                .query(
                    "update public.yts_instances
             set auto_renew=true, billing_status='active', cancellation_requested_at=null,
                 cancel_at=null, updated_at=now() where id=$1",
                    params![id],
                )
                .await?;
            record_instance_event(&state.db, instance, "info", "Scheduled cancellation removed", json!({})).await?;
            // `${instance.cancellationRequestedAt || instance.cancelAt}` (Date objects, or null).
            let marker = instance.opt("cancellationRequestedAt").or(instance.opt("cancelAt")).map(js_date_string).unwrap_or_else(|| "null".into());
            queue_lifecycle_email_now(
                state,
                &LifecycleEmail {
                    user_id: instance.user_id(),
                    instance_id: Some(id),
                    event_key: &format!("cancellation-removed:{id}:{marker}"),
                    template: "cancellation-removed",
                    subject: &format!("Automatic renewal restored - {}", instance.s("hostname")),
                    payload: json!({ "hostname": instance.v("hostname"), "planName": instance.v("planName"), "renewsAt": instance.v("renewsAt") }),
                },
            )
            .await?;
            Ok(ok(json!({ "ok": true, "billingStatus": "active", "cancelAt": null })))
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Upgrade and storage add-on

pub async fn upgrade_quote(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    let plan = req.param("plan").map(Value::String);
    Ok(result_response(upgrade_quote_action(&state, &user.id, &id, plan.as_ref()).await?))
}

pub async fn upgrade_purchase(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    same_origin!(state, req);
    Ok(result_response(upgrade_purchase_action(&state, &user.id, &id, &req.json_or_empty()).await?))
}

pub async fn storage_quote(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    let blocks = req.param("blocks");
    Ok(result_response(storage_quote_action(&state, &user.id, &id, blocks.as_deref()).await?))
}

pub async fn storage_purchase(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    same_origin!(state, req);
    Ok(result_response(storage_purchase_action(&state, &user.id, &id, &req.json_or_empty()).await?))
}

// ---------------------------------------------------------------------------------------------
// Apps

pub async fn apps_list(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    let Some(instance) = get_owned_instance(&state.db, &user.id, &id).await? else {
        return Ok(error(404, "Instance not found"));
    };
    // GET lists the apps; ?credentials=<app id> reads that app's sign-in details from the server.
    if let Some(app_id) = req.param("credentials").filter(|c| !c.is_empty()) {
        // An administrator customer view may read the app passwords; the read is recorded.
        if user.impersonation.is_some()
            && let Err(e) = record_impersonation_action(&state.db, &req, &user, json!({ "appCredentials": app_id })).await
        {
            tracing::error!("Impersonation audit failed: {e}");
            return Ok(error(503, "Unable to record this request"));
        }
        let result = read_app_credentials(&state, &instance, &app_id)
            .await
            .unwrap_or_else(|_| (502, json!({ "error": "Unable to read the sign-in details from the server" })));
        return Ok(with_header(result_response(result), "cache-control", "no-store"));
    }
    Ok(ok(json!({ "apps": list_instance_apps(&state, instance.id()).await? })))
}

enum AppMutation {
    Install,
    Patch,
    Uninstall,
}

async fn apps_mutate(state: AppState, id: String, req: Req, kind: AppMutation) -> ApiResult {
    same_origin!(state, req);
    let user = auth!(state, req);
    let body = req.json_or_null();
    let Some(instance) = get_owned_instance(&state.db, &user.id, &id).await? else {
        return Ok(error(404, "Instance not found"));
    };
    let result = match kind {
        AppMutation::Install => request_app_install(&state, &instance, &body).await,
        // PATCH { id } retries a failed install; { id, action: "domain", free | domain } changes the address.
        AppMutation::Patch if body.get("action").and_then(Value::as_str) == Some("domain") => request_app_domain_change(&state, &instance, &body).await,
        AppMutation::Patch => retry_app_install(&state, &instance, &body).await,
        AppMutation::Uninstall => request_app_uninstall(&state, &instance, &body).await,
    };
    Ok(match result {
        Ok(r) => result_response(r),
        Err(e) => {
            tracing::error!("App request failed: {}", e.message);
            error(500, "Unable to update the app")
        }
    })
}

pub async fn apps_install(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    apps_mutate(state, id, req, AppMutation::Install).await
}
pub async fn apps_patch(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    apps_mutate(state, id, req, AppMutation::Patch).await
}
pub async fn apps_uninstall(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    apps_mutate(state, id, req, AppMutation::Uninstall).await
}

// ---------------------------------------------------------------------------------------------
// Domains

pub async fn domains_list(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    let Some(instance) = get_owned_instance(&state.db, &user.id, &id).await? else {
        return Ok(error(404, "Instance not found"));
    };
    Ok(ok(json!({ "domains": list_domains(&state, &user.id, instance.id()).await? })))
}

enum DomainMutation {
    Create,
    Update,
    Delete,
}

async fn domains_mutate(state: AppState, id: String, req: Req, kind: DomainMutation) -> ApiResult {
    same_origin!(state, req);
    let user = auth!(state, req);
    let body = req.json_or_null();
    let Some(instance) = get_owned_instance(&state.db, &user.id, &id).await? else {
        return Ok(error(404, "Instance not found"));
    };
    let result = match kind {
        DomainMutation::Create => create_domain(&state, &user.id, &instance, &body).await?,
        DomainMutation::Update => update_domain(&state, &user.id, &instance, &body).await?,
        DomainMutation::Delete => delete_domain(&state, &user.id, &instance, &body).await?,
    };
    Ok(result_response(result))
}

pub async fn domains_create(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    domains_mutate(state, id, req, DomainMutation::Create).await
}
pub async fn domains_update(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    domains_mutate(state, id, req, DomainMutation::Update).await
}
pub async fn domains_delete(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    domains_mutate(state, id, req, DomainMutation::Delete).await
}

/// "Check DNS" for an own domain on an existing server. Read-only.
pub async fn instance_domain_check(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    same_origin!(state, req);
    let user = auth!(state, req);
    let Some(instance) = get_owned_instance(&state.db, &user.id, &id).await? else {
        return Ok(error(404, "Instance not found"));
    };
    let result = check_instance_domain(&instance, &req.json_or_null()).await;
    Ok(with_header(result_response(result), "cache-control", "no-store"))
}

// Deploy page: the server does not exist yet, but it will use the shared public IPv4 of the host.
// Open to visitors, so lookups are rate limited per client: 20 checks a minute per client, 600 a
// minute for everyone together, at most 5,000 clients tracked.
static DOMAIN_CHECK_LIMITER: LazyLock<RateLimiter> = LazyLock::new(|| RateLimiter::new(60_000, 20, 600, 5_000));
const MAX_BODY_BYTES: usize = 1_024;

// nginx in front of the app sets X-Real-IP to the peer address (install.sh), so that header is the
// only one a client cannot choose. CF-Connecting-IP and X-Forwarded-For are not used.
fn client_key(req: &Req) -> String {
    req.header("x-real-ip").map(str::trim).filter(|v| !v.is_empty()).unwrap_or("unknown").to_string()
}

fn read_small_body(req: &Req) -> Value {
    let declared = req.header("content-length").map(|v| crate::zod::js_number(&Value::String(v.into()))).unwrap_or(0.0);
    if declared > MAX_BODY_BYTES as f64 {
        return Value::Null;
    }
    let text = req.text();
    if crate::zod::len16(&text) > MAX_BODY_BYTES {
        return Value::Null;
    }
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

/// `z.object({ domain: z.string().trim().min(1).max(253) })`
fn parse_check_domain(body: &Value) -> Option<String> {
    let domain = body.as_object()?.get("domain")?.as_str()?.trim();
    let len = crate::zod::len16(domain);
    (1..=253).contains(&len).then(|| domain.to_string())
}

/// The IPv4 an app domain must point to: the chosen host's (`?hostId=`, an enabled host), else
/// the default host's.
async fn expected_ipv4(state: &AppState, host_id: Option<&str>) -> Option<String> {
    let chosen = match host_id.filter(|h| !h.is_empty() && h.len() <= 64) {
        Some(id) => crate::hosts::orderable(&state.db, id).await.ok().flatten(),
        None => None,
    };
    match chosen {
        Some(host) => host_public_ipv4(state, &host.id).await.ok().flatten(),
        None => default_host_public_ipv4(state).await.ok().flatten(),
    }
}

pub async fn public_domain_ipv4(State(state): State<AppState>, req: Req) -> ApiResult {
    let Some(expected) = expected_ipv4(&state, req.param("hostId").as_deref()).await else {
        return Ok(error(503, "The platform public IPv4 is unavailable"));
    };
    Ok(with_header(ok(json!({ "expected": expected })), "cache-control", "public, max-age=300"))
}

pub async fn public_domain_check(State(state): State<AppState>, req: Req) -> ApiResult {
    // Open endpoint: only the deploy page of this site may call it (browsers always send Origin on POST).
    if req.header("origin").is_none_or(str::is_empty) {
        return Ok(error(403, "Invalid request origin"));
    }
    same_origin!(state, req);
    if DOMAIN_CHECK_LIMITER.limited(&client_key(&req)) {
        return Ok(error(429, "Too many checks. Wait a minute and try again."));
    }
    let Some(domain) = parse_check_domain(&read_small_body(&req)) else {
        return Ok(error(400, "Enter a domain"));
    };
    let Some(expected) = expected_ipv4(&state, req.param("hostId").as_deref()).await else {
        return Ok(error(503, "The platform public IPv4 is unavailable"));
    };
    Ok(match check_domain_dns_live(&domain, &expected).await {
        Ok(check) => with_header(ok(json!({ "check": check.to_json() })), "cache-control", "no-store"),
        Err(e) => error(400, &e.message),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subscription_schema() {
        assert!(parse_subscription(&json!({ "action": "resume" })).is_some());
        assert!(matches!(parse_subscription(&json!({ "action": "set_billing_period", "billingMonths": 6 })), Some((_, Some(6)))));
        assert!(parse_subscription(&json!({ "action": "set_billing_period", "billingMonths": 2 })).is_none());
        assert!(parse_subscription(&json!({ "action": "set_billing_period", "billingMonths": null })).is_none());
        assert!(parse_subscription(&json!({ "action": "delete" })).is_none());
        assert!(parse_subscription(&json!([])).is_none());
    }

    #[test]
    fn domain_check_schema() {
        assert_eq!(parse_check_domain(&json!({ "domain": "  example.org " })), Some("example.org".into()));
        assert_eq!(parse_check_domain(&json!({ "domain": "   " })), None);
        assert_eq!(parse_check_domain(&json!({ "domain": "a".repeat(254) })), None);
        assert_eq!(parse_check_domain(&Value::Null), None);
    }
}
