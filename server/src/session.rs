//! Signed session cookies (src/lib/server/session.ts). The cookie format is unchanged, so sessions
//! issued by the TypeScript app stay valid: `yts_session=<base64url(JSON)>.<base64url(HMAC-SHA256)>`.

use axum::response::Response;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, KeyInit, Mac};
use serde_json::{Value, json};
use sha2::Sha256;

use crate::db::Database;
use crate::http::{Req, json as json_response, with_cookie};
use crate::params;
use crate::state::AppState;

const COOKIE_NAME: &str = "yts_session";
/// A customer session lasts 7 days and slides: /api/auth/me re-issues the cookie once it is older
/// than a day.
pub const MAX_AGE_SECONDS: i64 = 60 * 60 * 24 * 7;
const RENEW_AFTER_SECONDS: i64 = 60 * 60 * 24;
/// An administrator customer view never outlives the dash impersonation capability.
const IMPERSONATION_MAX_AGE_SECONDS: i64 = 60 * 60;
/// A member of somebody else's account: a working day, never extended.
const MEMBER_MAX_AGE_SECONDS: i64 = 60 * 60 * 8;

/// The central account must still be active (SECURITY DEFINER function granted to yts_app).
pub const ACTIVE_ACCOUNT_CONDITION: &str = "public.dashboard_account_is_active(id)";

/// The person who works on the account of the session's user (members.rs).
#[derive(Debug, Clone, PartialEq)]
pub struct Member {
    pub id: String,
    pub email: String,
    pub full_name: Option<String>,
}

impl Member {
    pub fn from_value(v: &Value) -> Option<Member> {
        let text = |key: &str| v.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        Some(Member { id: text("id")?, email: text("email")?, full_name: text("fullName") })
    }
}

#[derive(Debug, Clone)]
pub struct SessionUser {
    pub id: String,
    pub email: String,
    pub role: String,
    pub full_name: Option<String>,
    pub country: Option<String>,
    pub session_version: i64,
    /// Set when an administrator opened this session from a customer view in the dash.
    pub impersonation: Option<String>,
    /// Set when a member of the account opened this session: `id` is the owner.
    pub member: Option<Member>,
    /// The user object exactly as stored in the cookie or loaded from the database.
    pub raw: Value,
}

impl SessionUser {
    pub fn from_value(v: &Value) -> Option<SessionUser> {
        let id = v.get("id")?.as_str()?.to_string();
        let email = v.get("email")?.as_str()?.to_string();
        if id.is_empty() || email.is_empty() {
            return None;
        }
        let impersonation = v.get("impersonation").and_then(|i| i.get("adminUserId")).and_then(Value::as_str).map(str::to_string);
        Some(SessionUser {
            id,
            email,
            role: crate::util::str_of(v, "role").to_string(),
            full_name: crate::util::opt_str(v, "fullName"),
            country: crate::util::opt_str(v, "country"),
            session_version: v.get("sessionVersion").map(crate::util::number_or_zero).unwrap_or(0.0) as i64,
            impersonation,
            member: None,
            raw: v.clone(),
        })
    }
}

fn now_seconds() -> i64 {
    chrono::Utc::now().timestamp()
}

fn sign(secret: &str, payload: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("hmac key");
    mac.update(payload.as_bytes());
    URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
}

/// Constant-time comparison of two strings (timingSafeEqual on equal lengths).
pub fn safe_equal(a: &str, b: &str) -> bool {
    use subtle::ConstantTimeEq;
    a.len() == b.len() && bool::from(a.as_bytes().ct_eq(b.as_bytes()))
}

/// `createSessionCookie(user)`: `user` is the object stored in the cookie.
pub fn create_session_cookie(secret: &str, user: &Value) -> String {
    let impersonating = user.get("impersonation").map(crate::util::truthy).unwrap_or(false);
    let max_age = if impersonating { IMPERSONATION_MAX_AGE_SECONDS } else { MAX_AGE_SECONDS };
    signed_cookie(secret, json!({ "user": user }), max_age)
}

/// The session of a member. The owner is under `account`, not `user`: a version of the portal that
/// does not know members reads no session here, and never the owner's.
pub fn create_member_cookie(secret: &str, account: &Value, member: &Member) -> String {
    let member = json!({ "id": member.id, "email": member.email, "fullName": member.full_name });
    signed_cookie(secret, json!({ "account": account, "member": member }), MEMBER_MAX_AGE_SECONDS)
}

fn signed_cookie(secret: &str, session: Value, max_age: i64) -> String {
    let nonce: [u8; 8] = rand::random();
    let payload_json = crate::util::merge(session, json!({ "exp": now_seconds() + max_age, "nonce": hex::encode(nonce) }));
    let payload = URL_SAFE_NO_PAD.encode(payload_json.to_string());
    let signature = sign(secret, &payload);
    format!("{COOKIE_NAME}={payload}.{signature}; Path=/; HttpOnly; SameSite=Lax; Secure; Max-Age={max_age}")
}

pub fn clear_session_cookie() -> String {
    format!("{COOKIE_NAME}=; Path=/; HttpOnly; SameSite=Lax; Secure; Max-Age=0")
}

/// The session in the request's cookie with its expiry, when the signature and expiry are valid.
pub fn read_session_with_expiry(secret: Option<&str>, cookie_header: Option<&str>) -> Option<(SessionUser, i64)> {
    let secret = secret?;
    let cookie = cookie_header.unwrap_or("");
    let value = cookie.split(';').map(str::trim).find(|part| part.starts_with(&format!("{COOKIE_NAME}=")))?.get(COOKIE_NAME.len() + 1..)?;
    if value.is_empty() {
        return None;
    }
    let mut parts = value.split('.');
    let payload = parts.next().filter(|p| !p.is_empty())?;
    let received = parts.next().filter(|p| !p.is_empty())?;
    if !safe_equal(received, &sign(secret, payload)) {
        return None;
    }
    let decoded = URL_SAFE_NO_PAD.decode(payload.trim_end_matches('=')).ok()?;
    let parsed: Value = serde_json::from_slice(&decoded).ok()?;
    let exp = parsed.get("exp").and_then(Value::as_f64).filter(|e| *e != 0.0)? as i64;
    if exp < now_seconds() {
        return None;
    }
    if let Some(member) = parsed.get("member") {
        let mut account = SessionUser::from_value(parsed.get("account")?)?;
        account.member = Some(Member::from_value(member)?);
        return Some((account, exp));
    }
    let user = SessionUser::from_value(parsed.get("user")?)?;
    Some((user, exp))
}

pub fn read_session(state: &AppState, req: &Req) -> Option<SessionUser> {
    read_session_with_expiry(state.config.session_secret.as_deref(), req.header("cookie")).map(|(u, _)| u)
}

/// True when a normal session (no customer view, no member) is older than a day and should be re-issued.
pub fn session_needs_renewal(state: &AppState, req: &Req) -> bool {
    match read_session_with_expiry(state.config.session_secret.as_deref(), req.header("cookie")) {
        Some((user, exp)) if user.impersonation.is_none() && user.member.is_none() => exp - now_seconds() < MAX_AGE_SECONDS - RENEW_AFTER_SECONDS,
        _ => false,
    }
}

const SESSION_USER_SELECT: &str = r#"id,email,role,full_name as "fullName",country,session_version as "sessionVersion""#;

pub async fn load_current_session_user(db: &Database, session_user_id: &str) -> Result<Option<Value>, crate::db::DbError> {
    let sql = format!(
        "select {SESSION_USER_SELECT}
     from public.yts_users
     where id=$1 and email_verified_at is not null and {ACTIVE_ACCOUNT_CONDITION}"
    );
    let direct = db.query(&sql, params![session_user_id]).await?;
    if let Some(row) = direct.into_first() {
        return Ok(Some(row));
    }
    // During the central UUID migration, existing signed cookies may still contain the historical
    // YourTinyServer UUID. Resolve it to the KmerHosting UUID.
    let alias = db
        .query(
            r#"select user_id as "userId"
     from public.yts_user_id_aliases
     where legacy_user_id=$1
     limit 1"#,
            params![session_user_id],
        )
        .await?;
    let Some(user_id) = alias.first().and_then(|r| r.get("userId")).and_then(Value::as_str).map(str::to_string) else {
        return Ok(None);
    };
    Ok(db.query(&sql, params![user_id]).await?.into_first())
}

fn safe_method(method: &axum::http::Method) -> bool {
    matches!(method.as_str(), "GET" | "HEAD" | "OPTIONS")
}

/// Records what an administrator did in a customer view: a yts_events row with no user_id carrying
/// the customer id and the administrator id. Fails when the row cannot be written.
pub async fn record_impersonation_action(db: &Database, req: &Req, user: &SessionUser, details: Value) -> Result<(), crate::db::DbError> {
    let Some(admin) = &user.impersonation else { return Ok(()) };
    let mut metadata = json!({
        "kind": "admin.impersonation.write",
        "impersonatorUserId": admin,
        "targetUserId": user.id,
        "method": req.method.as_str().to_uppercase(),
        "path": req.path(),
    });
    metadata = crate::util::merge(metadata, details);
    db.query(
        "insert into public.yts_events (user_id, level, message, metadata)
     values (null, 'info', 'Administrator action in customer view', $1)",
        params![&metadata],
    )
    .await?;
    Ok(())
}

/// `requireSession(request)`: the signed-in user, or the 401/503 response to send.
pub async fn require_session(state: &AppState, req: &Req) -> Result<SessionUser, Response> {
    let Some(user) = read_session(state, req) else {
        return Err(json_response(401, json!({ "error": "Authentication required" })));
    };
    // The guard checked the permission of this request. Without it, a member gets nothing.
    if user.member.as_ref().is_some_and(|member| !crate::members::let_through(&user.id, &member.id)) {
        return Err(json_response(403, json!({ "error": "Only the owner of this account can do this.", "code": "member_route_not_allowed" })));
    }
    let current = match load_current_session_user(&state.db, &user.id).await {
        Ok(c) => c,
        Err(e) => {
            tracing::error!("session lookup failed: {e}");
            return Err(crate::http::error_page(500));
        }
    };
    let expired = || with_cookie(json_response(401, json!({ "error": "Session expired" })), &clear_session_cookie());
    let Some(current) = current else { return Err(expired()) };
    let Some(mut session_user) = SessionUser::from_value(&current) else { return Err(expired()) };
    if session_user.session_version != user.session_version {
        return Err(expired());
    }
    session_user.impersonation = user.impersonation.clone();
    session_user.member = user.member.clone();
    if let (Some(admin), Some(obj)) = (&session_user.impersonation, session_user.raw.as_object_mut()) {
        obj.insert("impersonation".into(), json!({ "adminUserId": admin }));
    }
    // Administrator customer view: each change is recorded with the administrator id first.
    if session_user.impersonation.is_some()
        && !safe_method(&req.method)
        && let Err(e) = record_impersonation_action(&state.db, req, &session_user, json!({})).await
    {
        tracing::error!("Impersonation audit failed: {e}");
        return Err(json_response(
            503,
            json!({
                "error": "This change could not be recorded, so it was not made. Please try again.",
                "code": "impersonation_audit_failed",
            }),
        ));
    }
    Ok(session_user)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cookie_round_trip_and_tamper() {
        let user = json!({ "id": "u1", "email": "a@b.c", "role": "customer", "sessionVersion": 3 });
        let cookie = create_session_cookie("s", &user);
        let value = cookie.split(';').next().unwrap();
        let (read, exp) = read_session_with_expiry(Some("s"), Some(&format!("other=1; {value}"))).unwrap();
        assert_eq!(read.id, "u1");
        assert_eq!(read.session_version, 3);
        assert!(exp > now_seconds());
        assert!(read_session_with_expiry(Some("other"), Some(value)).is_none());
        let tampered = value.replacen("yts_session=", "yts_session=x", 1);
        assert!(read_session_with_expiry(Some("s"), Some(&tampered)).is_none());
        assert!(cookie.ends_with(&format!("Max-Age={MAX_AGE_SECONDS}")));
    }

    #[test]
    fn impersonation_cookie_lasts_an_hour() {
        let user = json!({ "id": "u1", "email": "a@b.c", "impersonation": { "adminUserId": "x" } });
        assert!(create_session_cookie("s", &user).ends_with("Max-Age=3600"));
    }

    #[test]
    fn member_cookie_names_the_owner_and_the_member() {
        let account = json!({ "id": "owner", "email": "o@b.c", "role": "customer", "sessionVersion": 2 });
        let member = Member { id: "m".into(), email: "m@b.c".into(), full_name: None };
        let cookie = create_member_cookie("s", &account, &member);
        assert!(cookie.ends_with("Max-Age=28800"));
        let value = cookie.split(';').next().unwrap();
        let (session, _) = read_session_with_expiry(Some("s"), Some(value)).unwrap();
        assert_eq!((session.id.as_str(), session.session_version), ("owner", 2));
        assert_eq!(session.member, Some(member));
        // Versions before members read `user`: they must find none.
        let payload = value.trim_start_matches("yts_session=").split('.').next().unwrap();
        let payload: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload).unwrap()).unwrap();
        assert!(payload.get("user").is_none());
    }

    #[test]
    fn an_incomplete_member_is_no_session() {
        for session in [
            json!({ "account": { "id": "owner", "email": "o@b.c" }, "member": {} }),
            json!({ "user": { "id": "owner", "email": "o@b.c" }, "member": { "id": "m", "email": "m@b.c" } }),
            json!({ "account": { "id": "owner", "email": "o@b.c" }, "member": null }),
        ] {
            let cookie = signed_cookie("s", session, 60);
            assert!(read_session_with_expiry(Some("s"), cookie.split(';').next()).is_none());
        }
    }

    #[test]
    fn reads_cookie_written_by_node() {
        // Payload and HMAC computed by session.ts with secret "s" (exp far in the future).
        let payload = URL_SAFE_NO_PAD.encode(r#"{"user":{"id":"u","email":"e@x.y"},"exp":99999999999,"nonce":"00"}"#);
        let cookie = format!("yts_session={payload}.{}", sign("s", &payload));
        let (user, _) = read_session_with_expiry(Some("s"), Some(&cookie)).unwrap();
        assert_eq!(user.session_version, 0);
    }
}
