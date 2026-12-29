//! `/api/free-vps/requests`: the customer side of Free VPS requests (see crate::free_vps).

use axum::extract::{Path, State};
use serde_json::json;

use crate::error::Error;
use crate::free_vps::{self, Requester};
use crate::http::{ApiResult, Req, json as respond};
use crate::state::AppState;
use crate::{auth, same_origin};

fn refusal((status, code, message): free_vps::Refusal) -> axum::response::Response {
    respond(status, json!({ "error": message, "code": code }))
}

/// POST, multipart/form-data (see free_vps::parse_request and parse_app for the fields).
pub async fn create(State(state): State<AppState>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    same_origin!(state, req);
    let Some(boundary) = req.header("content-type").and_then(free_vps::boundary_of) else {
        return Ok(refusal((400, "invalid_request", "Send the form as multipart/form-data.".into())));
    };
    let Some(parts) = free_vps::parse_multipart(&req.body, &boundary) else {
        return Ok(refusal((400, "invalid_request", "The form could not be read.".into())));
    };
    let header = |name: &str| req.header(name).map(str::trim).filter(|v| !v.is_empty()).map(str::to_string);
    let who =
        Requester { user_id: user.id.clone(), email: user.email.clone(), ip: header("x-real-ip"), country: header("cf-ipcountry").filter(|v| v.len() == 2) };
    // Its own task: it finishes even when the browser closes the connection.
    let created = tokio::spawn(async move { free_vps::create_request(&state, &who, parts).await }).await;
    Ok(match created.map_err(|e| Error::msg(format!("Free VPS request failed: {e}")))?? {
        Ok(request) => respond(201, json!({ "request": request })),
        Err(r) => refusal(r),
    })
}

/// GET, public: whether new requests are closed.
pub async fn status() -> ApiResult {
    Ok(respond(200, json!({ "closed": free_vps::closed() })))
}

/// POST: puts the signed-in account on the Free VPS waitlist. Optional JSON body {"locale": "fr"}.
pub async fn join_waitlist(State(state): State<AppState>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    same_origin!(state, req);
    let body = serde_json::from_slice::<serde_json::Value>(&req.body).unwrap_or_default();
    let locale = free_vps::clean_locale(body.get("locale").and_then(|v| v.as_str()));
    if !free_vps::join_waitlist(&state, &user.id, &user.email, locale).await? {
        return Ok(respond(409, json!({ "error": "You already have a Free VPS.", "code": "free_vps_already_used" })));
    }
    Ok(respond(200, json!({ "ok": true })))
}

/// DELETE: takes the signed-in account off the Free VPS waitlist. Harmless when repeated.
pub async fn leave_waitlist(State(state): State<AppState>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    same_origin!(state, req);
    Ok(match free_vps::leave_waitlist(&state, &user.id, &user.email).await? {
        Ok(()) => respond(200, json!({ "ok": true })),
        Err(r) => refusal(r),
    })
}

/// GET: whether the signed-in account is on the waitlist, and its open invitation or null.
pub async fn waitlist(State(state): State<AppState>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    let joined = free_vps::on_waitlist(&state, &user.email).await?;
    let invitation = free_vps::open_invitation(&state, &user.email).await?.map(|until| json!({ "expiresAt": until }));
    Ok(respond(200, json!({ "joined": joined, "invitation": invitation })))
}

/// GET: the user's latest request, or null.
pub async fn me(State(state): State<AppState>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    let request = free_vps::latest_request(&state, &user.id).await?;
    Ok(respond(200, json!({ "request": request })))
}

/// DELETE: cancels the user's own pending request.
pub async fn cancel(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    same_origin!(state, req);
    // Optional JSON body {"reason": "..."}; a missing or unreadable body means no reason.
    let reason = serde_json::from_slice::<serde_json::Value>(&req.body).ok().and_then(|v| v.get("reason").and_then(|r| r.as_str()).map(str::to_string));
    let reason = free_vps::clean_cancel_reason(reason.as_deref());
    if !free_vps::cancel_request(&state, &user.id, &id, reason).await? {
        return Ok(respond(404, json!({ "error": "No pending Free VPS request with this id.", "code": "not_found" })));
    }
    Ok(respond(200, json!({ "ok": true })))
}
