//! `/api/ops-report`: an action of the portal that failed again after its automatic retry, sent by
//! the page once the server answers. Written in the private log of the Admin Console.
//! Only the name of the action is accepted: never a form value, a password or a message.

use std::sync::LazyLock;

use axum::extract::State;
use serde_json::{Value, json};

use crate::domain_proxy::RateLimiter;
use crate::http::{ApiResult, Req, error, json as respond};
use crate::state::AppState;
use crate::{auth, params, same_origin};

/// Per account: 20 reports in 15 minutes, 300 for everyone.
static LIMITER: LazyLock<RateLimiter> = LazyLock::new(|| RateLimiter::new(15 * 60_000, 20, 300, 5_000));

struct Report {
    action: String,
    code: String,
    attempts: i64,
}

fn keep(value: Option<&Value>, max: usize, allowed: &str) -> String {
    let text = value.and_then(Value::as_str).unwrap_or_default();
    text.chars().filter(|c| c.is_ascii_alphanumeric() || allowed.contains(*c)).take(max).collect()
}

fn read_report(body: &Value) -> Option<Report> {
    let action = keep(body.get("action"), 120, "/_:.- ");
    // Paths of this API only ("POST /api/orders").
    if !action.contains(" /api/") {
        return None;
    }
    let attempts = body.get("attempts").and_then(Value::as_i64).unwrap_or(1).clamp(1, 20);
    Some(Report { action, code: keep(body.get("code"), 80, "_:.-"), attempts })
}

pub async fn create(State(state): State<AppState>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    same_origin!(state, req);
    if LIMITER.limited(&user.id) {
        return Ok(error(429, "Too many requests. Try again later."));
    }
    let Some(report) = read_report(&req.json_or_empty()) else { return Ok(error(400, "Invalid report")) };
    let day = chrono::Utc::now().format("%Y-%m-%d");
    let key = format!("portal:{}:{}:{}:{day}", report.action, report.code, user.id);
    let attempts = report.attempts.to_string();
    state
        .db
        .query(
            "select public.ops_failure_record($1::text,'portal',$2::text,($3::text)::uuid,$4::text,$5::text,null,($6::text)::integer)::text as id",
            params![&key, &report.action, &user.id, &user.email, &report.code, &attempts],
        )
        .await?;
    Ok(respond(200, json!({ "ok": true })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_names_an_action_and_nothing_else() {
        let report = read_report(&json!({ "action": "POST /api/orders", "code": "http_502", "attempts": 99, "message": "secret" })).unwrap();
        assert_eq!((report.action.as_str(), report.code.as_str(), report.attempts), ("POST /api/orders", "http_502", 20));
        assert!(read_report(&json!({ "action": "<script>" })).is_none());
        assert!(read_report(&json!({})).is_none());
        assert_eq!(read_report(&json!({ "action": "GET /api/x?a=\"b\"" })).unwrap().action, "GET /api/xab");
    }
}
