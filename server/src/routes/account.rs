//! Account routes: billing, documents, profile, language, promo codes, history, custom offers and
//! the sitemap (src/routes/api.{billing,billing.documents.$id.download,profile,profile.billing,
//! profile.language,promo,history,custom-offers.$id}.ts and sitemap[.]xml.ts).

use std::sync::LazyLock;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;
use serde_json::{Map, Value, json};

use crate::billing_pdf::render_billing_pdf;
use crate::billing_profile::{parse_billing_profile, save_billing_profile_tx};
use crate::catalog::{billing_total, js_round};
use crate::central_credit::get_central_credit_balance;
use crate::config::env;
use crate::db::P;
use crate::domain_proxy::RateLimiter;
use crate::http::{ApiResult, AppError, Req, error, json as respond, ok};
use crate::routes::orders::promo_error;
use crate::session::read_session;
use crate::state::AppState;
use crate::util::{js_string, num_of, str_of, truthy};
use crate::zod::{self, Check};
use crate::{auth, params, same_origin};

/// Promo code prices for visitors: 60 an hour per address.
static VISITOR_QUOTES: LazyLock<RateLimiter> = LazyLock::new(|| RateLimiter::new(60 * 60_000, 60, 3_000, 5_000));

pub const SITE_URL: &str = "https://lxc.kmerhosting.com";

pub async fn billing(State(state): State<AppState>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    let central = get_central_credit_balance(&state, &user.id).await?;
    let ledger = state.db.query(
        r#"select id, type, description, amount, balance_after as "balanceAfter", created_at as "createdAt"
             from public.yts_credit_ledger
             where user_id = $1
             order by created_at desc
             limit 50"#,
        params![&user.id],
    );
    let documents = state.db.query(
        r#"select id, kind, number, status, amount, currency, description, issued_at as "issuedAt"
             from public.yts_billing_documents
             where user_id = $1
             order by issued_at desc
             limit 50"#,
        params![&user.id],
    );
    let (ledger, documents) = tokio::join!(ledger, documents);
    let (ledger, documents) = (ledger?, documents?);
    // Compatibility cache only; all authorization and charging decisions use central credit.
    if let Err(e) = state.db.query("update public.yts_users set credit_balance=$1,updated_at=now() where id=$2", params![central.balance, &user.id]).await {
        tracing::error!("Unable to refresh local LXC credit mirror: {e}");
    }
    Ok(ok(json!({
        "balance": crate::util::num(central.balance),
        "centralBalanceUpdatedAt": central.updated_at,
        "ledger": ledger.rows,
        "documents": documents.rows,
    })))
}

/// `${number.replace(/[^a-zA-Z0-9-]/g, "-")}.pdf`
pub fn document_filename(number: &str) -> String {
    let safe: String = number.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '-' }).collect();
    format!("{safe}.pdf")
}

pub async fn document_download(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    let result = state
        .db
        .query(
            r#"select d.id, d.kind, d.number, d.status, d.amount::float8 as amount, d.currency,
                  d.description, d.issued_at as "issuedAt", d.order_id as "orderId",
                  d.payment_id as "paymentId",
                  coalesce(d.billing_snapshot->>'fullName',u.full_name,u.email) as "fullName",
                  coalesce(d.billing_snapshot->>'email',u.email) as email,
                  coalesce(d.billing_snapshot->>'country',u.country) as country,
                  d.billing_snapshot->>'addressLine1' as "addressLine1",
                  d.billing_snapshot->>'addressLine2' as "addressLine2",
                  d.billing_snapshot->>'city' as city,
                  d.billing_snapshot->>'postalCode' as "postalCode",
                  coalesce(i.hostname, o.hostname) as hostname,
                  p.name as "planName",
                  coalesce(i.distribution, o.distribution) as distribution,
                  coalesce(i.region, o.region) as region,
                  d.metadata->>'serverLocation' as "serverLocation",
                  coalesce(o.paid_at, o.created_at) as "purchasedAt",
                  i.renews_at as "renewsAt"
           from public.yts_billing_documents d
           join public.yts_users u on u.id=d.user_id
           left join public.yts_orders o on o.id=d.order_id
           left join public.yts_instances i on i.order_id=d.order_id
           left join public.yts_plans p on p.code=coalesce(i.plan_code, o.plan_code)
           where d.id=$1 and d.user_id=$2
           limit 1"#,
            params![&id, &user.id],
        )
        .await?;
    let Some(document) = result.into_first() else { return Ok(error(404, "Billing document not found")) };
    if str_of(&document, "status") != "paid" {
        return Ok(error(409, "Document is not available yet"));
    }
    let pdf = render_billing_pdf(&document);
    let filename = document_filename(str_of(&document, "number"));
    let length = pdf.len();
    let mut response = Response::new(Body::from(pdf));
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/pdf"));
    headers.insert(header::CONTENT_DISPOSITION, HeaderValue::from_str(&format!("attachment; filename=\"{filename}\"")).map_err(AppError::internal)?);
    headers.insert(header::CONTENT_LENGTH, HeaderValue::from(length));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-store"));
    Ok(response)
}

pub async fn profile(State(state): State<AppState>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    let account = state.db.query(
        r#"select id,email,role,full_name as "fullName",country,credit_balance as "creditBalance",created_at as "createdAt"
             from public.yts_users where id=$1"#,
        params![&user.id],
    );
    let billing = state.db.query(
        r#"select full_name as "fullName",address_line1 as "addressLine1",address_line2 as "addressLine2",city,
                    postal_code as "postalCode",country
             from public.yts_billing_profiles where user_id=$1"#,
        params![&user.id],
    );
    let (account, billing) = tokio::join!(account, billing);
    let account = account?.into_first();
    let billing = billing?.into_first();
    let mut body = Map::new();
    // `{ user: undefined }` drops the key in JSON.
    if let Some(account) = account {
        body.insert("user".into(), account);
    }
    body.insert("billingProfile".into(), billing.unwrap_or(Value::Null));
    Ok(ok(Value::Object(body)))
}

pub async fn profile_retired() -> Response {
    respond(
        410,
        json!({
            "error": "central_account_required",
            "message": "Profile and account identity are managed by the central KmerHosting account.",
            "dashboardUrl": "https://dash.kmerhosting.com/?view=account",
        }),
    )
}

/// `parsed.error.flatten().fieldErrors` of billingProfileSchema.
pub fn billing_field_errors(value: &Value) -> Value {
    let mut errors = Map::new();
    let Some(obj) = value.as_object() else { return json!({}) };
    let rules: [(&str, usize, usize, bool); 6] = [
        ("fullName", 2, 120, false),
        ("addressLine1", 3, 200, false),
        ("addressLine2", 0, 200, true),
        ("city", 2, 100, false),
        ("postalCode", 1, 30, false),
        ("country", 2, 80, false),
    ];
    for (field, min, max, optional) in rules {
        if optional && !obj.contains_key(field) {
            continue;
        }
        let check: Check<()> = (|| {
            let s = zod::string(obj.get(field))?.trim().to_string();
            if min > 0 {
                zod::min_len(&s, min)?;
            }
            zod::max_len(&s, max)
        })();
        if let Err(message) = check {
            errors.insert(field.into(), json!([message]));
        }
    }
    Value::Object(errors)
}

/// Updates the LXC billing address used on future invoices and receipts.
pub async fn profile_billing(State(state): State<AppState>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    let body = req.json_or_null();
    let parsed = match parse_billing_profile(&body) {
        Ok(p) => p,
        Err(_) => return Ok(respond(400, json!({ "error": "Check the billing address fields", "fields": billing_field_errors(&body) }))),
    };
    let changed = save_billing_profile_tx(&state.db, &user.id, &parsed, "profile").await?;
    Ok(ok(json!({ "changed": changed })))
}

const SUPPORTED_LOCALES: [&str; 26] = [
    "en", "fr", "es", "pt", "de", "zh-Hans", "zh-Hant", "ar", "hi", "bn", "id", "ja", "ru", "it", "ko", "tr", "vi", "ur", "nl", "pl", "fa", "ta", "te", "mr",
    "gu", "pa",
];

/// `String(body?.locale || "")`
fn locale_of(body: &Value) -> String {
    match body.get("locale") {
        Some(v) if truthy(v) => js_string(Some(v)),
        _ => String::new(),
    }
}

pub async fn language(State(state): State<AppState>, req: Req) -> ApiResult {
    let Some(session) = read_session(&state, &req) else { return Ok(error(401, "Authentication required")) };
    let body = req.json_or_null();
    // An administrator and a member choose for themselves: the owner's language stays.
    if session.impersonation.is_some() || session.member.is_some() {
        return Ok(ok(json!({ "locale": locale_of(&body), "synchronized": false })));
    }
    let locale = locale_of(&body).trim().to_string();
    if !SUPPORTED_LOCALES.contains(&locale.as_str()) {
        return Ok(error(400, "Unsupported language"));
    }
    // The central dashboard remains the source of truth; no preference is stored in the LXC product.
    let (Some(endpoint), Some(secret)) = (env("DASHBOARD_LANGUAGE_UPDATE_URL"), env("DASHBOARD_LANGUAGE_SYNC_SECRET")) else {
        return Ok(ok(json!({ "locale": locale, "synchronized": false })));
    };
    let response = state
        .http
        .post(endpoint)
        .header("Content-Type", "application/json")
        .header("x-kmerhosting-product-secret", secret)
        .body(json!({ "userId": session.id, "preferred_language": locale, "product": "lxc" }).to_string())
        .send()
        .await
        .map_err(AppError::internal)?;
    if !response.status().is_success() {
        return Ok(error(502, "Unable to synchronize language preference"));
    }
    Ok(ok(json!({ "locale": locale, "synchronized": true })))
}

pub async fn promo_grants(State(state): State<AppState>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    let grants = state
        .db
        .query(
            r#"select plan_code as "planCode", free_months as "freeMonths", claim_deadline as "claimDeadline",
                  campaign_title as "campaignTitle"
           from public.free_grants_for_user($1)
           where product='lxc' and not claimed and claim_deadline > now()"#,
            params![&user.id],
        )
        .await
        .map(|r| r.rows)
        .unwrap_or_default();
    Ok(ok(json!({ "freeGrants": grants })))
}

/// `quoteSchema`: plan enum, billingMonths 1/3/6/12, managed (default false), promoCode trim 1..40.
fn parse_quote(body: &Value) -> Check<(String, i64, bool, String)> {
    let obj = zod::object(body)?;
    let plan = zod::one_of(obj.get("plan"), &["t512", "t1g", "t2g", "t4g", "t8g", "t12g", "t16g"])?;
    let months = match obj.get("billingMonths").and_then(Value::as_f64) {
        Some(n) if [1.0, 3.0, 6.0, 12.0].contains(&n) => n as i64,
        _ => return Err("Invalid input".into()),
    };
    let managed = match obj.get("managed") {
        None => false,
        v => zod::boolean(v)?,
    };
    let code = zod::string(obj.get("promoCode"))?.trim().to_string();
    zod::min_len(&code, 1)?;
    zod::max_len(&code, 40)?;
    Ok((plan.to_string(), months, managed, code))
}

/// Price of an order with a promo code. A visitor gets it too, so the order page shows the discount
/// before the sign-in; the order itself needs an account and checks the code again.
pub async fn promo_quote(State(state): State<AppState>, req: Req) -> ApiResult {
    same_origin!(state, req);
    let user_id = match crate::session::require_session(&state, &req).await {
        Ok(user) => Some(user.id),
        Err(response) if response.status() != StatusCode::UNAUTHORIZED => return Ok(response),
        // Limited, so that codes cannot be guessed: past it, the code waits for the sign-in.
        Err(response) if VISITOR_QUOTES.limited(&crate::login_log::client_ip(&req.headers)) => return Ok(response),
        Err(_) => None,
    };
    let (plan, months, managed, code) = match parse_quote(&req.json_or_null()) {
        Ok(v) => v,
        Err(message) => return Ok(error(400, if message.is_empty() { "Invalid request" } else { &message })),
    };
    let plan_row = state.db.query("select price from public.yts_plans where code=$1 and active=true", params![&plan]).await?;
    let Some(plan_row) = plan_row.first() else { return Ok(error(404, "Plan not found")) };
    let full_amount = billing_total(num_of(plan_row, "price"), months, managed);
    let code = code.to_uppercase();
    // Same checks as the order, including one use per account.
    let result = state
        .db
        .query(
            "select public.promo_discount_micros_for_order($1,'lxc',$2,$3,$4) as discount",
            params![&code, js_round(full_amount * 1_000_000.0) as i64, user_id, months as i32],
        )
        .await;
    match result {
        Ok(rows) => {
            let micros = rows.first().and_then(|r| r.get("discount")).filter(|v| truthy(v)).map(zod::js_number).unwrap_or(0.0);
            // Same rounding as /api/orders.
            let discount = (micros / 10_000.0).floor() / 100.0;
            Ok(ok(json!({
                "code": code,
                "fullAmount": crate::util::num(full_amount),
                "discountAmount": crate::util::num(discount),
                "total": crate::util::num(js_round((full_amount - discount) * 100.0) / 100.0),
            })))
        }
        Err(e) => match promo_error(&e.message).filter(|(_, body)| !str_of(body, "code").starts_with("free_grant")) {
            Some((status, body)) => Ok(respond(status, body)),
            None => Err(e.into()),
        },
    }
}

// Everything that happened on the customer's LXC account, newest first: server and app events
// (deleted servers included), orders, and billing address changes.
const HISTORY_SOURCES: &str = r#"
  select 'event:' || e.id::text as id, case when e.instance_id is null then 'billing' else 'server' end as category,
         'event' as kind, e.created_at as "createdAt", e.level, e.message, e.instance_id as "instanceId",
         coalesce(i.hostname, i.lxd_name) as "serverName", null::jsonb as details
  from public.yts_events e left join public.yts_instances i on i.id = e.instance_id
  where e.user_id = $1
  union all
  select 'order:' || o.id::text, 'order', 'order', o.created_at, 'info', null, null, o.hostname,
         jsonb_build_object('plan', o.plan_code, 'status', o.status, 'amount', o.amount, 'months', o.billing_months)
  from public.yts_orders o
  where o.user_id = $1
  union all
  select 'billing:' || h.id::text, 'billing', 'billing_address', h.changed_at, 'info', null, null, null,
         jsonb_build_object('previous', h.previous, 'current', h.current, 'source', h.source)
  from public.yts_billing_profile_history h
  where h.user_id = $1"#;

fn history_categories(filter: &str) -> &'static [&'static str] {
    match filter {
        "servers" => &["server"],
        "billing" => &["order", "billing"],
        _ => &["server", "order", "billing"],
    }
}

/// `Number(value) || fallback`
fn number_or(value: Option<&str>, fallback: f64) -> f64 {
    let n = value.map(|v| zod::js_number(&Value::String(v.into()))).unwrap_or(0.0);
    if n == 0.0 || n.is_nan() { fallback } else { n }
}

pub async fn history(State(state): State<AppState>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    let filter = req.param("filter").filter(|f| !f.is_empty()).unwrap_or_else(|| "all".into());
    let categories = history_categories(&filter);
    let limit = number_or(req.param("limit").as_deref(), 25.0).clamp(1.0, 100.0);
    let offset = number_or(req.param("offset").as_deref(), 0.0).max(0.0);
    let items_sql =
        format!(r#"select * from ({HISTORY_SOURCES}) h where h.category = any($2::text[]) order by h."createdAt" desc, h.id desc limit $3 offset $4"#);
    let total_sql = format!("select count(*)::text as count from ({HISTORY_SOURCES}) h where h.category = any($2::text[])");
    let items = state.db.query(&items_sql, params![&user.id, P::array(categories), limit, offset]);
    let total = state.db.query(&total_sql, params![&user.id, P::array(categories)]);
    let (items, total) = tokio::join!(items, total);
    let (items, total) = (items?, total?);
    let count = total.first().map(|r| zod::js_number(r.get("count").unwrap_or(&Value::Null))).unwrap_or(0.0);
    Ok(ok(json!({
        "items": items.rows,
        "total": crate::util::num(count),
        "limit": crate::util::num(limit),
        "offset": crate::util::num(offset),
    })))
}

/// `/^[0-9a-f-]{36}$/i`
fn is_offer_id(id: &str) -> bool {
    id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

/// The custom plan built for the signed-in customer, for its order page.
pub async fn custom_offer(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    if !is_offer_id(&id) {
        return Ok(error(404, "This offer is not available."));
    }
    let result = state
        .db
        .query(
            r#"select p.code,p.name,p.price::float8 as price,p.vcpu,p.ram_mb as "ramMb",p.disk_gb as "diskGb",
                  p.traffic_tb as "trafficTb",p.snapshots,o.features,
                  public.lxc_custom_offer_ordered(o.code) as ordered
           from public.lxc_custom_offers o join public.yts_plans p on p.code=o.code
           where o.id=$1 and o.user_id=$2 and o.status='offered' and (o.expires_at is null or o.expires_at>now())"#,
            params![&id, &user.id],
        )
        .await?;
    Ok(match result.into_first() {
        Some(offer) => ok(json!({ "offer": offer })),
        None => error(404, "This offer is not available."),
    })
}

/// Last day the public pages changed. Search engines ignore dates that move without a change,
/// so update it only with the pages.
const PAGES_UPDATED: &str = "2026-12-24";

const SITEMAP: [(&str, &str, &str); 10] = [
    ("/", "weekly", "1.0"),
    ("/pricing", "weekly", "0.9"),
    ("/distributions", "monthly", "0.8"),
    ("/lxc", "monthly", "0.7"),
    ("/lxc-vs-kvm", "monthly", "0.7"),
    ("/about", "monthly", "0.5"),
    ("/contact", "monthly", "0.5"),
    ("/legal/terms", "yearly", "0.3"),
    ("/legal/privacy", "yearly", "0.3"),
    ("/legal/abuse", "yearly", "0.3"),
];

pub fn sitemap_xml(lastmod: &str) -> String {
    let urls: Vec<String> = SITEMAP
        .iter()
        .map(|(path, changefreq, priority)| {
            let loc = if *path == "/" { SITE_URL.to_string() } else { format!("{SITE_URL}{path}") };
            format!("  <url>\n    <loc>{loc}</loc>\n    <lastmod>{lastmod}</lastmod>\n    <changefreq>{changefreq}</changefreq>\n    <priority>{priority}</priority>\n  </url>")
        })
        .collect();
    format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n{}\n</urlset>", urls.join("\n"))
}

pub async fn sitemap() -> Response {
    let mut response = Response::new(Body::from(sitemap_xml(PAGES_UPDATED)));
    *response.status_mut() = StatusCode::OK;
    response.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("application/xml"));
    response.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=3600"));
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helpers() {
        assert_eq!(document_filename("INV/2026 #1"), "INV-2026--1.pdf");
        assert_eq!(number_or(Some("abc"), 25.0), 25.0);
        assert_eq!(number_or(Some("0"), 25.0), 25.0);
        assert_eq!(number_or(Some("40"), 25.0), 40.0);
        assert_eq!(number_or(None, 25.0), 25.0);
        assert!(is_offer_id("6F1C2B9A-8E4D-4F30-92AB-45CD00000000"));
        assert!(!is_offer_id("custom-1"));
        assert_eq!(billing_field_errors(&json!({ "fullName": "A", "city": "Douala" }))["fullName"][0], "Too small: expected string to have >=2 characters");
        assert!(billing_field_errors(&json!({ "fullName": "A" })).get("addressLine2").is_none());
        assert_eq!(
            parse_quote(&json!({ "plan": "free", "billingMonths": 1, "promoCode": "X" })).unwrap_err(),
            "Invalid option: expected one of \"t512\"|\"t1g\"|\"t2g\"|\"t4g\"|\"t8g\"|\"t12g\"|\"t16g\""
        );
        assert_eq!(
            parse_quote(&json!({ "plan": "t1g", "billingMonths": 1, "promoCode": " " })).unwrap_err(),
            "Too small: expected string to have >=1 characters"
        );
        let xml = sitemap_xml("2026-12-15");
        assert!(xml.contains("<loc>https://lxc.kmerhosting.com</loc>"));
        assert!(xml.contains("<loc>https://lxc.kmerhosting.com/legal/abuse</loc>"));
    }
}
