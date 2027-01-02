//! Backups of a server (crate::server_backups). 404 while YTS_BACKUPS_ENABLED is not 1, and for a
//! server that cannot have them.

use std::sync::Arc;

use axum::extract::{Path, State};
use serde_json::json;

use crate::http::{ApiResult, Req, error, json as respond, ok};
use crate::instance_access::get_owned_instance;
use crate::server_backups::{self as backups, HostEngine};
use crate::state::AppState;
use crate::{auth, same_origin};

/// The server of the signed-in owner.
macro_rules! server {
    ($state:expr, $req:expr, $id:expr) => {{
        if !backups::enabled() {
            return Ok(error(404, "Not found"));
        }
        let user = auth!($state, $req);
        match get_owned_instance(&$state.db, &user.id, &$id).await? {
            Some(instance) => instance,
            None => return Ok(error(404, "Instance not found")),
        }
    }};
}

pub async fn overview(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    let instance = server!(state, req, id);
    Ok(match backups::overview(&state, &instance).await? {
        Some(body) => ok(json!({ "backups": body })),
        None => error(404, "Not found"),
    })
}

pub async fn run(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    let instance = server!(state, req, id);
    same_origin!(state, req);
    let (status, body) = backups::request_backup(&state, &instance).await?;
    Ok(respond(status, body))
}

pub async fn restore(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    let instance = server!(state, req, id);
    same_origin!(state, req);
    let (status, body) = backups::start_restore(&state, Arc::new(HostEngine), instance, &req.json_or_empty()).await?;
    Ok(respond(status, body))
}

pub async fn quote(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    let instance = server!(state, req, id);
    let (status, body) = backups::quote_action(&state, &HostEngine, &instance).await?;
    Ok(respond(status, body))
}

pub async fn turn_on(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    let instance = server!(state, req, id);
    same_origin!(state, req);
    let (status, body) = backups::turn_on_action(&state, &HostEngine, &instance, &req.json_or_empty()).await?;
    Ok(respond(status, body))
}

pub async fn turn_off(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    let instance = server!(state, req, id);
    same_origin!(state, req);
    let (status, body) = backups::turn_off_action(&state, &instance).await?;
    Ok(respond(status, body))
}
