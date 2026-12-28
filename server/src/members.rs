//! People who work on somebody else's account (docs/ACCOUNT_MEMBERS.md in kmerhosting-supabase).
//!
//! The dash opens the portal with a ticket of its own kind; the session then names the owner of the
//! account as its user, so every handler works on the owner's servers, and the member beside it.
//! `guard` runs before the handlers, on every request of such a session:
//!
//! 1. reads the membership in the database, so a change or a removal applies to the next request;
//! 2. checks the permission the route needs (member_rules.rs; a route not listed there is refused);
//! 3. records a change in the owner's history before it runs, and refuses it when that fails;
//! 4. takes the passwords and the balance out of the answer when the member may not see them.
//!
//! `session::require_session` refuses a member session that did not come through the guard.

use axum::body::{Body, Bytes};
use axum::extract::{Request, State};
use axum::http::{HeaderValue, Method, header};
use axum::middleware::Next;
use axum::response::Response;
use serde_json::{Value, json};

use crate::db::{Database, DbError, P};
use crate::http::{Req, json as respond, with_cookie};
use crate::member_rules::{ACCESS, BILLING, Call, Rule, rule};
use crate::params;
use crate::session::{Member, SessionUser, clear_session_cookie, read_session_with_expiry};
use crate::state::AppState;

tokio::task_local! {
    /// The account and the member the guard let through, for the time of the request.
    static ALLOWED: (String, String);
}

/// True inside a request that the guard let through for this member on this account.
pub fn let_through(account_id: &str, member_id: &str) -> bool {
    ALLOWED.try_with(|(account, member)| account == account_id && member == member_id).unwrap_or(false)
}

/// What the member may do on the account now; None when they may do nothing (removed, or one of the
/// two accounts is suspended).
pub async fn permissions(db: &Database, account_id: &str, member_id: &str) -> Result<Option<Vec<String>>, DbError> {
    let result = db.query("select public.account_member_permissions($1::uuid,$2::uuid) as permissions", params![account_id, member_id]).await?;
    let list = result.first().and_then(|row| row.get("permissions")).and_then(Value::as_array);
    Ok(list.map(|list| list.iter().filter_map(Value::as_str).map(str::to_string).collect()))
}

pub fn access_ended() -> Response {
    let body = json!({ "error": "You no longer have access to this account.", "code": "member_access_ended" });
    with_cookie(respond(403, body), &clear_session_cookie())
}

fn owner_only() -> Response {
    respond(403, json!({ "error": "Only the owner of this account can do this.", "code": "member_route_not_allowed" }))
}

fn not_permitted(permission: &str) -> Response {
    respond(403, json!({ "error": "Your role on this account does not allow this.", "code": "member_permission_required", "permission": permission }))
}

/// Writes the change in the owner's history: who asked for it, and on which server when there is one.
async fn record(db: &Database, session: &SessionUser, member: &Member, req: &Req, action: &str) -> Result<(), DbError> {
    let path: Vec<&str> = req.path().split('/').collect();
    let target = match path.as_slice() {
        ["", "api", "instances" | "databases", id, ..] => Some(*id),
        _ => None,
    };
    let metadata = json!({
        "kind": "team.member.write",
        "memberUserId": member.id,
        "memberEmail": member.email,
        "method": req.method.as_str(),
        "path": req.path(),
    });
    db.query(
        "insert into public.yts_events (user_id, instance_id, level, message, metadata)
     values ($1::uuid,
             (select i.id from public.yts_instances i where i.user_id=$1::uuid and i.id::text=$2
              union all
              select i.id from public.yts_databases d join public.yts_instances i on i.order_id=d.order_id where d.user_id=$1::uuid and d.id::text=$2
              limit 1),
             'info', $3, $4)",
        params![&session.id, target, format!("{} (team member): {action}", member.email), P::json(&metadata)],
    )
    .await?;
    Ok(())
}

/// Takes out what the member may not see, wherever it is in the answer. True when something was.
fn hide(value: &mut Value, access: bool, billing: bool) -> bool {
    let mut hidden = false;
    match value {
        Value::Array(items) => {
            for item in items {
                hidden |= hide(item, access, billing);
            }
        }
        Value::Object(fields) => {
            for (name, field) in fields {
                let secret = match name.as_str() {
                    "rootPassword" | "password" | "connectionString" => !access,
                    "creditBalance" | "billingProfile" => !billing,
                    _ => false,
                };
                if !secret {
                    hidden |= hide(field, access, billing);
                } else if !field.is_null() {
                    *field = Value::Null;
                    hidden = true;
                }
            }
        }
        _ => {}
    }
    hidden
}

async fn without_secrets(response: Response, granted: &[String]) -> Response {
    let has = |permission: &str| granted.iter().any(|entry| entry == permission);
    // Whoever may spend fills in the billing address of an order, so they see it.
    let (access, billing) = (has(ACCESS), has(BILLING) || has(crate::member_rules::SPEND));
    let is_json = response.headers().get(header::CONTENT_TYPE).is_some_and(|value| value.as_bytes().starts_with(b"application/json"));
    if (access && billing) || !is_json {
        return response;
    }
    let (mut parts, body) = response.into_parts();
    let bytes = axum::body::to_bytes(body, usize::MAX).await;
    let read = bytes.ok().and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok().map(|value| (bytes, value)));
    let Some((bytes, mut value)) = read else { return crate::http::error_page(500) };
    let bytes = if hide(&mut value, access, billing) { Bytes::from(value.to_string()) } else { bytes };
    parts.headers.insert(header::CONTENT_LENGTH, HeaderValue::from(bytes.len()));
    Response::from_parts(parts, Body::from(bytes))
}

pub async fn guard(State(state): State<AppState>, request: Request, next: Next) -> Response {
    if !request.uri().path().starts_with("/api/") {
        return next.run(request).await;
    }
    let cookie = request.headers().get(header::COOKIE).and_then(|value| value.to_str().ok());
    let session = read_session_with_expiry(state.config.session_secret.as_deref(), cookie).map(|(session, _)| session);
    let Some((session, member)) = session.and_then(|session| session.member.clone().map(|member| (session, member))) else {
        return next.run(request).await;
    };

    let (parts, body) = request.into_parts();
    let safe = matches!(parts.method, Method::GET | Method::HEAD | Method::OPTIONS);
    // The permission can depend on the action in the body.
    let Ok(body) = axum::body::to_bytes(body, if safe { 0 } else { crate::app::BODY_LIMIT }).await else {
        return respond(413, json!({ "error": "The request is too large." }));
    };
    let req = Req { method: parts.method.clone(), uri: parts.uri.clone(), headers: parts.headers.clone(), body: body.clone() };
    let input = req.json_or_empty();
    let needed = rule(Call {
        method: req.method.as_str(),
        path: req.path(),
        credentials: req.param("credentials").is_some_and(|id| !id.is_empty()),
        action: input.get("action").and_then(Value::as_str),
        free_grant: input.get("freeGrant").is_some_and(crate::util::truthy),
    });
    let request = Request::from_parts(parts, Body::from(body));
    let (permission, change) = match needed {
        Rule::Open => return next.run(request).await,
        Rule::Closed => return owner_only(),
        Rule::Read(permission) => (permission, None),
        Rule::Write(permission, action) => (permission, Some(action)),
    };
    let granted = match permissions(&state.db, &session.id, &member.id).await {
        Ok(Some(granted)) => granted,
        Ok(None) => return access_ended(),
        Err(e) => {
            tracing::error!("Membership lookup failed: {e}");
            return respond(503, json!({ "error": "Your access could not be checked. Please try again.", "code": "member_check_failed" }));
        }
    };
    if !granted.iter().any(|entry| entry == permission) {
        return not_permitted(permission);
    }
    if !safe && let Some(refused) = crate::instance_access::assert_same_origin(&state, &req) {
        return refused;
    }
    if let Some(action) = change
        && let Err(e) = record(&state.db, &session, &member, &req, action).await
    {
        tracing::error!("Recording a member's change failed: {e}");
        let body = json!({ "error": "This change could not be recorded, so it was not made. Please try again.", "code": "member_audit_failed" });
        return respond(503, body);
    }
    let response = ALLOWED.scope((session.id.clone(), member.id.clone()), next.run(request)).await;
    without_secrets(response, &granted).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::read_json;

    fn list(entries: &[&str]) -> Vec<String> {
        entries.iter().map(|entry| entry.to_string()).collect()
    }

    fn answer() -> Response {
        respond(
            200,
            json!({
                "instances": [{ "hostname": "a", "rootPassword": "secret" }],
                "database": { "password": "secret", "connectionString": "secret", "user": "db" },
                "user": { "creditBalance": 12 },
            }),
        )
    }

    #[tokio::test]
    async fn answers_lose_what_the_member_may_not_see() {
        let (_, viewer) = read_json(without_secrets(answer(), &list(&["services.view"])).await).await;
        assert_eq!(viewer["instances"][0], json!({ "hostname": "a", "rootPassword": null }));
        assert_eq!(viewer["database"], json!({ "password": null, "connectionString": null, "user": "db" }));
        assert_eq!(viewer["user"]["creditBalance"], Value::Null);
        let (_, technical) = read_json(without_secrets(answer(), &list(&["services.view", "services.access"])).await).await;
        assert_eq!(technical["instances"][0]["rootPassword"], "secret");
        assert_eq!(technical["user"]["creditBalance"], Value::Null);
        let (_, all) = read_json(without_secrets(answer(), &list(&["services.access", "billing.view"])).await).await;
        assert_eq!(all, read_json(answer()).await.1);
    }

    #[test]
    fn outside_the_guard_no_member_is_let_through() {
        assert!(!let_through("a", "m"));
    }

    #[tokio::test]
    async fn the_guard_vouches_for_one_member_on_one_account() {
        ALLOWED
            .scope(("a".into(), "m".into()), async {
                assert!(let_through("a", "m"));
                assert!(!let_through("a", "x"));
                assert!(!let_through("b", "m"));
            })
            .await;
    }
}
