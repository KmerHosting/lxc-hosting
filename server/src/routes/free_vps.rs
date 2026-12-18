//! `/api/free-vps/requests`: the customer side of Free VPS requests (see crate::free_vps).

use axum::extract::{Path, State};
use serde_json::json;

use crate::free_vps::{self, Requester};
use crate::http::{ApiResult, Req, json as respond};
use crate::state::AppState;
use crate::{auth, same_origin};

fn refusal((status, code, message): free_vps::Refusal) -> axum::response::Response {
    respond(status, json!({ "error": message, "code": code }))
}

/// POST, multipart/form-data (see free_vps::parse_request for the fields).
pub async fn create(State(state): State<AppState>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    same_origin!(state, req);
    let Some(boundary) = req.header("content-type").and_then(free_vps::boundary_of) else {
        return Ok(refusal((400, "invalid_request", "Send the form as multipart/form-data.".into())));
    };
    let Some(parts) = free_vps::parse_multipart(&req.body, &boundary) else {
        return Ok(refusal((400, "invalid_request", "The form could not be read.".into())));
    };
    let input = match free_vps::parse_request(&parts) {
        Ok(input) => input,
        Err(r) => return Ok(refusal(r)),
    };
    let ip = req.header("x-real-ip").map(str::trim).filter(|v| !v.is_empty());
    let country = req.header("cf-ipcountry").map(str::trim).filter(|v| v.len() == 2);
    let who = Requester { user_id: &user.id, ip, country };
    Ok(match free_vps::create_request(&state, &who, input).await? {
        Ok(request) => respond(201, json!({ "request": request })),
        Err(r) => refusal(r),
    })
}

/// GET: the user's latest request, or null.
pub async fn me(State(state): State<AppState>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    let request = free_vps::latest_request(&state, &user.id).await?;
    // Share step: the country we already know for this user (own data only) and the website locale for it.
    let ip_country = req.header("cf-ipcountry").map(str::trim).filter(|v| v.len() == 2);
    let known = crate::share_locale::known_country(&state.db, &user.id, ip_country).await.ok().flatten();
    let share = known.map(|(country, source)| {
        let locale = crate::share_locale::locale_for_country(&country);
        json!({ "country": country, "source": source, "locale": locale, "url": crate::share_locale::share_url(locale) })
    });
    Ok(respond(200, json!({ "request": request, "share": share })))
}

/// DELETE: cancels the user's own pending request.
pub async fn cancel(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    same_origin!(state, req);
    // Optional JSON body {"reason": "..."}; a missing or unreadable body means no reason.
    let reason = serde_json::from_slice::<serde_json::Value>(&req.body)
        .ok()
        .and_then(|v| v.get("reason").and_then(|r| r.as_str()).map(str::to_string));
    let reason = free_vps::clean_cancel_reason(reason.as_deref());
    if !free_vps::cancel_request(&state, &user.id, &id, reason).await? {
        return Ok(respond(404, json!({ "error": "No pending Free VPS request with this id.", "code": "not_found" })));
    }
    Ok(respond(200, json!({ "ok": true })))
}
