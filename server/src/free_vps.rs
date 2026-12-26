//! Free VPS on manual approval (#6): requests, the customer's view of them, and the approval worker that turns an approved request into a free order.
//!
//! - `POST /api/free-vps/requests` (multipart): eligibility checks, five share screenshots to the
//!   private Supabase Storage bucket `free-vps-proofs`, a `pending` row. Nothing is provisioned.
//! - While requests are closed, only an account with an open invitation (`product_waitlist`, set by
//!   the admin console for 7 days) can send one. It also passes the total limit.
//! - The admin console only changes the row (approved / rejected) and deletes the screenshots.
//! - The worker (jobs loop) picks approved rows without an order, re-checks one per account and
//!   YTS_FREE_VPS_MAX, places the free order on the chosen host through `routes::orders`, and
//!   queues its provisioning. When the server cannot be created (location full, app domain not
//!   ready, ...) the row goes back to pending with a message for the admin: the customer did
//!   nothing wrong and their invitation is already used. Only an account that already has a Free
//!   VPS is rejected.
//! - Emails (received / approved / rejected) go through the outbox, one per request and kind
//!   (event keys `free-vps-received:{id}`, `free-vps-approved:{id}`, `free-vps-rejected:{id}`).

use std::sync::LazyLock;
use std::time::Duration;

use serde_json::{Value, json};

use crate::db::Db;
use crate::domain_proxy::RateLimiter;
use crate::email_outbox::{LifecycleEmail, queue_lifecycle_email};
use crate::error::{Error, Result};
use crate::instance_apps::{check_app_eligibility, prepare_own_app_domain};
use crate::params;
use crate::state::AppState;
use crate::util::{js_slice, str_of};

/// The link the customer shares (the column is required).
const SHARE_URL: &str = "https://kmerhosting.com/vps-hosting";
pub const BUCKET: &str = "free-vps-proofs";
pub const MAX_SCREENSHOT_BYTES: usize = 5 * 1024 * 1024;
/// Multipart names of the share screenshots, all required.
pub const SCREENSHOT_FIELDS: [&str; 5] = ["screenshot", "screenshot2", "screenshot3", "screenshot4", "screenshot5"];
/// Request bodies of the upload route (nginx allows the same: client_max_body_size 18m).
pub const BODY_LIMIT: usize = 18 * 1024 * 1024;
/// The size of a Free VPS, for the apps that fit on it (the "free" plan is not in the catalog).
pub const FREE_RAM_MB: f64 = 256.0;
pub const FREE_DISK_GB: f64 = 3.0;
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
    /// Optional answer to "How did you hear about KmerHosting?" (300 characters at most).
    pub heard_from: Option<String>,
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

fn text_field(parts: &[Part], name: &str) -> Option<String> {
    parts.iter().find(|p| p.name == name && p.filename.is_none()).and_then(|p| String::from_utf8(p.data.clone()).ok()).map(|s| s.trim().to_string())
}

/// Checks the fields of the server. Unknown fields are ignored; the app and the screenshots have
/// their own checks (parse_app, parse_screenshots), made once the account may send a request.
pub fn parse_request(parts: &[Part]) -> std::result::Result<RequestInput, Refusal> {
    let text = |name: &str| text_field(parts, name);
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

/// The app and its domain (`appSlug`, `appDomain`): both or neither, and the app must fit on a Free
/// VPS with this system. The domain itself is checked later (DNS).
pub fn parse_app(parts: &[Part], distribution: &str) -> std::result::Result<Option<(String, String)>, Refusal> {
    let slug = text_field(parts, "appSlug").filter(|a| !a.is_empty() && a != "none");
    let domain = text_field(parts, "appDomain").filter(|d| !d.is_empty());
    let Some(slug) = slug else {
        return match domain {
            None => Ok(None),
            Some(_) => Err(refuse(400, "invalid_request", "Choose an app before entering its domain")),
        };
    };
    if let Err(message) = check_app_eligibility(&slug, distribution, FREE_RAM_MB, FREE_DISK_GB, None) {
        return Err(refuse(400, "app_not_available", &message));
    }
    let Some(domain) = domain else {
        return Err(refuse(400, "app_domain_required", crate::instance_domains::OWN_DOMAIN_REQUIRED));
    };
    if domain.len() > 253 {
        return Err(refuse(400, "app_domain_not_ready", "Invalid domain"));
    }
    Ok(Some((slug, domain)))
}

/// The five share screenshots: all there, real images of 5 MB at most, all different.
pub fn parse_screenshots(parts: Vec<Part>) -> std::result::Result<Vec<Proof>, Refusal> {
    let files: Vec<Part> = parts.into_iter().filter(|p| p.filename.is_some() && !p.data.is_empty()).collect();
    if files.len() != SCREENSHOT_FIELDS.len() || SCREENSHOT_FIELDS.iter().any(|name| !files.iter().any(|f| f.name == *name)) {
        return Err(refuse(400, "screenshots_required", "Add the 5 screenshots of your shares."));
    }
    let mut screenshots: Vec<Proof> = Vec::with_capacity(files.len());
    for file in files {
        if file.data.len() > MAX_SCREENSHOT_BYTES {
            return Err(refuse(400, "screenshot_invalid", "A screenshot is larger than 5 MB."));
        }
        let Some((extension, mime)) = image_kind(&file.data) else {
            return Err(refuse(400, "screenshot_invalid", "The screenshots must be PNG, JPEG or WebP images."));
        };
        if screenshots.iter().any(|other| other.data == file.data) {
            return Err(refuse(400, "screenshots_identical", "Each screenshot must show a different share."));
        }
        screenshots.push(Proof { data: file.data, extension, mime });
    }
    Ok(screenshots)
}

// ---- Storage ----

/// Supabase Storage endpoint and service key (YTS_SUPABASE_URL, YTS_SUPABASE_SERVICE_KEY).
fn storage_credentials() -> Option<(String, String)> {
    let url = crate::config::env("YTS_SUPABASE_URL").unwrap_or_else(|| crate::config::DEFAULT_CENTRAL_BASE.trim_end_matches("/functions/v1").to_string());
    let key = crate::config::env("YTS_SUPABASE_SERVICE_KEY")?;
    Some((url.trim_end_matches('/').to_string(), key))
}

/// Uploads a screenshot to the private bucket (never public: admins read it through signed URLs).
async fn upload_screenshot(state: &AppState, path: &str, proof: Proof) -> Result<()> {
    let (url, key) = storage_credentials().ok_or_else(|| Error::msg("YTS_SUPABASE_SERVICE_KEY is not set"))?;
    let response = state
        .http
        .post(format!("{url}/storage/v1/object/{BUCKET}/{path}"))
        .timeout(Duration::from_secs(60))
        .bearer_auth(&key)
        .header("apikey", &key)
        .header("content-type", proof.mime)
        .header("x-upsert", "false")
        .body(proof.data)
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

/// true when the file is gone.
async fn delete_screenshot(state: &AppState, path: &str) -> bool {
    let Some((url, key)) = storage_credentials() else { return false };
    let request =
        state.http.delete(format!("{url}/storage/v1/object/{BUCKET}/{path}")).timeout(Duration::from_secs(15)).bearer_auth(&key).header("apikey", &key);
    match request.send().await {
        Ok(response) if response.status().is_success() || response.status().as_u16() == 404 => true,
        Ok(response) => {
            tracing::warn!("Screenshot not deleted ({})", response.status().as_u16());
            false
        }
        Err(e) => {
            tracing::warn!("Screenshot not deleted: {e}");
            false
        }
    }
}

/// Deletes the files; true when all of them are gone.
async fn delete_screenshots(state: &AppState, paths: &[String]) -> bool {
    futures_util::future::join_all(paths.iter().map(|p| delete_screenshot(state, p))).await.into_iter().all(|gone| gone)
}

// ---- Invitation ----

/// The invitation of an account, from its row on the waitlist. The admin console writes it.
#[derive(Debug, Clone, PartialEq)]
pub enum Invitation {
    None,
    /// Until this ISO date.
    Open(String),
    Expired,
    /// A request sent with it was approved.
    Used,
}

fn invitation_of(row: Option<&Value>) -> Invitation {
    let Some(row) = row else { return Invitation::None };
    match str_of(row, "state") {
        "used" => Invitation::Used,
        "open" => Invitation::Open(str_of(row, "expiresAt").to_string()),
        _ => Invitation::Expired,
    }
}

const INVITATION_SQL: &str = r#"select q.* from (
       select invite_expires_at as "expiresAt",
              case when invite_used_at is not null then 'used' when invite_expires_at > now() then 'open' else 'expired' end as state
         from public.product_waitlist where lower(email)=lower($1) and product=$2 and invited_at is not null) q
      order by (q.state='open') desc, q."expiresAt" desc nulls last limit 1"#;

/// The open invitation of an account, as the end date, or None.
pub async fn open_invitation(state: &AppState, email: &str) -> Result<Option<String>> {
    let rows = state.db.query(INVITATION_SQL, params![email, WAITLIST_PRODUCT]).await?;
    Ok(match invitation_of(rows.first()) {
        Invitation::Open(until) => Some(until),
        _ => None,
    })
}

// ---- Eligibility ----

/// What decides whether an account can send a request now.
#[derive(Debug, Clone, PartialEq)]
pub struct Standing {
    pub closed: bool,
    pub invitation: Invitation,
    /// A request is waiting, or approved and not yet turned into an order.
    pub pending: bool,
    /// Requests of the last 24 hours.
    pub requests_today: f64,
    pub has_vps: bool,
    /// YTS_FREE_VPS_MAX is reached.
    pub sold_out: bool,
}

/// Whether the account has a Free VPS: a stopped one counts until it is deleted.
async fn has_free_vps(client: &Db, user_id: &str) -> Result<bool> {
    let existing = client
        .query(
            "select 1 from public.yts_orders o left join public.yts_instances i on i.order_id=o.id
         where o.user_id=$1 and coalesce(i.plan_code,o.plan_code)='free' and o.status not in ('refunded','cancelled','failed')
           and coalesce(i.status,'') <> 'deleted' limit 1",
            params![user_id],
        )
        .await?;
    Ok(existing.first().is_some())
}

/// Reads the standing of an account: its requests, its invitation, and the free checks of the order
/// path (one Free VPS per account, a stopped one counts until deleted, and YTS_FREE_VPS_MAX in total).
async fn standing(client: &Db, who: &Requester) -> Result<Standing> {
    let invitation = client.query(INVITATION_SQL, params![&who.email, WAITLIST_PRODUCT]).await?;
    let counts = client
        .query(
            "select count(*) filter (where created_at > now() - interval '24 hours')::text as today,
                    count(*) filter (where status='pending' or (status='approved' and order_id is null))::text as pending
               from public.lxc_free_vps_requests where user_id=$1",
            params![&who.user_id],
        )
        .await?;
    let counts = counts.first().cloned().unwrap_or(Value::Null);
    let has_vps = has_free_vps(client, &who.user_id).await?;
    let max = crate::config::env("YTS_FREE_VPS_MAX").map(|v| crate::zod::js_number(&Value::String(v))).unwrap_or(100.0);
    let count = client.query("select count(*)::text as count from public.yts_instances where plan_code='free' and status <> 'deleted'", params![]).await?;
    let used = count.first().map(|r| crate::zod::js_number(r.get("count").unwrap_or(&Value::Null))).unwrap_or(0.0);
    Ok(Standing {
        closed: closed(),
        invitation: invitation_of(invitation.first()),
        pending: crate::util::num_of(&counts, "pending") > 0.0,
        requests_today: crate::util::num_of(&counts, "today"),
        has_vps,
        sold_out: used >= max,
    })
}

/// New requests are refused while YTS_FREE_VPS_CLOSED is set (any value but 0 or false) or the
/// catalog says out of stock. Requests already approved still get their server.
pub fn closed() -> bool {
    crate::catalog::catalog().free_vps.out_of_stock || closed_value(crate::config::env("YTS_FREE_VPS_CLOSED").as_deref())
}

fn closed_value(value: Option<&str>) -> bool {
    !matches!(value.unwrap_or("").trim().to_ascii_lowercase().as_str(), "" | "0" | "false")
}

/// Everything checked before a request is accepted, in order. An open invitation passes the closed
/// switch and the total limit, nothing else.
pub fn request_refusal(s: &Standing) -> Option<Refusal> {
    let invited = matches!(s.invitation, Invitation::Open(_));
    if s.closed && s.invitation == Invitation::None {
        return Some(refuse(409, "free_vps_closed", "The Free VPS is closed right now. Try again later."));
    }
    if s.pending {
        return Some(refuse(409, "free_vps_request_pending", "Your Free VPS request is already in preparation."));
    }
    if s.requests_today >= MAX_REQUESTS_PER_DAY {
        return Some(refuse(429, "free_vps_rate_limited", "Too many Free VPS requests today. Try again tomorrow."));
    }
    if s.has_vps {
        return Some(refuse(
            409,
            "free_vps_already_used",
            "You already have a Free VPS. One per account at a time: a new one can be created once the current one is deleted (30 days after it becomes inactive, or when you delete it).",
        ));
    }
    if s.closed && s.invitation == Invitation::Expired {
        return Some(refuse(409, "invitation_expired", "Your Free VPS invitation has expired. You are still on the waitlist."));
    }
    if s.closed && !invited {
        return Some(refuse(409, "invitation_required", "Your Free VPS invitation was already used. You need a new one to send a request."));
    }
    if s.sold_out && !invited {
        return Some(refuse(409, "free_vps_sold_out", "The Free VPS is out of stock right now. Try again later."));
    }
    None
}

// ---- Customer API ----

const REQUEST_COLUMNS: &str = r#"r.id,r.status,r.host_id as "hostId",r.distribution,r.hostname,r.app_slug as "appSlug",r.app_domain as "appDomain",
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

#[derive(Debug, Clone)]
pub struct Requester {
    pub user_id: String,
    pub email: String,
    pub ip: Option<String>,
    pub country: Option<String>,
}

/// Creates a pending request: 201 `{ request }`, or a refusal. Everything is checked before the
/// first upload; when an upload or the insert fails, no screenshot is left behind.
pub async fn create_request(state: &AppState, who: &Requester, parts: Vec<Part>) -> Result<std::result::Result<Value, Refusal>> {
    let input = match parse_request(&parts) {
        Ok(input) => input,
        Err(refusal) => return Ok(Err(refusal)),
    };
    if IP_LIMITER.limited(who.ip.as_deref().unwrap_or("unknown")) {
        return Ok(Err(refuse(429, "free_vps_rate_limited", "Too many Free VPS requests from this network. Try again later.")));
    }
    let client = state.db.connect_client().await?;
    let refusal = request_refusal(&standing(&client, who).await?);
    drop(client);
    if let Some(refusal) = refusal {
        return Ok(Err(refusal));
    }
    let host_id = match input.host_id.clone() {
        Some(id) => id,
        None => crate::hosts::default_host(&state.db).await?.id.clone(),
    };
    if crate::hosts::orderable(&state.db, &host_id).await?.is_none() {
        return Ok(Err(refuse(400, "host_unavailable", "This server location is not available. Choose another one.")));
    }
    let app = match parse_app(&parts, &input.distribution) {
        Ok(app) => app,
        Err(refusal) => return Ok(Err(refusal)),
    };
    let screenshots = match parse_screenshots(parts) {
        Ok(screenshots) => screenshots,
        Err(refusal) => return Ok(Err(refusal)),
    };
    // Last, because it asks the DNS servers.
    let (app_slug, app_domain) = match app {
        None => (None, None),
        Some((slug, raw)) => {
            let Some(public_ipv4) = crate::capacity::host_public_ipv4(state, &host_id).await.ok().flatten() else {
                return Ok(Err(refuse(503, "host_unavailable", "The platform public IPv4 is unavailable")));
            };
            match prepare_own_app_domain(state, &raw, &public_ipv4, None).await {
                Ok(domain) => (Some(slug), Some(domain)),
                Err(e) if e.is("DatabaseError") => return Err(e),
                Err(e) => return Ok(Err(refuse(400, "app_domain_not_ready", if e.message.is_empty() { "Invalid domain" } else { &e.message }))),
            }
        }
    };

    let id = uuid::Uuid::new_v4().to_string();
    let paths: Vec<String> = screenshots.iter().enumerate().map(|(i, p)| format!("{}/{id}/{}.{}", who.user_id, i + 1, p.extension)).collect();
    let uploads = paths.iter().zip(screenshots).map(|(path, proof)| upload_screenshot(state, path, proof));
    let failed = futures_util::future::join_all(uploads).await.into_iter().find_map(Result::err);
    if let Some(e) = failed {
        tracing::error!("Free VPS request refused: {e}");
        // All five: an upload that timed out may still have been saved.
        delete_screenshots(state, &paths).await;
        return Ok(Err(refuse(503, "screenshot_upload_failed", "The screenshots could not be saved. Try again in a few minutes.")));
    }
    match insert_request(state, who, &id, &host_id, &input, (app_slug, app_domain), &paths).await {
        Ok(None) => Ok(Ok(latest_request(state, &who.user_id).await?.unwrap_or(Value::Null))),
        Ok(Some(refusal)) => {
            delete_screenshots(state, &paths).await;
            Ok(Err(refusal))
        }
        Err(e) => {
            delete_screenshots(state, &paths).await;
            Err(e)
        }
    }
}

/// Saves the request and its email. The account is checked again under the lock of the order path,
/// so two requests sent at the same moment leave one.
async fn insert_request(
    state: &AppState,
    who: &Requester,
    id: &str,
    host_id: &str,
    input: &RequestInput,
    (app_slug, app_domain): (Option<String>, Option<String>),
    paths: &[String],
) -> Result<Option<Refusal>> {
    let client = state.db.connect_client().await?;
    client.begin().await?;
    let inserted: Result<Option<Refusal>> = async {
        client.query("select pg_advisory_xact_lock(hashtext($1))", params![format!("yts-free-vps:{}", who.user_id)]).await?;
        if let Some(refusal) = request_refusal(&standing(&client, who).await?) {
            return Ok(Some(refusal));
        }
        client
            .query(
                "insert into public.lxc_free_vps_requests
                   (id,user_id,host_id,distribution,hostname,ssh_public_key,share_url,request_ip,request_country,heard_from,
                    app_slug,app_domain,share_count,screenshot_path,screenshot_path_2,screenshot_path_3,screenshot_path_4,screenshot_path_5)
                 values ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18)",
                params![
                    id,
                    &who.user_id,
                    host_id,
                    &input.distribution,
                    &input.hostname,
                    input.ssh_public_key.clone(),
                    SHARE_URL,
                    who.ip.clone(),
                    who.country.clone(),
                    input.heard_from.clone(),
                    app_slug,
                    app_domain,
                    paths.len(),
                    paths.first().cloned(),
                    paths.get(1).cloned(),
                    paths.get(2).cloned(),
                    paths.get(3).cloned(),
                    paths.get(4).cloned()
                ],
            )
            .await?;
        queue_lifecycle_email(
            &client,
            &LifecycleEmail {
                user_id: &who.user_id,
                instance_id: None,
                event_key: &format!("free-vps-received:{id}"),
                template: "free-vps-received",
                subject: "Free VPS request received",
                payload: json!({ "hostname": input.hostname }),
            },
        )
        .await?;
        client.commit().await?;
        Ok(None)
    }
    .await;
    match inserted {
        Ok(None) => Ok(None),
        Ok(refusal) => {
            client.rollback().await;
            Ok(refusal)
        }
        Err(e) => {
            client.rollback().await;
            if e.code() == "23505" {
                return Ok(Some(refuse(409, "free_vps_request_pending", "Your Free VPS request is already in preparation.")));
            }
            Err(e)
        }
    }
}

// ---- Waitlist ----

const WAITLIST_PRODUCT: &str = "free-vps";

/// Adds the account's email to the Free VPS waitlist. Joining twice keeps one row. false when the
/// account already has a Free VPS: it cannot wait for another one.
pub async fn join_waitlist(state: &AppState, user_id: &str, email: &str, locale: &str) -> Result<bool> {
    if has_free_vps(&state.db.connect_client().await?, user_id).await? {
        return Ok(false);
    }
    state
        .db
        .query(
            "insert into public.product_waitlist (email,product,locale) values (lower($1),$2,$3) on conflict do nothing",
            params![email, WAITLIST_PRODUCT, locale],
        )
        .await?;
    Ok(true)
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

/// Trims the customer's optional cancel reason and caps it at 500 characters; None when empty.
pub fn clean_cancel_reason(raw: Option<&str>) -> Option<String> {
    let text = raw.unwrap_or("").trim();
    if text.is_empty() {
        return None;
    }
    Some(text.chars().take(500).collect::<String>().trim_end().to_string())
}

/// Cancels the user's own pending request. false when there is none with this id. An open invitation
/// stays open. The screenshots are deleted; their paths stay on the row when that fails, for the
/// daily cleanup.
pub async fn cancel_request(state: &AppState, user_id: &str, id: &str, reason: Option<String>) -> Result<bool> {
    if !crate::zod::is_uuid(id) {
        return Ok(false);
    }
    let updated = state
        .db
        .query(
            "update public.lxc_free_vps_requests set status='cancelled',cancel_reason=$3,updated_at=now()
              where id=$1 and user_id=$2 and status='pending'
          returning screenshot_path as p1,screenshot_path_2 as p2,screenshot_path_3 as p3,screenshot_path_4 as p4,screenshot_path_5 as p5",
            params![id, user_id, reason],
        )
        .await?;
    let Some(row) = updated.first() else { return Ok(false) };
    let paths: Vec<String> = ["p1", "p2", "p3", "p4", "p5"].iter().map(|k| str_of(row, k).to_string()).filter(|p| !p.is_empty()).collect();
    if !paths.is_empty() && delete_screenshots(state, &paths).await {
        let cleared = state
            .db
            .query(
                "update public.lxc_free_vps_requests set screenshot_path=null,screenshot_path_2=null,screenshot_path_3=null,screenshot_path_4=null,screenshot_path_5=null
                  where id=$1 and user_id=$2 and status='cancelled'",
                params![id, user_id],
            )
            .await;
        if let Err(e) = cleared {
            tracing::warn!("Free VPS request {id} cancelled, its deleted screenshots are still listed: {e}");
        }
    }
    Ok(true)
}

// ---- Approval worker ----

fn is_missing_table(e: &Error) -> bool {
    e.code() == "42P01" || e.code() == "42703"
}

/// What the customer reads when an approved request is rejected by the worker.
const ALREADY_USED_REASON: &str = "You already have a Free VPS. One per account at a time.";

/// What the admin reads on a request put back to pending (`provision_error`).
pub fn approval_problem(error: &Error) -> String {
    let why = match error.message.as_str() {
        _ if error.is("CapacityError") && error.code() == "NO_NETWORK_SLOT" => "The server location has no free network port or address.".to_string(),
        _ if error.is("CapacityError") => "The server location is full.".to_string(),
        "FREE_VPS_SOLD_OUT" => "The total number of Free VPS is reached (YTS_FREE_VPS_MAX).".to_string(),
        "HOST_UNAVAILABLE" => "The server location is disabled.".to_string(),
        "PLAN_NOT_FOUND" => "The Free VPS plan is not active.".to_string(),
        other if error.is(APP_NOT_READY) => other.to_string(),
        other => format!("Error: {}", js_slice(other, 500)),
    };
    format!("The server was not created and the request is pending again. {why} Approve it again once this is fixed.")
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
            r#"select r.id,r.user_id as "userId",r.host_id as "hostId",r.distribution,r.hostname,r.ssh_public_key as "sshPublicKey",u.email,
                      r.app_slug as "appSlug",r.app_domain as "appDomain",
                      exists (select 1 from public.product_waitlist w
                               where w.product='free-vps' and lower(w.email)=lower(u.email) and w.invited_at is not null) as invited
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
                // The account has its Free VPS: it leaves the waitlist.
                client
                    .query("delete from public.product_waitlist where product=$1 and lower(email)=lower($2)", params![WAITLIST_PRODUCT, str_of(&row, "email")])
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
            let updated = if e.message != "FREE_VPS_ALREADY_USED" {
                // Pending, so the worker leaves it alone until an admin approves it again.
                client
                    .query(
                        "update public.lxc_free_vps_requests
                            set status='pending',reviewed_by=null,reviewed_at=null,provision_error=$1,updated_at=now()
                          where id=$2 and status='approved' and order_id is null",
                        params![approval_problem(&e), &id],
                    )
                    .await
            } else {
                client
                    .query(
                        "update public.lxc_free_vps_requests
                            set status='rejected',reject_reason=$1,provision_error=$2,updated_at=now()
                          where id=$3 and status='approved' and order_id is null",
                        params![ALREADY_USED_REASON, js_slice(&e.message, 1000), &id],
                    )
                    .await
            };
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

/// The error kind of an approved request whose app cannot be installed as asked.
const APP_NOT_READY: &str = "AppNotReady";

/// The app and domain of an approved request, checked again: days can pass before the approval.
async fn approved_app(state: &AppState, row: &Value, host_id: &str) -> Result<(Option<String>, Option<String>)> {
    let slug = str_of(row, "appSlug");
    if slug.is_empty() {
        return Ok((None, None));
    }
    let not_ready = |why: &str| Error::coded(APP_NOT_READY, "app_not_ready", why);
    if let Err(message) = check_app_eligibility(slug, str_of(row, "distribution"), FREE_RAM_MB, FREE_DISK_GB, None) {
        return Err(not_ready(&format!("{message}.")));
    }
    let Some(public_ipv4) = crate::capacity::host_public_ipv4(state, host_id).await.ok().flatten() else {
        return Err(not_ready("The public IPv4 address of the server location is unavailable."));
    };
    match prepare_own_app_domain(state, str_of(row, "appDomain"), &public_ipv4, None).await {
        Ok(domain) => Ok((Some(slug.to_string()), Some(domain))),
        Err(e) if e.is("DatabaseError") => Err(not_ready("The app domain could not be checked.")),
        Err(e) => Err(not_ready(&format!("App domain: {}.", e.message.trim_end_matches('.')))),
    }
}

async fn place_free_order(state: &AppState, client: &Db, row: &Value) -> Result<String> {
    let host_id = str_of(row, "hostId");
    // A disabled host takes no new server, even an approved one (no silent move either).
    if !crate::hosts::get(&state.db, host_id).await.is_ok_and(|h| h.enabled) {
        return Err(Error::msg("HOST_UNAVAILABLE"));
    }
    let (app, app_domain) = approved_app(state, row, host_id).await?;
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
        app,
        app_domain: app_domain.clone(),
        host_id: Some(host_id.to_string()),
        approved_request: true,
        invited: row.get("invited").and_then(Value::as_bool).unwrap_or(false),
    };
    crate::routes::orders::place_order(state, client, str_of(row, "userId"), str_of(row, "email"), &input, app_domain.as_deref(), host_id).await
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

    /// PNG images that all differ.
    fn images(count: usize) -> Vec<Vec<u8>> {
        (0..count).map(|i| [PNG, &[i as u8]].concat()).collect()
    }

    /// A body with the given fields, and the images as screenshot, screenshot2, ...
    fn body_with(boundary: &str, fields: &[(&str, &str)], images: &[Vec<u8>]) -> Vec<u8> {
        let mut out = Vec::new();
        for (k, v) in fields {
            out.extend(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n").as_bytes());
        }
        for (name, data) in SCREENSHOT_FIELDS.iter().zip(images) {
            out.extend(
                format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"; filename=\"a.png\"\r\nContent-Type: image/png\r\n\r\n").as_bytes(),
            );
            out.extend(data);
            out.extend(b"\r\n");
        }
        out.extend(format!("--{boundary}--\r\n").as_bytes());
        out
    }

    fn body(boundary: &str, fields: &[(&str, &str)]) -> Vec<u8> {
        body_with(boundary, fields, &images(1))
    }

    fn screenshots(images: &[Vec<u8>]) -> std::result::Result<Vec<Proof>, Refusal> {
        parse_screenshots(parse_multipart(&body_with("b", &fields(), images), "b").unwrap())
    }

    fn app(distribution: &str, slug: &str, domain: &str) -> std::result::Result<Option<(String, String)>, Refusal> {
        parse_app(&parse_multipart(&body("b", &[("appSlug", slug), ("appDomain", domain)]), "b").unwrap(), distribution)
    }

    fn free_to_send() -> Standing {
        Standing { closed: false, invitation: Invitation::None, pending: false, requests_today: 0.0, has_vps: false, sold_out: false }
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

    fn code(s: Standing) -> Option<&'static str> {
        request_refusal(&s).map(|r| r.1)
    }

    fn open() -> Invitation {
        Invitation::Open("2027-01-02T00:00:00.000Z".into())
    }

    #[test]
    fn eligibility_order_closed_then_pending_then_rate_limit() {
        assert_eq!(
            code(Standing { closed: true, pending: true, requests_today: 9.0, has_vps: true, sold_out: true, ..free_to_send() }),
            Some("free_vps_closed")
        );
        assert_eq!(code(Standing { pending: true, ..free_to_send() }), Some("free_vps_request_pending"));
        assert_eq!(code(Standing { requests_today: 3.0, ..free_to_send() }), Some("free_vps_rate_limited"));
        assert_eq!(code(Standing { has_vps: true, sold_out: true, ..free_to_send() }), Some("free_vps_already_used"));
        assert_eq!(code(Standing { sold_out: true, ..free_to_send() }), Some("free_vps_sold_out"));
        assert_eq!(code(Standing { requests_today: 2.0, ..free_to_send() }), None);
    }

    #[test]
    fn an_open_invitation_passes_the_closed_switch_and_the_limit_only() {
        let invited = Standing { closed: true, sold_out: true, invitation: open(), ..free_to_send() };
        assert_eq!(code(invited.clone()), None);
        assert_eq!(code(Standing { pending: true, ..invited.clone() }), Some("free_vps_request_pending"));
        assert_eq!(code(Standing { requests_today: 3.0, ..invited.clone() }), Some("free_vps_rate_limited"));
        assert_eq!(code(Standing { has_vps: true, ..invited.clone() }), Some("free_vps_already_used"));
        assert_eq!(code(Standing { invitation: Invitation::None, ..invited.clone() }), Some("free_vps_closed"));
        assert_eq!(code(Standing { invitation: Invitation::Expired, ..invited.clone() }), Some("invitation_expired"));
        assert_eq!(code(Standing { invitation: Invitation::Used, ..invited.clone() }), Some("invitation_required"));
        // While requests are open to everybody, an old invitation changes nothing.
        assert_eq!(code(Standing { closed: false, sold_out: false, invitation: Invitation::Expired, ..invited }), None);
    }

    #[test]
    fn exactly_five_different_images_are_required() {
        let five = screenshots(&images(5)).unwrap();
        assert_eq!(five.iter().map(|p| (p.extension, p.mime)).collect::<Vec<_>>(), vec![("png", "image/png"); 5]);
        for count in [0, 1, 4] {
            assert_eq!(screenshots(&images(count)).unwrap_err().1, "screenshots_required", "{count}");
        }
        let mut empty = images(5);
        empty[2].clear();
        assert_eq!(screenshots(&empty).unwrap_err().1, "screenshots_required");
        for (a, b) in [(0, 1), (0, 4), (2, 3)] {
            let mut same = images(5);
            same[b] = same[a].clone();
            assert_eq!(screenshots(&same).unwrap_err().1, "screenshots_identical");
        }
        // A sixth file, or the same field twice.
        for name in ["screenshot6", "screenshot5"] {
            let mut parts = parse_multipart(&body_with("b", &fields(), &images(5)), "b").unwrap();
            parts.push(Part { name: name.into(), filename: Some("a.png".into()), content_type: None, data: images(7)[6].clone() });
            assert_eq!(parse_screenshots(parts).unwrap_err().1, "screenshots_required");
        }
    }

    #[test]
    fn screenshots_are_checked_by_their_bytes() {
        assert_eq!(image_kind(PNG).unwrap().0, "png");
        assert_eq!(image_kind(&[0xFF, 0xD8, 0xFF, 0xE0]).unwrap().1, "image/jpeg");
        assert_eq!(image_kind(b"RIFF\0\0\0\0WEBPVP8 ").unwrap().0, "webp");
        assert!(image_kind(b"GIF89a").is_none());
        assert!(image_kind(b"<svg onload=alert(1)>").is_none());
        // A script sent as a.png, and an image over 5 MB.
        let mut fake = images(5);
        fake[4] = b"#!/bin/sh\nrm -rf /".to_vec();
        assert_eq!(screenshots(&fake).unwrap_err().1, "screenshot_invalid");
        let mut big = images(5);
        big[0].resize(MAX_SCREENSHOT_BYTES + 1, 0);
        assert_eq!(screenshots(&big).unwrap_err().1, "screenshot_invalid");
    }

    #[test]
    fn only_apps_that_fit_a_free_vps_are_accepted() {
        assert_eq!(app("Debian 12", "", ""), Ok(None));
        assert_eq!(app("Debian 12", "none", ""), Ok(None));
        assert_eq!(app("Debian 12", "memos", "notes.example.com"), Ok(Some(("memos".into(), "notes.example.com".into()))));
        assert_eq!(app("Debian 12", "memos", "").unwrap_err().1, "app_domain_required");
        assert_eq!(app("Debian 12", "", "notes.example.com").unwrap_err().1, "invalid_request");
        for slug in ["wordpress", "nextcloud", "no-such-app"] {
            assert_eq!(app("Debian 12", slug, "notes.example.com").unwrap_err().1, "app_not_available", "{slug}");
        }
        // The system counts too.
        assert_eq!(app("Arch Linux", "memos", "notes.example.com").unwrap_err().1, "app_not_available");
        let fit: Vec<&str> = crate::catalog::catalog()
            .apps
            .iter()
            .filter(|a| check_app_eligibility(&a.slug, "Debian 12", FREE_RAM_MB, FREE_DISK_GB, None).is_ok())
            .map(|a| a.slug.as_str())
            .collect();
        assert_eq!(fit.len(), 6, "{fit:?}");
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
        assert!(worker.contains("place_order(state, client, str_of(row, \"userId\"), str_of(row, \"email\"), &input, app_domain.as_deref(), host_id)"));
        assert!(worker.contains("where id=$3 and status='approved' and order_id is null"));
        assert!(me.contains("event_key: &format!(\"free-vps-approved:{id}\")"));
        // The new owner leaves the waitlist, in the transaction that records the order.
        let order = worker.find("set order_id=$1").unwrap();
        let leave = worker.find("delete from public.product_waitlist where product=$1 and lower(email)=lower($2)").unwrap();
        assert!(order < leave && leave < worker.find("client.commit()").unwrap());
        // An app that is not ready puts the request back to pending.
        assert!(worker.contains("set status='pending',reviewed_by=null,reviewed_at=null,provision_error=$1"));
    }

    #[test]
    fn the_admin_reads_why_a_server_was_not_created() {
        let problem = |e: Error| approval_problem(&e);
        assert!(problem(crate::capacity::capacity_error("x", "HOST_FULL")).contains("location is full"));
        assert!(problem(crate::capacity::capacity_error("x", "NO_NETWORK_SLOT")).contains("network port"));
        assert!(problem(Error::coded(APP_NOT_READY, "app_not_ready", "App domain: no A record.")).contains("App domain: no A record."));
        assert!(problem(Error::msg("boom")).contains("Error: boom"));
    }

    #[test]
    fn our_own_refusal_reason_is_translated_in_emails() {
        use crate::mail_texts::Lang;
        assert_eq!(Lang::En.reason(ALREADY_USED_REASON), ALREADY_USED_REASON);
        for lang in [Lang::ZhHans, Lang::ZhHant] {
            assert_ne!(lang.reason(ALREADY_USED_REASON), ALREADY_USED_REASON, "{lang:?}");
        }
    }
}
