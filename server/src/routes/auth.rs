//! /api/auth/* and the retired account endpoints (src/routes/api.auth.*.ts, api.profile.{password,
//! 2fa,delete-account}.ts). Sign-in is the KmerHosting central account's one-time ticket exchange.

use std::time::Duration;

use axum::extract::State;
use axum::response::Response;
use serde_json::{Value, json};

use crate::central_credit::get_central_credit_balance;
use crate::config::env;
use crate::http::{ApiResult, AppError, Req, json as respond, ok, with_cookie};
use crate::member_rules::BILLING;
use crate::params;
use crate::session::{
    ACTIVE_ACCOUNT_CONDITION, Member, clear_session_cookie, create_member_cookie, create_session_cookie, read_session, session_needs_renewal,
};
use crate::state::AppState;
use crate::util::{js_string, number_or_zero, truthy};

const DEFAULT_EXCHANGE_URL: &str = "https://igihzeyfgwhnuiflamvn.supabase.co/functions/v1/dashboard-sso-exchange";
const USER_SELECT: &str = r#"id,email,role,full_name as "fullName",country,session_version as "sessionVersion",two_factor_enabled as "twoFactorEnabled""#;

fn exchange_url() -> String {
    let url = env("DASHBOARD_SSO_EXCHANGE_URL").unwrap_or_else(|| DEFAULT_EXCHANGE_URL.to_string());
    let trimmed = url.strip_suffix('/').unwrap_or(&url);
    match trimmed.strip_suffix("/dash-sso-exchange") {
        Some(base) => format!("{base}/dashboard-sso-exchange"),
        None => url,
    }
}

/// `/^[0-9a-f]{8}-[0-9a-f]{4}-[1-5][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i`
pub fn is_central_uuid(value: &str) -> bool {
    let b = value.as_bytes();
    if b.len() != 36 {
        return false;
    }
    for (i, c) in b.iter().enumerate() {
        let ok = match i {
            8 | 13 | 18 | 23 => *c == b'-',
            14 => (b'1'..=b'5').contains(c),
            19 => matches!(c.to_ascii_lowercase(), b'8' | b'9' | b'a' | b'b'),
            _ => c.is_ascii_hexdigit(),
        };
        if !ok {
            return false;
        }
    }
    true
}

fn exchange_error(payload: Option<&Value>) -> String {
    let error = payload.and_then(|p| p.get("error"));
    if let Some(Value::String(s)) = error {
        return s.clone();
    }
    if let Some(Value::String(s)) = error.and_then(|e| e.get("message")) {
        return s.clone();
    }
    match payload.and_then(|p| p.get("message")) {
        Some(m) if truthy(m) => js_string(Some(m)),
        _ => "The sign-in ticket is invalid or expired".into(),
    }
}

/// `a || b || c`: the first truthy value.
fn first_truthy<'a>(values: &[Option<&'a Value>]) -> Option<&'a Value> {
    values.iter().flatten().copied().find(|v| truthy(v))
}

/// `String(value || "").trim()`
fn string_or_empty(value: Option<&Value>) -> String {
    match value {
        Some(v) if truthy(v) => js_string(Some(v)).trim().to_string(),
        _ => String::new(),
    }
}

fn secret(state: &AppState) -> Result<&str, AppError> {
    state.config.session_secret.as_deref().ok_or_else(|| AppError::internal("Missing YTS_SESSION_SECRET"))
}

/// Central sign-in, recorded as one KH-LOGIN journal line with its outcome (kmerhosting-supabase#44).
pub async fn kmerhosting(state: State<AppState>, req: Req) -> ApiResult {
    let ip = crate::login_log::client_ip(&req.headers);
    let result = kmerhosting_sign_in(state, req).await;
    let (success, reason) = match &result {
        Ok(response) if response.status().is_success() => (true, "sso".to_string()),
        Ok(response) => (false, format!("http_{}", response.status().as_u16())),
        Err(_) => (false, "error".to_string()),
    };
    crate::login_log::record("lxc-panel", success, &ip, "", &reason, "lxc-panel:/api/auth/kmerhosting");
    result
}

async fn kmerhosting_sign_in(State(state): State<AppState>, req: Req) -> ApiResult {
    let body = req.json_or_null();
    let ticket = string_or_empty(body.get("ticket"));
    let len = crate::zod::len16(&ticket);
    if !(32..=512).contains(&len) {
        return Ok(respond(400, json!({ "error": "Invalid sign-in ticket" })));
    }
    let exchange = state
        .http
        .post(exchange_url())
        .header("Content-Type", "application/json")
        .body(json!({ "product": "lxc", "ticket": ticket, "identityProtocol": 3 }).to_string())
        .timeout(Duration::from_secs(15))
        .send()
        .await;
    let Ok(exchange) = exchange else {
        return Ok(respond(504, json!({ "error": "The KmerHosting account service did not answer in time. Try again." })));
    };
    let status = exchange.status();
    let payload: Option<Value> = exchange.bytes().await.ok().and_then(|b| serde_json::from_slice(&b).ok()).filter(|v: &Value| !v.is_null());
    let account = payload.as_ref().and_then(|p| p.get("account"));
    if !status.is_success() || !account.and_then(|a| a.get("email")).is_some_and(truthy) {
        // 403: a member whose access to the account ended between the dash and here.
        let status = if matches!(status.as_u16(), 401 | 403) { status.as_u16() } else { 502 };
        return Ok(respond(status, json!({ "error": exchange_error(payload.as_ref()) })));
    }
    let central = account.cloned().unwrap_or(Value::Null);
    let payload = payload.unwrap_or(Value::Null);
    // A member of the account opened it: the session is theirs, limited to their role (members.rs).
    let member = payload.get("member").filter(|m| !m.is_null());
    let member = match member.map(|m| Member::from_value(m).filter(|m| is_central_uuid(&m.id))) {
        None => None,
        Some(Some(member)) if payload.get("impersonation").is_none_or(Value::is_null) => Some(member),
        Some(_) => return Ok(respond(502, json!({ "error": "The central LXC identity is invalid" }))),
    };
    let email = js_string(central.get("email")).trim().to_lowercase();
    let central_id = string_or_empty(central.get("id"));
    let mapped = string_or_empty(payload.get("productIdentity").and_then(|p| p.get("externalUserId")));
    if !is_central_uuid(&central_id) || !is_central_uuid(&mapped) || mapped != central_id {
        return Ok(respond(502, json!({ "error": "The central LXC identity is invalid" })));
    }
    let by_id = state.db.query(&format!("select {USER_SELECT} from public.yts_users where id=$1 limit 1"), params![&central_id]).await?;
    let mut user = by_id.into_first();
    let owner = state.db.query(&format!("select {USER_SELECT} from public.yts_users where lower(email)=$1 limit 1"), params![&email]).await?;
    if owner.first().is_some_and(|o| crate::util::str_of(o, "id") != central_id) {
        return Ok(respond(409, json!({ "error": "The existing LXC account is linked to a different central identity" })));
    }
    let name = first_truthy(&[central.get("fullName"), central.get("full_name")]);
    let country = first_truthy(&[central.get("country"), central.get("countryCode"), central.get("country_code")]);
    user = match user {
        None => {
            let local = email.split('@').next().unwrap_or("").to_string();
            state
                .db
                .query(
                    &format!(
                        "insert into public.yts_users(id,email,full_name,country,email_verified_at,session_version)
           values ($1,$2,$3,$4,now(),0)
           on conflict (id) do update set updated_at=now()
           returning {USER_SELECT}"
                    ),
                    params![&central_id, &email, name.cloned().unwrap_or(Value::String(local)), country.cloned()],
                )
                .await?
                .into_first()
        }
        Some(existing) => {
            let updated = state
                .db
                .query(
                    &format!(
                        "update public.yts_users
             set email=$2,full_name=$3,country=$4,email_verified_at=coalesce(email_verified_at,now()),updated_at=now()
           where id=$1
           returning {USER_SELECT}"
                    ),
                    params![
                        &central_id,
                        &email,
                        name.cloned().unwrap_or_else(|| existing.get("fullName").cloned().unwrap_or(Value::Null)),
                        country.cloned().unwrap_or_else(|| existing.get("country").cloned().unwrap_or(Value::Null))
                    ],
                )
                .await?;
            Some(updated.into_first().unwrap_or(existing))
        }
    };
    let Some(user) = user else {
        return Ok(respond(500, json!({ "error": "Unable to prepare the LXC account" })));
    };
    // yts_users.credit_balance is a compatibility mirror only. Central credit remains authoritative,
    // so the sign-in does not wait for it: a slow billing service must not hold the redirect.
    let user_id = crate::util::str_of(&user, "id").to_string();
    let mirror = state.clone();
    tokio::spawn(async move {
        let refreshed: crate::error::Result<()> = async {
            let credit = get_central_credit_balance(&mirror, &user_id).await?;
            mirror.db.query("update public.yts_users set credit_balance=$1,updated_at=now() where id=$2", params![credit.balance, &user_id]).await?;
            Ok(())
        }
        .await;
        if let Err(e) = refreshed {
            tracing::error!("Unable to refresh the local LXC credit mirror after SSO: {e}");
        }
    });
    let admin_id = string_or_empty(payload.get("impersonation").and_then(|i| i.get("adminUserId")));
    let admin_view = is_central_uuid(&admin_id);
    if let Some(member) = &member {
        // The guard asks the database on each request; asking here too gives a clear answer now.
        if crate::members::permissions(&state.db, &central_id, &member.id).await?.is_none() {
            return Ok(crate::members::access_ended());
        }
    }
    let cookie_user = if admin_view { crate::routes::spread(user.clone(), json!({ "impersonation": { "adminUserId": admin_id } })) } else { user.clone() };
    let cookie = match &member {
        Some(member) => create_member_cookie(secret(&state)?, &user, member),
        None => create_session_cookie(secret(&state)?, &cookie_user),
    };
    let preferred = first_truthy(&[central.get("preferredLanguage"), central.get("preferred_language")]).cloned().unwrap_or(json!("en"));
    let return_path = first_truthy(&[payload.get("returnPath")]).cloned().unwrap_or(json!("/dashboard"));
    Ok(with_cookie(
        ok(json!({ "ok": true, "user": user, "readOnly": false, "adminView": admin_view, "preferredLanguage": preferred, "returnPath": return_path })),
        &cookie,
    ))
}

pub async fn me(State(state): State<AppState>, req: Req) -> ApiResult {
    let Some(session) = read_session(&state, &req) else { return Ok(ok(json!({ "user": null }))) };
    let result = state
        .db
        .query(
            &format!(
                r#"select id,email,role,full_name as "fullName",country,
                  credit_balance as "creditBalance",session_version as "sessionVersion"
           from public.yts_users
           where id=$1 and email_verified_at is not null and {ACTIVE_ACCOUNT_CONDITION}"#
            ),
            params![&session.id],
        )
        .await?;
    let user = result.into_first();
    let version = |u: &Value| u.get("sessionVersion").map(number_or_zero).unwrap_or(0.0);
    let Some(user) = user.filter(|u| version(u) == session.session_version as f64) else {
        return Ok(with_cookie(ok(json!({ "user": null })), &clear_session_cookie()));
    };
    if let Some(member) = &session.member {
        let Some(permissions) = crate::members::permissions(&state.db, &session.id, &member.id).await? else {
            return Ok(with_cookie(ok(json!({ "user": null, "memberAccessEnded": true })), &clear_session_cookie()));
        };
        let mut user = crate::routes::spread(user, json!({ "role": "customer" }));
        if !permissions.iter().any(|p| p == BILLING) {
            user["creditBalance"] = Value::Null;
        }
        let member = json!({ "email": member.email, "fullName": member.full_name, "permissions": permissions });
        return Ok(ok(json!({ "user": user, "impersonation": null, "member": member })));
    }
    let impersonation = if session.impersonation.is_some() { json!({ "readOnly": false }) } else { Value::Null };
    let response = ok(json!({ "user": user, "impersonation": impersonation }));
    // Sliding 7-day session: re-issue the cookie once it is a day old.
    if session_needs_renewal(&state, &req) {
        let cookie = create_session_cookie(
            secret(&state)?,
            &json!({
                "id": user.get("id"), "email": user.get("email"), "role": user.get("role"),
                "fullName": user.get("fullName"), "country": user.get("country"),
                "sessionVersion": version(&user) as i64,
            }),
        );
        return Ok(with_cookie(response, &cookie));
    }
    Ok(response)
}

pub async fn logout() -> Response {
    with_cookie(ok(json!({ "ok": true })), &clear_session_cookie())
}

fn retired(message: &str, dashboard_url: &str) -> Response {
    respond(410, json!({ "error": "central_account_required", "message": message, "dashboardUrl": dashboard_url }))
}

pub async fn login_retired() -> Response {
    retired("LXC sign-in is managed by the central KmerHosting account.", "https://dash.kmerhosting.com/services/lxc/")
}
pub async fn login_2fa_retired() -> Response {
    retired("LXC sign-in security is managed by the central KmerHosting account.", "https://dash.kmerhosting.com/services/lxc/")
}
pub async fn register_retired() -> Response {
    retired("LXC accounts are created from the central KmerHosting account.", "https://dash.kmerhosting.com/register/")
}
pub async fn register_otp_retired() -> Response {
    retired("Email verification for LXC is managed by the central KmerHosting account.", "https://dash.kmerhosting.com/register/")
}
pub async fn forgot_password_retired() -> Response {
    retired("Password recovery is managed by the central KmerHosting account.", "https://dash.kmerhosting.com/forgot-password/")
}
pub async fn password_retired() -> Response {
    retired("Password changes are managed by the central KmerHosting account.", "https://dash.kmerhosting.com/?view=account")
}
pub async fn two_factor_retired() -> Response {
    retired("Two-factor authentication is managed by the central KmerHosting account.", "https://dash.kmerhosting.com/?view=account")
}
pub async fn delete_account_retired() -> Response {
    retired(
        "Account deletion is managed from the central KmerHosting account. LXC service deletion remains separate from account identity.",
        "https://dash.kmerhosting.com/?view=account",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuid_and_errors() {
        assert!(is_central_uuid("3f2b8c1e-1a2b-4c3d-8e9f-0123456789ab"));
        assert!(is_central_uuid("3F2B8C1E-1A2B-4C3D-BE9F-0123456789AB"));
        assert!(!is_central_uuid("3f2b8c1e-1a2b-6c3d-8e9f-0123456789ab"));
        assert!(!is_central_uuid("3f2b8c1e-1a2b-4c3d-cе9f-0123456789ab"));
        assert_eq!(exchange_error(Some(&json!({ "error": { "message": "Expired" } }))), "Expired");
        assert_eq!(exchange_error(None), "The sign-in ticket is invalid or expired");
        assert_eq!(string_or_empty(Some(&json!("  abc "))), "abc");
        assert_eq!(string_or_empty(Some(&json!(0))), "");
    }
}
