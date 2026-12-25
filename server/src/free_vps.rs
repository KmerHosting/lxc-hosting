//! Free VPS on manual approval (#6): requests, the customer's view of them, and the approval worker that turns an approved request into a free order.
//!
//! - `POST /api/free-vps/requests` (multipart): eligibility checks, then a `pending` row.
//!   Nothing is provisioned.
//! - The admin console only changes the row (approved / rejected).
//! - The worker (jobs loop) picks approved rows without an order, re-checks one per account and
//!   YTS_FREE_VPS_MAX, places the free order on the chosen host through `routes::orders`, and
//!   queues its provisioning. A refusal sets the row back to rejected with a reason.
//! - Emails (received / approved / rejected) go through the outbox, one per request and kind
//!   (event keys `free-vps-received:{id}`, `free-vps-approved:{id}`, `free-vps-rejected:{id}`).

use std::sync::LazyLock;

use serde_json::{Value, json};

use crate::db::Db;
use crate::domain_proxy::RateLimiter;
use crate::email_outbox::{LifecycleEmail, queue_lifecycle_email};
use crate::error::{Error, Result};
use crate::params;
use crate::state::AppState;
use crate::util::{js_slice, str_of};

/// The page a request comes from (the column is required).
const REQUEST_PAGE: &str = "https://kmerhosting.com/services/lxc-vps-hosting";
/// Request bodies: a page opened before the update can still send images, which are ignored.
pub const BODY_LIMIT: usize = 16 * 1024 * 1024;
/// Attempts per user per rolling 24 hours (every request counts, cancelled or not).
pub const MAX_REQUESTS_PER_DAY: f64 = 3.0;
const MAX_HEARD_FROM: usize = 300;

/// Per client IP: 10 requests an hour, 300 an hour for everyone, 5,000 clients tracked.
static IP_LIMITER: LazyLock<RateLimiter> = LazyLock::new(|| RateLimiter::new(60 * 60_000, 10, 300, 5_000));

// ---- Multipart ----

#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub name: String,
    pub filename: Option<String>,
    pub content_type: Option<String>,
    pub data: Vec<u8>,
}

/// The boundary of a `multipart/form-data` Content-Type.
pub fn boundary_of(content_type: &str) -> Option<String> {
    let (kind, rest) = content_type.split_once(';')?;
    if !kind.trim().eq_ignore_ascii_case("multipart/form-data") {
        return None;
    }
    rest.split(';')
        .filter_map(|p| p.trim().split_once('='))
        .find(|(k, _)| k.trim().eq_ignore_ascii_case("boundary"))
        .map(|(_, v)| v.trim().trim_matches('"').to_string())
        .filter(|b| !b.is_empty() && b.len() <= 70)
}

fn find(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || from > haystack.len() {
        return None;
    }
    haystack[from..].windows(needle.len()).position(|w| w == needle).map(|p| p + from)
}

fn header_param(header: &str, key: &str) -> Option<String> {
    header
        .split(';')
        .skip(1)
        .filter_map(|p| p.trim().split_once('='))
        .find(|(k, _)| k.trim().eq_ignore_ascii_case(key))
        .map(|(_, v)| v.trim().trim_matches('"').to_string())
}

/// Parses a `multipart/form-data` body (RFC 7578). None when it is malformed.
pub fn parse_multipart(body: &[u8], boundary: &str) -> Option<Vec<Part>> {
    let delimiter = format!("--{boundary}").into_bytes();
    let mut parts = Vec::new();
    let mut pos = find(body, &delimiter, 0)? + delimiter.len();
    loop {
        if body.get(pos..pos + 2) == Some(b"--") {
            return Some(parts);
        }
        if body.get(pos..pos + 2) != Some(b"\r\n") {
            return None;
        }
        pos += 2;
        let headers_end = find(body, b"\r\n\r\n", pos)?;
        let headers = std::str::from_utf8(&body[pos..headers_end]).ok()?;
        let data_start = headers_end + 4;
        let next = find(body, &[b"\r\n".as_slice(), &delimiter].concat(), data_start)?;
        let mut part = Part { name: String::new(), filename: None, content_type: None, data: body[data_start..next].to_vec() };
        for line in headers.split("\r\n") {
            let (key, value) = line.split_once(':')?;
            match key.trim().to_ascii_lowercase().as_str() {
                "content-disposition" => {
                    part.name = header_param(value, "name")?;
                    part.filename = header_param(value, "filename");
                }
                "content-type" => part.content_type = Some(value.trim().to_string()),
                _ => {}
            }
        }
        if part.name.is_empty() || parts.len() >= 20 {
            return None;
        }
        parts.push(part);
        pos = next + 2 + delimiter.len();
    }
}

// ---- Request input ----

#[derive(Debug, Clone, PartialEq)]
pub struct RequestInput {
    pub host_id: Option<String>,
    pub distribution: String,
    pub hostname: String,
    pub ssh_public_key: Option<String>,
    /// Optional answer to "How did you hear about KmerHosting?" (300 characters at most).
    pub heard_from: Option<String>,
}

/// A refusal: status, code, message.
pub type Refusal = (u16, &'static str, String);

fn refuse(status: u16, code: &'static str, message: &str) -> Refusal {
    (status, code, message.to_string())
}

/// Checks the multipart fields of a request. Unknown fields and files are ignored.
pub fn parse_request(parts: &[Part]) -> std::result::Result<RequestInput, Refusal> {
    let text = |name: &str| {
        parts.iter().find(|p| p.name == name && p.filename.is_none()).and_then(|p| String::from_utf8(p.data.clone()).ok()).map(|s| s.trim().to_string())
    };
    let invalid = |message: &str| refuse(400, "invalid_request", message);
    // The customer picks the server; an empty or missing hostId means the default host.
    let host_id = text("hostId").filter(|h| !h.is_empty() && h.len() <= 64);
    // The customer must accept the acceptable use rules (no phishing, spam, malware, attacks, illegal content).
    if text("acceptUse").as_deref() != Some("yes") {
        return Err(refuse(400, "acceptable_use_required", "Accept the acceptable use rules to request a Free VPS."));
    }
    let distribution = text("distribution").unwrap_or_default();
    if !crate::catalog::is_supported_distribution(&distribution) {
        return Err(invalid("Unsupported Linux distribution"));
    }
    let hostname = text("hostname").unwrap_or_default();
    if !crate::routes::orders::is_order_hostname(&hostname) {
        return Err(invalid("Invalid string: must match pattern /^[a-z0-9][a-z0-9-]{1,47}$/"));
    }
    let ssh_public_key = text("sshPublicKey").filter(|k| !k.is_empty());
    if ssh_public_key.as_ref().is_some_and(|k| k.len() > 2000 || k.contains(['\r', '\n'])) {
        return Err(invalid("Invalid SSH public key"));
    }
    let heard_from = text("heardFrom").filter(|n| !n.is_empty()).map(|n| n.chars().take(MAX_HEARD_FROM).collect::<String>());
    Ok(RequestInput { host_id, distribution, hostname, ssh_public_key, heard_from })
}

// ---- Eligibility ----

/// The free checks of today's order path, as refusals: one Free VPS per account (a stopped one
/// counts until deleted), and YTS_FREE_VPS_MAX servers in total.
pub async fn free_vps_refusal(client: &Db, user_id: &str) -> Result<Option<Refusal>> {
    let existing = client
        .query(
            "select 1 from public.yts_orders o left join public.yts_instances i on i.order_id=o.id
         where o.user_id=$1 and coalesce(i.plan_code,o.plan_code)='free' and o.status not in ('refunded','cancelled','failed')
           and coalesce(i.status,'') <> 'deleted' limit 1",
            params![user_id],
        )
        .await?;
    if existing.first().is_some() {
        return Ok(Some(refuse(
            409,
            "free_vps_already_used",
            "You already have a Free VPS. One per account at a time: a new one can be created once the current one is deleted (30 days after it becomes inactive, or when you delete it).",
        )));
    }
    let max = crate::config::env("YTS_FREE_VPS_MAX").map(|v| crate::zod::js_number(&Value::String(v))).unwrap_or(100.0);
    let count = client.query("select count(*)::text as count from public.yts_instances where plan_code='free' and status <> 'deleted'", params![]).await?;
    let used = count.first().map(|r| crate::zod::js_number(r.get("count").unwrap_or(&Value::Null))).unwrap_or(0.0);
    if used >= max {
        return Ok(Some(refuse(409, "free_vps_sold_out", "The Free VPS is out of stock right now. Try again later.")));
    }
    Ok(None)
}

/// New requests are refused while YTS_FREE_VPS_CLOSED is set (any value but 0 or false) or the
/// catalog says out of stock. Requests already approved still get their server.
pub fn closed() -> bool {
    crate::catalog::catalog().free_vps.out_of_stock || closed_value(crate::config::env("YTS_FREE_VPS_CLOSED").as_deref())
}

fn closed_value(value: Option<&str>) -> bool {
    !matches!(value.unwrap_or("").trim().to_ascii_lowercase().as_str(), "" | "0" | "false")
}

/// Everything checked before a request is accepted, in order. `requests_today` counts the user's
/// requests of the last 24 hours, `pending` whether one is still waiting.
pub fn request_refusal(closed: bool, pending: bool, requests_today: f64) -> Option<Refusal> {
    if closed {
        return Some(refuse(409, "free_vps_closed", "The Free VPS is closed right now. Try again later."));
    }
    if pending {
        return Some(refuse(409, "free_vps_request_pending", "Your Free VPS request is already in preparation."));
    }
    if requests_today >= MAX_REQUESTS_PER_DAY {
        return Some(refuse(429, "free_vps_rate_limited", "Too many Free VPS requests today. Try again tomorrow."));
    }
    None
}

// ---- Customer API ----

const REQUEST_COLUMNS: &str = r#"r.id,r.status,r.host_id as "hostId",r.distribution,r.hostname,
       r.reject_reason as "rejectReason",r.created_at as "createdAt",r.reviewed_at as "reviewedAt",r.order_id as "orderId",
       (select i.id from public.yts_instances i where i.order_id=r.order_id order by i.created_at desc limit 1) as "instanceId",
       (select case when i.status <> 'deleted' and i.billing_status in ('suspended','cancelled') then 'suspended' else i.status end
          from public.yts_instances i where i.order_id=r.order_id order by i.created_at desc limit 1) as "instanceStatus",
       (select i.delete_at from public.yts_instances i where i.order_id=r.order_id order by i.created_at desc limit 1) as "deleteAt""#;

/// An approved request whose server is gone: deleted, or never created and its order closed.
/// The customer sees nothing for it and can send a new request.
const SERVER_GONE: &str = r#"q.status='approved' and (
         coalesce(q."instanceStatus",'')='deleted'
         or (q."instanceId" is null and exists (
           select 1 from public.yts_orders o where o.id=q."orderId" and o.status in ('cancelled','refunded','failed'))))"#;

/// The latest request, or null when there is none or when its server no longer exists.
pub async fn latest_request(state: &AppState, user_id: &str) -> Result<Option<Value>> {
    Ok(state
        .db
        .query(
            &format!(
                "select q.* from (select {REQUEST_COLUMNS} from public.lxc_free_vps_requests r
                  where r.user_id=$1 order by r.created_at desc limit 1) q where not ({SERVER_GONE})"
            ),
            params![user_id],
        )
        .await?
        .into_first())
}

pub struct Requester<'a> {
    pub user_id: &'a str,
    pub ip: Option<&'a str>,
    pub country: Option<&'a str>,
}

/// Creates a pending request: 201 `{ request }`, or a refusal.
pub async fn create_request(state: &AppState, who: &Requester<'_>, input: RequestInput) -> Result<std::result::Result<Value, Refusal>> {
    if IP_LIMITER.limited(who.ip.unwrap_or("unknown")) {
        return Ok(Err(refuse(429, "free_vps_rate_limited", "Too many Free VPS requests from this network. Try again later.")));
    }
    let mut input = input;
    if input.host_id.is_none() {
        input.host_id = Some(crate::hosts::default_host(&state.db).await?.id.clone());
    }
    let host_id = input.host_id.clone().unwrap_or_default();
    if crate::hosts::orderable(&state.db, &host_id).await?.is_none() {
        return Ok(Err(refuse(400, "host_unavailable", "This server location is not available. Choose another one.")));
    }
    let client = state.db.connect_client().await?;
    let counts = client
        .query(
            "select count(*) filter (where created_at > now() - interval '24 hours')::text as today,
                    count(*) filter (where status='pending')::text as pending
               from public.lxc_free_vps_requests where user_id=$1",
            params![who.user_id],
        )
        .await?;
    let row = counts.first().cloned().unwrap_or(Value::Null);
    if let Some(refusal) = request_refusal(closed(), crate::util::num_of(&row, "pending") > 0.0, crate::util::num_of(&row, "today")) {
        return Ok(Err(refusal));
    }
    if let Some(refusal) = free_vps_refusal(&client, who.user_id).await? {
        return Ok(Err(refusal));
    }
    drop(client);
    let id = uuid::Uuid::new_v4().to_string();
    let client = state.db.connect_client().await?;
    client.begin().await?;
    let inserted: Result<()> = async {
        client
            .query(
                "insert into public.lxc_free_vps_requests
                   (id,user_id,host_id,distribution,hostname,ssh_public_key,share_url,request_ip,request_country,heard_from)
                 values ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
                params![
                    &id,
                    who.user_id,
                    &host_id,
                    &input.distribution,
                    &input.hostname,
                    input.ssh_public_key.clone(),
                    REQUEST_PAGE,
                    who.ip,
                    who.country,
                    input.heard_from.clone()
                ],
            )
            .await?;
        queue_lifecycle_email(
            &client,
            &LifecycleEmail {
                user_id: who.user_id,
                instance_id: None,
                event_key: &format!("free-vps-received:{id}"),
                template: "free-vps-received",
                subject: "Free VPS request received",
                payload: json!({ "hostname": input.hostname }),
            },
        )
        .await?;
        client.commit().await?;
        Ok(())
    }
    .await;
    if let Err(e) = inserted {
        client.rollback().await;
        if e.code() == "23505" {
            return Ok(Err(refuse(409, "free_vps_request_pending", "Your Free VPS request is already in preparation.")));
        }
        return Err(e);
    }
    Ok(Ok(latest_request(state, who.user_id).await?.unwrap_or(Value::Null)))
}

// ---- Waitlist ----

const WAITLIST_PRODUCT: &str = "free-vps";

/// Adds the account's email to the Free VPS waitlist. Joining twice keeps one row.
pub async fn join_waitlist(state: &AppState, email: &str, locale: &str) -> Result<()> {
    state
        .db
        .query(
            "insert into public.product_waitlist (email,product,locale) values (lower($1),$2,$3) on conflict do nothing",
            params![email, WAITLIST_PRODUCT, locale],
        )
        .await?;
    Ok(())
}

pub async fn on_waitlist(state: &AppState, email: &str) -> Result<bool> {
    let rows =
        state.db.query("select 1 from public.product_waitlist where lower(email)=lower($1) and product=$2 limit 1", params![email, WAITLIST_PRODUCT]).await?;
    Ok(rows.first().is_some())
}

/// A short language tag such as "fr" or "zh-Hans"; "en" for anything else.
pub fn clean_locale(raw: Option<&str>) -> &str {
    raw.map(str::trim).filter(|v| (2..=10).contains(&v.len()) && v.chars().all(|c| c.is_ascii_alphabetic() || c == '-')).unwrap_or("en")
}

/// Cancels the user's own pending request. false when there is none with this id.
/// Trims the customer's optional cancel reason and caps it at 500 characters; None when empty.
pub fn clean_cancel_reason(raw: Option<&str>) -> Option<String> {
    let text = raw.unwrap_or("").trim();
    if text.is_empty() {
        return None;
    }
    Some(text.chars().take(500).collect::<String>().trim_end().to_string())
}

pub async fn cancel_request(state: &AppState, user_id: &str, id: &str, reason: Option<String>) -> Result<bool> {
    if !crate::zod::is_uuid(id) {
        return Ok(false);
    }
    // The screenshots stay: the administrator deletes them by hand from the admin console.
    let updated = state
        .db
        .query(
            "update public.lxc_free_vps_requests set status='cancelled',cancel_reason=$3,updated_at=now()
              where id=$1 and user_id=$2 and status='pending'
          returning id",
            params![id, user_id, reason],
        )
        .await?;
    Ok(updated.first().is_some())
}

// ---- Approval worker ----

fn is_missing_table(e: &Error) -> bool {
    e.code() == "42P01" || e.code() == "42703"
}

/// What the customer reads when an approved request cannot become a server.
pub fn approval_refusal_reason(error: &Error) -> String {
    if error.is("CapacityError") {
        return "The chosen server location is full for the Free VPS. Send a new request and choose another location.".into();
    }
    match error.message.as_str() {
        "FREE_VPS_ALREADY_USED" => "You already have a Free VPS. One per account at a time.".into(),
        "FREE_VPS_SOLD_OUT" => "The Free VPS is out of stock right now. Try again later.".into(),
        "HOST_UNAVAILABLE" => "The chosen server location is no longer available. Send a new request and choose another location.".into(),
        "PLAN_NOT_FOUND" => "The Free VPS is not available right now.".into(),
        _ => "Your Free VPS could not be created. Send a new request or contact support.".into(),
    }
}

/// One pass of the worker: approved requests become orders, rejected ones get their email.
pub async fn process_free_vps_requests(state: &AppState, limit: usize) -> Result<usize> {
    let mut done = 0;
    while done < limit {
        match approve_next(state).await {
            Ok(true) => done += 1,
            Ok(false) => break,
            Err(e) if is_missing_table(&e) => return Ok(done),
            Err(e) => return Err(e),
        }
    }
    if let Err(e) = queue_rejection_emails(state).await
        && !is_missing_table(&e)
    {
        return Err(e);
    }
    Ok(done)
}

/// Turns the oldest approved request without an order into a free order. Idempotent: the row is
/// locked and must still have no order; the order uses the request id as its idempotency key.
async fn approve_next(state: &AppState) -> Result<bool> {
    let client = state.db.connect_client().await?;
    client.begin().await?;
    let row = match client
        .query(
            r#"select r.id,r.user_id as "userId",r.host_id as "hostId",r.distribution,r.hostname,r.ssh_public_key as "sshPublicKey",u.email
                 from public.lxc_free_vps_requests r join public.yts_users u on u.id=r.user_id
                where r.status='approved' and r.order_id is null
                order by r.reviewed_at nulls first, r.created_at
                for update of r skip locked limit 1"#,
            params![],
        )
        .await
    {
        Ok(r) => r.into_first(),
        Err(e) => {
            client.rollback().await;
            return Err(e.into());
        }
    };
    let Some(row) = row else {
        client.rollback().await;
        return Ok(false);
    };
    let id = str_of(&row, "id").to_string();
    client.query("savepoint free_vps_order", params![]).await?;
    let placed = place_free_order(state, &client, &row).await;
    match placed {
        Ok(order_id) => {
            let finished: Result<()> = async {
                client
                    .query("update public.lxc_free_vps_requests set order_id=$1,provision_error=null,updated_at=now() where id=$2", params![&order_id, &id])
                    .await?;
                queue_lifecycle_email(
                    &client,
                    &LifecycleEmail {
                        user_id: str_of(&row, "userId"),
                        instance_id: None,
                        event_key: &format!("free-vps-approved:{id}"),
                        template: "free-vps-approved",
                        subject: "Your Free VPS is approved",
                        payload: json!({ "hostname": str_of(&row, "hostname") }),
                    },
                )
                .await?;
                client.commit().await?;
                Ok(())
            }
            .await;
            if let Err(e) = finished {
                client.rollback().await;
                return Err(e);
            }
            tracing::info!("Free VPS request {id} approved: order {order_id}");
        }
        Err(e) => {
            // Undo the order attempt, keep the row lock, record the refusal.
            client.query("rollback to savepoint free_vps_order", params![]).await?;
            let reason = approval_refusal_reason(&e);
            let updated = client
                .query(
                    "update public.lxc_free_vps_requests
                        set status='rejected',reject_reason=$1,provision_error=$2,updated_at=now()
                      where id=$3 and status='approved' and order_id is null",
                    params![&reason, js_slice(&e.message, 1000), &id],
                )
                .await;
            match updated {
                Ok(_) => client.commit().await?,
                Err(db) => {
                    client.rollback().await;
                    return Err(db.into());
                }
            }
            tracing::warn!("Free VPS request {id} could not be provisioned: {}", e.message);
        }
    }
    Ok(true)
}

async fn place_free_order(state: &AppState, client: &Db, row: &Value) -> Result<String> {
    let host_id = str_of(row, "hostId");
    // A disabled host takes no new server, even an approved one (no silent move either).
    if !crate::hosts::get(&state.db, host_id).await.is_ok_and(|h| h.enabled) {
        return Err(Error::msg("HOST_UNAVAILABLE"));
    }
    let input = crate::routes::orders::OrderInput {
        plan: "free".into(),
        region: crate::hosts::DEFAULT_REGION.into(),
        distro: str_of(row, "distribution").to_string(),
        hostname: str_of(row, "hostname").to_string(),
        ssh_key: row.get("sshPublicKey").and_then(Value::as_str).filter(|k| !k.is_empty()).map(str::to_string),
        billing_months: 1,
        managed: false,
        idempotency_key: str_of(row, "id").to_string(),
        billing: None,
        promo_code: None,
        free_grant: false,
        app: None,
        app_domain: None,
        host_id: Some(host_id.to_string()),
        approved_request: true,
    };
    crate::routes::orders::place_order(state, client, str_of(row, "userId"), str_of(row, "email"), &input, None, host_id).await
}

/// The rejection email of every request rejected in the last 7 days that has none yet.
async fn queue_rejection_emails(state: &AppState) -> Result<()> {
    let rows = state
        .db
        .query(
            r#"select r.id,r.user_id as "userId",r.hostname,r.reject_reason as "rejectReason"
                 from public.lxc_free_vps_requests r
                where r.status='rejected' and r.updated_at > now() - interval '7 days'
                  and not exists (select 1 from public.yts_email_outbox e where e.event_key='free-vps-rejected:' || r.id::text)
                order by r.updated_at limit 20"#,
            params![],
        )
        .await?;
    if rows.rows.is_empty() {
        return Ok(());
    }
    let client = state.db.connect_client().await?;
    for row in &rows.rows {
        queue_lifecycle_email(
            &client,
            &LifecycleEmail {
                user_id: str_of(row, "userId"),
                instance_id: None,
                event_key: &format!("free-vps-rejected:{}", str_of(row, "id")),
                template: "free-vps-rejected",
                subject: "Your Free VPS request was not approved",
                payload: json!({ "hostname": str_of(row, "hostname"), "reason": str_of(row, "rejectReason") }),
            },
        )
        .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A body with the given fields, and one image as sent by a page opened before the update.
    fn body(boundary: &str, fields: &[(&str, &str)]) -> Vec<u8> {
        let mut out = Vec::new();
        for (k, v) in fields {
            out.extend(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n").as_bytes());
        }
        out.extend(
            format!("--{boundary}\r\nContent-Disposition: form-data; name=\"screenshot\"; filename=\"a.png\"\r\nContent-Type: image/png\r\n\r\n\x01\x02\r\n")
                .as_bytes(),
        );
        out.extend(format!("--{boundary}--\r\n").as_bytes());
        out
    }

    fn fields() -> Vec<(&'static str, &'static str)> {
        vec![("hostId", "host77"), ("distribution", "Debian 12"), ("hostname", "my-free"), ("acceptUse", "yes")]
    }

    fn parse(fields: &[(&str, &str)]) -> std::result::Result<RequestInput, Refusal> {
        parse_request(&parse_multipart(&body("b", fields), "b").unwrap())
    }

    #[test]
    fn multipart_bodies_parse() {
        assert_eq!(boundary_of("multipart/form-data; boundary=----abc").as_deref(), Some("----abc"));
        assert_eq!(boundary_of("multipart/form-data; boundary=\"x y\"").as_deref(), Some("x y"));
        assert_eq!(boundary_of("application/json"), None);
        let data = body("----abc", &fields());
        let parts = parse_multipart(&data, "----abc").unwrap();
        assert_eq!(parts.len(), 5);
        assert_eq!(parts[4].filename.as_deref(), Some("a.png"));
        assert_eq!(parse_request(&parts).unwrap().host_id.as_deref(), Some("host77"));
        assert!(parse_multipart(b"garbage", "----abc").is_none());
        assert!(parse_multipart(&data[..data.len() - 10], "----abc").is_none());
    }

    #[test]
    fn fields_of_older_pages_are_ignored() {
        let mut old = fields();
        old.extend([("shareNote", "WhatsApp group"), ("country", "not a country"), ("shareUrl", "https://example.com"), ("confirm", "true")]);
        assert_eq!(parse(&old).unwrap(), parse(&fields()).unwrap());
    }

    #[test]
    fn heard_from_is_optional_trimmed_and_capped() {
        let with = |v: &str| {
            let mut f = fields();
            f.push(("heardFrom", v));
            parse(&f).unwrap().heard_from
        };
        assert_eq!(parse(&fields()).unwrap().heard_from, None);
        assert_eq!(with("  A YouTube video ").as_deref(), Some("A YouTube video"));
        assert_eq!(with(&"x".repeat(400)).map(|h| h.chars().count()), Some(300));
    }

    #[test]
    fn request_fields_are_validated() {
        let with = |k: &str, v: &str| {
            let mut f: Vec<(&str, &str)> = fields().into_iter().filter(|(n, _)| *n != k).collect();
            f.push((k, v));
            parse(&f)
        };
        assert_eq!(with("hostId", "").unwrap().host_id, None);
        assert!(with("distribution", "Windows").is_err());
        assert!(with("acceptUse", "no").is_err());
        assert!(with("hostname", "Bad Name").is_err());
        assert!(with("hostname", "'; rm -rf /").is_err());
        assert!(with("sshPublicKey", "ssh-ed25519 AAAA\nsecond").is_err());
        assert!(with("sshPublicKey", "").unwrap().ssh_public_key.is_none());
    }

    #[test]
    fn eligibility_order_closed_then_pending_then_rate_limit() {
        assert_eq!(request_refusal(true, true, 9.0).unwrap().1, "free_vps_closed");
        assert_eq!(request_refusal(false, true, 0.0).unwrap().1, "free_vps_request_pending");
        assert_eq!(request_refusal(false, false, 3.0).unwrap(), (429, "free_vps_rate_limited", "Too many Free VPS requests today. Try again tomorrow.".into()));
        assert!(request_refusal(false, false, 2.0).is_none());
    }

    #[test]
    fn the_closed_switch_reads_its_setting() {
        for open in [None, Some(""), Some("0"), Some("false"), Some(" False ")] {
            assert!(!closed_value(open), "{open:?}");
        }
        for shut in [Some("1"), Some("true"), Some("yes")] {
            assert!(closed_value(shut), "{shut:?}");
        }
    }

    #[test]
    fn waitlist_locale_is_a_short_tag() {
        assert_eq!(clean_locale(Some("zh-Hans")), "zh-Hans");
        assert_eq!(clean_locale(Some("zh-Hant")), "zh-Hant");
        assert_eq!(clean_locale(Some("fr")), "fr");
        for bad in [None, Some(""), Some("x"), Some("way-too-long-tag"), Some("fr'--")] {
            assert_eq!(clean_locale(bad), "en", "{bad:?}");
        }
    }

    #[test]
    fn the_free_checks_match_the_order_path() {
        // Same SQL as place_order's free checks, so a request is eligible exactly when an order was.
        let orders = include_str!("routes/orders.rs");
        let me = include_str!("free_vps.rs");
        for needle in [
            "where o.user_id=$1 and coalesce(i.plan_code,o.plan_code)='free' and o.status not in ('refunded','cancelled','failed')",
            "select count(*)::text as count from public.yts_instances where plan_code='free' and status <> 'deleted'",
            r#"crate::config::env("YTS_FREE_VPS_MAX")"#,
        ] {
            assert!(me.contains(needle), "free_vps.rs: {needle}");
            assert!(orders.contains(needle), "orders.rs: {needle}");
        }
    }

    #[test]
    fn approval_is_idempotent_and_uses_the_chosen_host() {
        let me = include_str!("free_vps.rs");
        let worker = &me[me.find("async fn approve_next").unwrap()..me.find("async fn queue_rejection_emails").unwrap()];
        // One row at a time, locked, only while it has no order; the order key is the request id.
        assert!(worker.contains("where r.status='approved' and r.order_id is null"));
        assert!(worker.contains("for update of r skip locked limit 1"));
        assert!(worker.contains("idempotency_key: str_of(row, \"id\").to_string()"));
        assert!(worker.contains("place_order(state, client, str_of(row, \"userId\"), str_of(row, \"email\"), &input, None, host_id)"));
        assert!(worker.contains("where id=$3 and status='approved' and order_id is null"));
        assert!(me.contains("event_key: &format!(\"free-vps-approved:{id}\")"));
    }

    #[test]
    fn refusal_reasons_are_customer_friendly() {
        let full = crate::capacity::capacity_error("x", "HOST_FULL");
        assert!(approval_refusal_reason(&full).contains("full"));
        assert!(approval_refusal_reason(&Error::msg("FREE_VPS_ALREADY_USED")).contains("already have"));
        assert!(!approval_refusal_reason(&Error::msg("database: connection reset")).contains("database"));
    }

    #[test]
    fn our_own_refusal_reasons_are_translated_in_emails() {
        use crate::mail_texts::Lang;
        let full = crate::capacity::capacity_error("x", "HOST_FULL");
        let codes = ["FREE_VPS_ALREADY_USED", "FREE_VPS_SOLD_OUT", "HOST_UNAVAILABLE", "PLAN_NOT_FOUND", "anything else"];
        for error in std::iter::once(full).chain(codes.map(Error::msg)) {
            let reason = approval_refusal_reason(&error);
            assert_eq!(Lang::En.reason(&reason), reason);
            for lang in [Lang::ZhHans, Lang::ZhHant] {
                assert_ne!(lang.reason(&reason), reason, "{lang:?}: {reason}");
            }
        }
    }
}
