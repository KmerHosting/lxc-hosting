//! Free VPS on manual approval (#6): requests with optional share screenshots, the customer's view of
//! them, and the approval worker that turns an approved request into a free order.
//!
//! - `POST /api/free-vps/requests` (multipart): eligibility checks, any screenshots to the private
//!   Supabase Storage bucket `free-vps-proofs`, a `pending` row. Nothing is provisioned.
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

/// The English link customers share; any localized version (crate::share_locale) is accepted too.
pub const SHARE_URL: &str = "https://kmerhosting.com/services/lxc-vps-hosting";
pub const BUCKET: &str = "free-vps-proofs";
pub const MAX_SCREENSHOT_BYTES: usize = 5 * 1024 * 1024;
/// Request bodies of the upload route (three screenshots + fields + multipart overhead).
pub const BODY_LIMIT: usize = 16 * 1024 * 1024;
/// Multipart names of the share screenshots: sharing is optional, up to three.
pub const SCREENSHOT_FIELDS: [&str; 3] = ["screenshot", "screenshot2", "screenshot3"];
/// Attempts per user per rolling 24 hours (every request counts, cancelled or not).
pub const MAX_REQUESTS_PER_DAY: f64 = 3.0;
const MAX_NOTE: usize = 500;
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

/// The image type by its first bytes (never by the file name or the declared type).
pub fn image_kind(data: &[u8]) -> Option<(&'static str, &'static str)> {
    if data.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some(("png", "image/png"))
    } else if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(("jpg", "image/jpeg"))
    } else if data.len() >= 12 && &data[0..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        Some(("webp", "image/webp"))
    } else {
        None
    }
}

// ---- Request input ----

#[derive(Debug, Clone, PartialEq)]
pub struct RequestInput {
    pub host_id: Option<String>,
    pub distribution: String,
    pub hostname: String,
    pub ssh_public_key: Option<String>,
    pub share_note: Option<String>,
    /// Optional answer to "How did you hear about KmerHosting?" (300 characters at most).
    pub heard_from: Option<String>,
    /// The share screenshots, in order (none when the customer did not share).
    pub screenshots: Vec<Proof>,
    /// ISO 3166 alpha-2 code of the customer's country.
    pub country: Option<String>,
    /// The share link shown to the customer (English or a localized version of it).
    pub share_url: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Proof {
    pub data: Vec<u8>,
    pub extension: &'static str,
    pub mime: &'static str,
}

/// A refusal: status, code, message.
pub type Refusal = (u16, &'static str, String);

fn refuse(status: u16, code: &'static str, message: &str) -> Refusal {
    (status, code, message.to_string())
}

/// True when two of the screenshots are the same image.
fn screenshots_identical(screenshots: &[Proof]) -> bool {
    screenshots.iter().enumerate().any(|(i, a)| screenshots[..i].iter().any(|b| a.data == b.data))
}

/// An ISO 3166 alpha-2 code shape: two letters A-Z.
fn is_country_code(code: &str) -> bool {
    code.len() == 2 && code.bytes().all(|b| b.is_ascii_uppercase())
}

/// Checks the multipart fields of a request.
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
    let share_note = text("shareNote").filter(|n| !n.is_empty());
    if share_note.as_ref().is_some_and(|n| n.chars().count() > MAX_NOTE) {
        return Err(invalid("The note is too long (500 characters at most)."));
    }
    let heard_from = text("heardFrom").filter(|n| !n.is_empty()).map(|n| n.chars().take(MAX_HEARD_FROM).collect::<String>());
    let screenshot_invalid = |m: &str| refuse(400, "screenshot_invalid", m);
    let mut screenshots = Vec::new();
    for name in SCREENSHOT_FIELDS {
        let file = parts.iter().find(|p| p.name == name && p.filename.is_some());
        let Some(file) = file.filter(|f| !f.data.is_empty()) else {
            continue;
        };
        if file.data.len() > MAX_SCREENSHOT_BYTES {
            return Err(screenshot_invalid("A screenshot is larger than 5 MB."));
        }
        let Some((extension, mime)) = image_kind(&file.data) else {
            return Err(screenshot_invalid("The screenshots must be PNG, JPEG or WebP images."));
        };
        screenshots.push(Proof { data: file.data.clone(), extension, mime });
    }
    if screenshots_identical(&screenshots) {
        return Err(refuse(400, "screenshots_identical", "Each screenshot must show a different share."));
    }
    // Optional: the form no longer asks for it, but a sent value must be a country code.
    let country = text("country").map(|c| c.to_ascii_uppercase()).filter(|c| !c.is_empty());
    if country.as_deref().is_some_and(|c| !is_country_code(c)) {
        return Err(refuse(400, "country_invalid", "Choose your country from the list."));
    }
    let share_url = text("shareUrl").filter(|u| crate::share_locale::is_share_url(u)).unwrap_or_else(|| SHARE_URL.to_string());
    Ok(RequestInput { host_id, distribution, hostname, ssh_public_key, share_note, heard_from, screenshots, country, share_url })
}

// ---- Storage ----

/// Supabase Storage endpoint and service key (YTS_SUPABASE_URL, YTS_SUPABASE_SERVICE_KEY).
fn storage_credentials() -> Option<(String, String)> {
    let url = crate::config::env("YTS_SUPABASE_URL").unwrap_or_else(|| crate::config::DEFAULT_CENTRAL_BASE.trim_end_matches("/functions/v1").to_string());
    let key = crate::config::env("YTS_SUPABASE_SERVICE_KEY")?;
    Some((url.trim_end_matches('/').to_string(), key))
}

/// Uploads the screenshot to the private bucket (never public: admins read it through signed URLs).
async fn upload_screenshot(state: &AppState, path: &str, data: Vec<u8>, mime: &str) -> Result<()> {
    let (url, key) = storage_credentials().ok_or_else(|| Error::msg("STORAGE_NOT_CONFIGURED"))?;
    let response = state
        .http
        .post(format!("{url}/storage/v1/object/{BUCKET}/{path}"))
        .bearer_auth(&key)
        .header("apikey", &key)
        .header("content-type", mime)
        .header("x-upsert", "false")
        .body(data)
        .send()
        .await
        .map_err(|e| Error::msg(format!("Screenshot upload failed: {e}")))?;
    if !response.status().is_success() {
        let status = response.status().as_u16();
        let body = response.text().await.unwrap_or_default();
        return Err(Error::msg(format!("Screenshot upload failed ({status}): {}", js_slice(&body, 300))));
    }
    Ok(())
}

async fn delete_screenshot(state: &AppState, path: &str) {
    let Some((url, key)) = storage_credentials() else { return };
    let _ = state.http.delete(format!("{url}/storage/v1/object/{BUCKET}/{path}")).bearer_auth(&key).header("apikey", &key).send().await;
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
            "You already have a Free VPS. One per account at a time: a new one can be created once the current one is deleted (7 days after it stops, if it is not renewed).",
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

const REQUEST_COLUMNS: &str = r#"r.id,r.status,r.host_id as "hostId",r.distribution,r.hostname,r.share_note as "shareNote",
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
    if let Some(refusal) =
        request_refusal(crate::catalog::catalog().free_vps.out_of_stock, crate::util::num_of(&row, "pending") > 0.0, crate::util::num_of(&row, "today"))
    {
        return Ok(Err(refusal));
    }
    if let Some(refusal) = free_vps_refusal(&client, who.user_id).await? {
        return Ok(Err(refusal));
    }
    drop(client);
    let id = uuid::Uuid::new_v4().to_string();
    let paths: Vec<String> = input
        .screenshots
        .iter()
        .enumerate()
        .map(|(i, p)| if i == 0 { format!("{}/{id}.{}", who.user_id, p.extension) } else { format!("{}/{id}-{}.{}", who.user_id, i + 1, p.extension) })
        .collect();
    for (i, proof) in input.screenshots.iter().enumerate() {
        if let Err(e) = upload_screenshot(state, &paths[i], proof.data.clone(), proof.mime).await {
            if e.message == "STORAGE_NOT_CONFIGURED" {
                tracing::error!("Free VPS request refused: YTS_SUPABASE_SERVICE_KEY is not set");
            } else {
                tracing::error!("{e}");
            }
            for done in &paths[..i] {
                delete_screenshot(state, done).await;
            }
            return Ok(Err(refuse(503, "screenshot_upload_failed", "The screenshot could not be saved. Try again in a few minutes.")));
        }
    }
    let client = state.db.connect_client().await?;
    client.begin().await?;
    let inserted: Result<()> = async {
        client
            .query(
                "insert into public.lxc_free_vps_requests
                   (id,user_id,host_id,distribution,hostname,ssh_public_key,share_url,share_note,screenshot_path,screenshot_path_2,screenshot_path_3,user_country,request_ip,request_country,heard_from,share_count)
                 values ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16)",
                params![
                    &id,
                    who.user_id,
                    &host_id,
                    &input.distribution,
                    &input.hostname,
                    input.ssh_public_key.clone(),
                    &input.share_url,
                    input.share_note.clone(),
                    paths.first().cloned(),
                    paths.get(1).cloned(),
                    paths.get(2).cloned(),
                    input.country.clone(),
                    who.ip,
                    who.country,
                    input.heard_from.clone(),
                    paths.len() as i16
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
        for path in &paths {
            delete_screenshot(state, path).await;
        }
        if e.code() == "23505" {
            return Ok(Err(refuse(409, "free_vps_request_pending", "Your Free VPS request is already in preparation.")));
        }
        return Err(e);
    }
    Ok(Ok(latest_request(state, who.user_id).await?.unwrap_or(Value::Null)))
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

    const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13];

    const PNG2: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 14];

    const PNG3: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 15];

    /// A body with the given fields; `file` is sent as the first screenshot, PNG2 and PNG3 as the others.
    fn body(boundary: &str, fields: &[(&str, &str)], file: Option<(&str, &[u8])>) -> Vec<u8> {
        body_with(boundary, fields, file, Some(PNG2), Some(PNG3))
    }

    fn body_with(boundary: &str, fields: &[(&str, &str)], file: Option<(&str, &[u8])>, second: Option<&[u8]>, third: Option<&[u8]>) -> Vec<u8> {
        let mut out = Vec::new();
        for (k, v) in fields {
            out.extend(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n").as_bytes());
        }
        for (field, entry) in [("screenshot", file), ("screenshot2", second.map(|d| ("shot2.png", d))), ("screenshot3", third.map(|d| ("shot3.png", d)))] {
            if let Some((name, data)) = entry {
                out.extend(
                    format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{field}\"; filename=\"{name}\"\r\nContent-Type: image/png\r\n\r\n")
                        .as_bytes(),
                );
                out.extend(data);
                out.extend(b"\r\n");
            }
        }
        out.extend(format!("--{boundary}--\r\n").as_bytes());
        out
    }

    fn fields() -> Vec<(&'static str, &'static str)> {
        vec![
            ("hostId", "host77"),
            ("distribution", "Debian 12"),
            ("hostname", "my-free"),
            ("confirm", "true"),
            ("acceptUse", "yes"),
            ("shareNote", "WhatsApp group"),
            ("country", "cm"),
        ]
    }

    #[test]
    fn multipart_bodies_parse() {
        assert_eq!(boundary_of("multipart/form-data; boundary=----abc").as_deref(), Some("----abc"));
        assert_eq!(boundary_of("multipart/form-data; boundary=\"x y\"").as_deref(), Some("x y"));
        assert_eq!(boundary_of("application/json"), None);
        let data = body("----abc", &fields(), Some(("shot.png", PNG)));
        let parts = parse_multipart(&data, "----abc").unwrap();
        assert_eq!(parts.len(), 10);
        assert_eq!(parts[7].filename.as_deref(), Some("shot.png"));
        assert_eq!(parts[7].data, PNG);
        let input = parse_request(&parts).unwrap();
        assert_eq!(input.host_id.as_deref(), Some("host77"));
        assert_eq!(input.screenshots.iter().map(|p| (p.extension, p.mime)).collect::<Vec<_>>(), vec![("png", "image/png"); 3]);
        assert_eq!(input.screenshots[1].data, PNG2);
        assert_eq!(input.screenshots[2].data, PNG3);
        assert_eq!(input.country.as_deref(), Some("CM"));
        assert_eq!(input.share_note.as_deref(), Some("WhatsApp group"));
        assert!(parse_multipart(b"garbage", "----abc").is_none());
        assert!(parse_multipart(&data[..data.len() - 10], "----abc").is_none());
    }

    #[test]
    fn heard_from_is_optional_trimmed_and_capped() {
        let parse = |extra: Option<String>| {
            let mut f = fields();
            let owned;
            if let Some(v) = extra {
                owned = v;
                f.push(("heardFrom", owned.as_str()));
            }
            let data = body("----abc", &f, Some(("shot.png", PNG)));
            parse_request(&parse_multipart(&data, "----abc").unwrap()).unwrap()
        };
        assert_eq!(parse(None).heard_from, None);
        assert_eq!(parse(Some("  A YouTube video ".into())).heard_from.as_deref(), Some("A YouTube video"));
        assert_eq!(parse(Some("x".repeat(400))).heard_from.map(|h| h.chars().count()), Some(300));
    }

    #[test]
    fn screenshots_are_checked_by_their_bytes() {
        assert_eq!(image_kind(PNG).unwrap().0, "png");
        assert_eq!(image_kind(&[0xFF, 0xD8, 0xFF, 0xE0]).unwrap().1, "image/jpeg");
        assert_eq!(image_kind(b"RIFF\0\0\0\0WEBPVP8 ").unwrap().0, "webp");
        assert!(image_kind(b"GIF89a").is_none());
        assert!(image_kind(b"<svg onload=alert(1)>").is_none());
        // A text file named .png is refused.
        let data = body("b", &fields(), Some(("x.png", b"#!/bin/sh\nrm -rf /")));
        assert_eq!(parse_request(&parse_multipart(&data, "b").unwrap()).unwrap_err().1, "screenshot_invalid");
        // Sharing is optional: no file, or only some of them.
        for (a, b, c, count) in [(None, None, None, 0), (Some(PNG), None, None, 1), (Some(PNG), Some(PNG2), None, 2), (None, None, Some(PNG3), 1)] {
            let data = body_with("b", &fields(), a.map(|d| ("x.png", d)), b, c);
            assert_eq!(parse_request(&parse_multipart(&data, "b").unwrap()).unwrap().screenshots.len(), count);
        }
        // Too large.
        let mut big = PNG.to_vec();
        big.resize(MAX_SCREENSHOT_BYTES + 1, 0);
        let data = body("b", &fields(), Some(("x.png", &big)));
        assert_eq!(parse_request(&parse_multipart(&data, "b").unwrap()).unwrap_err().1, "screenshot_invalid");
        // The same image twice, in any pair.
        for (a, b, c) in [(PNG, PNG, PNG3), (PNG, PNG2, PNG), (PNG, PNG2, PNG2)] {
            let data = body_with("b", &fields(), Some(("x.png", a)), Some(b), Some(c));
            assert_eq!(parse_request(&parse_multipart(&data, "b").unwrap()).unwrap_err().1, "screenshots_identical");
        }
    }

    #[test]
    fn the_country_is_optional_but_checked() {
        let without: Vec<_> = fields().into_iter().filter(|(k, _)| *k != "country").collect();
        let data = body("b", &without, Some(("x.png", PNG)));
        assert_eq!(parse_request(&parse_multipart(&data, "b").unwrap()).unwrap().country, None);
        for bad in ["C", "CMR", "C1", "é"] {
            let mut f = without.clone();
            f.push(("country", bad));
            let data = body("b", &f, Some(("x.png", PNG)));
            assert_eq!(parse_request(&parse_multipart(&data, "b").unwrap()).unwrap_err().1, "country_invalid", "{bad}");
        }
    }

    #[test]
    fn request_fields_are_validated() {
        let with = |k: &str, v: &str| {
            let mut f: Vec<(&str, &str)> = fields().into_iter().filter(|(n, _)| *n != k).collect();
            f.push((k, v));
            let data = body("b", &f, Some(("x.png", PNG)));
            parse_request(&parse_multipart(&data, "b").unwrap())
        };
        assert!(with("confirm", "false").is_ok());
        assert_eq!(with("hostId", "").unwrap().host_id, None);
        assert!(with("distribution", "Windows").is_err());
        assert!(with("acceptUse", "no").is_err());
        assert!(with("hostname", "Bad Name").is_err());
        assert!(with("hostname", "'; rm -rf /").is_err());
        assert!(with("shareNote", &"x".repeat(501)).is_err());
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
}
