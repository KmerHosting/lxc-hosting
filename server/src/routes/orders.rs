//! POST /api/orders (src/routes/api.orders.ts): buys a server from account credit (or claims a
//! Free VPS, a free offer or a custom plan offer) and queues its provisioning.

use axum::extract::State;
use serde_json::{Map, Value, json};

use crate::billing::{DocumentsInput, LedgerInput, add_ledger_entry, create_billing_documents};
use crate::billing_profile::{parse_billing_profile, save_billing_profile};
use crate::capacity::{host_public_ipv4, reserve_allocation};
use crate::catalog::{billing_total, is_custom_plan, js_round, plan_resources};
use crate::central_credit::with_shortfall;
use crate::db::{Db, P};
use crate::error::{Error, Result};
use crate::http::{ApiResult, Req, error, json as respond};
use crate::instance_apps::{check_app_eligibility, prepare_own_app_domain};
use crate::jobs::queue_provision_job;
use crate::reconcile::allocate_short_instance_name;
use crate::state::AppState;
use crate::storage_addons::{STORAGE_ADDON_GB_PER_BLOCK, STORAGE_ADDON_MAX_BLOCKS, checkout_storage_enabled, order_total, storage_suffix};
use crate::util::{num_of, str_of, truthy};
use crate::zod::{self, Check};
use crate::{auth, params, same_origin};

const PLANS: [&str; 8] = ["t512", "t1g", "t2g", "t4g", "t8g", "t12g", "t16g", "free"];

/// `/^custom-[0-9a-f]{8}$/`
pub fn is_custom_plan_code(code: &str) -> bool {
    code.strip_prefix("custom-").is_some_and(|rest| rest.len() == 8 && rest.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
}

/// `/^[a-z0-9][a-z0-9-]{1,47}$/`
pub fn is_order_hostname(value: &str) -> bool {
    let b = value.as_bytes();
    (2..=48).contains(&b.len())
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b[1..].iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

#[derive(Debug, Clone)]
pub struct OrderInput {
    pub plan: String,
    pub region: String,
    pub distro: String,
    pub hostname: String,
    pub ssh_key: Option<String>,
    pub billing_months: i64,
    pub managed: bool,
    pub idempotency_key: String,
    pub billing: Option<Value>,
    pub promo_code: Option<String>,
    pub free_grant: bool,
    pub app: Option<String>,
    pub app_domain: Option<String>,
    /// The host chosen by the customer (`hostId`); None: the default host.
    pub host_id: Option<String>,
    /// The customer saw the "already ordered" pop-up and wants one more server.
    pub confirm_duplicate: bool,
    /// Extra storage bought with the server, in blocks of 30 GB (`storageBlocks`); 0: none.
    pub storage_blocks: i64,
    /// Daily backups bought with the server (`backups`), at the full price of each month.
    pub backups: bool,
    /// Set only by the Free VPS approval worker (never parsed from a request body).
    pub approved_request: bool,
    /// Set only by the same worker: the account was invited, so the total limit does not apply.
    pub invited: bool,
}

fn opt_bool(obj: &Map<String, Value>, key: &str) -> Check<bool> {
    match obj.get(key) {
        None => Ok(false),
        v => zod::boolean(v),
    }
}

/// `orderSchema.safeParse(body)`, answering the first issue's message.
pub fn parse_order(body: &Value) -> Check<OrderInput> {
    let obj = zod::object(body)?;
    // plan: z.union([z.enum([...]), z.string().regex(CUSTOM_PLAN_CODE)])
    let plan = match obj.get("plan") {
        Some(Value::String(s)) if PLANS.contains(&s.as_str()) || is_custom_plan_code(s) => s.clone(),
        Some(Value::String(_)) => return Err("Invalid string: must match pattern /^custom-[0-9a-f]{8}$/".into()),
        _ => return Err("Invalid input".into()),
    };
    if !matches!(obj.get("region").and_then(Value::as_str), Some(crate::hosts::DEFAULT_REGION | crate::hosts::FORMER_REGION)) {
        return Err("Invalid input: expected \"FR\"".into());
    }
    let distro = zod::string(obj.get("distro"))?;
    zod::min_len(distro, 2)?;
    zod::max_len(distro, 80)?;
    if !crate::catalog::is_supported_distribution(distro) {
        return Err("Unsupported Linux distribution".into());
    }
    if crate::system_images::is_unavailable(distro) {
        return Err(crate::customer_text::SYSTEM_UNAVAILABLE.into());
    }
    let hostname = zod::string(obj.get("hostname"))?;
    zod::pattern(is_order_hostname(hostname), "/^[a-z0-9][a-z0-9-]{1,47}$/")?;
    let ssh_key = zod::opt_string(obj.get("sshKey"))?;
    if let Some(key) = ssh_key {
        zod::max_len(key, 2000)?;
    }
    let billing_months = match obj.get("billingMonths") {
        None => 1,
        Some(v) => match v.as_f64() {
            Some(n) if [1.0, 3.0, 6.0, 12.0].contains(&n) => n as i64,
            _ => return Err("Invalid input".into()),
        },
    };
    let managed = opt_bool(obj, "managed")?;
    let key = zod::string(obj.get("idempotencyKey"))?;
    zod::uuid(key)?;
    let billing = match obj.get("billing") {
        None => None,
        Some(v) => Some(parse_billing_profile(v)?),
    };
    let trimmed_opt = |key: &str, max: usize| -> Check<Option<String>> {
        match zod::opt_string(obj.get(key))? {
            None => Ok(None),
            Some(s) => {
                let t = s.trim();
                zod::max_len(t, max)?;
                Ok(Some(t.to_string()))
            }
        }
    };
    let promo_code = trimmed_opt("promoCode", 40)?;
    let free_grant = opt_bool(obj, "freeGrant")?;
    let confirm_duplicate = opt_bool(obj, "confirmDuplicate")?;
    let backups = opt_bool(obj, "backups")?;
    let storage_blocks = match obj.get("storageBlocks") {
        None => 0,
        Some(v) => match v.as_f64() {
            Some(n) if n.fract() == 0.0 && (0.0..=STORAGE_ADDON_MAX_BLOCKS as f64).contains(&n) => n as i64,
            _ => return Err("Choose between 0 and 10 storage blocks".into()),
        },
    };
    let app = trimmed_opt("app", 40)?.filter(|a| !a.is_empty() && a != "none");
    let app_domain = trimmed_opt("appDomain", 253)?.filter(|d| !d.is_empty());
    let host_id = trimmed_opt("hostId", 64)?.filter(|h| !h.is_empty());
    Ok(OrderInput {
        plan,
        region: crate::hosts::DEFAULT_REGION.into(),
        distro: distro.to_string(),
        hostname: hostname.to_string(),
        ssh_key: ssh_key.map(str::to_string),
        billing_months,
        managed,
        idempotency_key: key.to_string(),
        billing,
        promo_code,
        free_grant,
        app,
        app_domain,
        host_id,
        confirm_duplicate,
        storage_blocks,
        backups,
        approved_request: false,
        invited: false,
    })
}

/// The host of a new order: the one chosen (enabled, not in maintenance) or the default host.
/// None when the chosen host cannot take orders (answered as 400 host_unavailable).
pub async fn order_host(state: &AppState, chosen: Option<&str>) -> Result<Option<crate::hosts::HostRef>> {
    match chosen {
        Some(id) => crate::hosts::orderable(&state.db, id).await,
        None => Ok(Some(crate::hosts::default_host(&state.db).await?)),
    }
}

pub fn host_unavailable() -> axum::response::Response {
    respond(400, json!({ "error": "This server location is not available. Choose another one.", "code": "host_unavailable" }))
}

/// The order can be sent again without backups.
fn backups_unavailable() -> axum::response::Response {
    respond(409, json!({ "error": crate::customer_text::ORDER_WITHOUT_BACKUPS, "code": "backups_unavailable" }))
}

/// The database refuses new orders of an account that support has to look at first.
pub const ACCOUNT_UNDER_REVIEW: &str = "account_under_review";
pub const ACCOUNT_UNDER_REVIEW_TEXT: &str = "Your account is under review, so new orders are paused. Please write to support@kmerhosting.com.";

pub fn account_under_review(e: &Error) -> Option<axum::response::Response> {
    e.message.contains(ACCOUNT_UNDER_REVIEW).then(|| respond(403, json!({ "error": ACCOUNT_UNDER_REVIEW_TEXT, "code": ACCOUNT_UNDER_REVIEW })))
}

/// Errors raised by the promo / grant SQL functions, shown to the customer as is.
const PROMO_ERRORS: [(&str, u16, &str); 10] = [
    // Before "invalid": its message holds both words.
    ("promo_code_wrong_product", 409, "This promo code is not for this product."),
    ("promo_code_invalid", 400, "This promo code is invalid."),
    ("promo_code_expired", 409, "This promo code has expired."),
    ("promo_code_not_started", 409, "This promo code is not active yet."),
    ("promo_code_already_used", 409, "You have already used this promo code."),
    ("promo_code_yearly_only", 409, "This promo code is for 12-month orders only. Choose 12 months to use it."),
    ("promo_code_period_too_short", 409, "This promo code needs a longer billing period. Choose more months to use it."),
    ("free_grant_not_found", 404, "No free offer is available for this plan on your account."),
    ("free_grant_already_claimed", 409, "Your free offer has already been used."),
    ("free_grant_expired", 409, "Your free offer has expired."),
];

pub fn promo_error(message: &str) -> Option<(u16, Value)> {
    PROMO_ERRORS.iter().find(|(code, _, _)| message.contains(code)).map(|(code, status, text)| (*status, json!({ "error": text, "code": code })))
}

/// The paid server this customer ordered in the last 24 hours, if any: a second order is asked about
/// before it is charged. The lock makes two orders sent together wait for each other.
async fn recent_order(client: &Db, user_id: &str) -> Result<Option<Value>> {
    client.query("select pg_advisory_xact_lock(hashtext($1))", params![format!("yts-order:{user_id}")]).await?;
    let result = client
        .query(
            r#"select o.hostname, p.name as "planName"
         from public.yts_orders o
         join public.yts_plans p on p.code=o.plan_code
         left join public.yts_instances i on i.order_id=o.id
         where o.user_id=$1 and o.pool_id is null and o.plan_code<>'free' and o.plan_code not like 'db-%'
           and o.status in ('paid','provisioning','active') and o.created_at > now() - interval '24 hours'
           and coalesce(i.status,'') not in ('deleted','failed') and coalesce(i.billing_status,'')<>'cancelled'
         order by o.created_at desc limit 1"#,
            params![user_id],
        )
        .await?;
    Ok(result.first().map(|r| json!({ "hostname": r.get("hostname"), "planName": r.get("planName") })))
}

pub async fn create(State(state): State<AppState>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    same_origin!(state, req);
    let mut input = match parse_order(&req.json_or_null()) {
        Ok(input) => input,
        Err(message) => return Ok(error(400, if message.is_empty() { "Invalid order" } else { &message })),
    };
    let free_vps = input.plan == "free";
    if free_vps {
        // A Free VPS is only created by the approval worker, from a request (POST /api/free-vps/requests).
        return Ok(respond(
            409,
            json!({ "error": "The Free VPS is available on request, after approval: send your request from the dashboard.", "code": "free_vps_requires_request" }),
        ));
    }
    // Before the checks below: they can refuse a repeated order, such as an app domain the first one took.
    let duplicate = state
        .db
        .query("select id,status from public.yts_orders where user_id=$1 and idempotency_key=$2 limit 1", params![&user.id, &input.idempotency_key])
        .await?;
    if let Some(row) = duplicate.first() {
        return Ok(respond(200, json!({ "orderId": row.get("id"), "status": row.get("status"), "redirectUrl": "/dashboard/instances" })));
    }
    let custom = is_custom_plan(Some(&input.plan));
    let extras =
        input.managed || input.free_grant || input.promo_code.as_deref().is_some_and(|p| !p.is_empty()) || input.app.is_some() || input.app_domain.is_some();
    if custom && extras {
        return Ok(error(400, "A custom plan is ordered as offered: no managed option, promo code or app."));
    }
    if input.storage_blocks > 0 {
        if custom || input.free_grant {
            return Ok(error(400, "Extra storage can only be ordered with a paid plan of the catalog."));
        }
        if !checkout_storage_enabled() {
            return Ok(error(409, "Extra storage can be added once the server is ready."));
        }
    }
    if input.backups {
        if custom || input.free_grant {
            return Ok(error(400, "Backups can only be ordered with a paid plan of the catalog."));
        }
        if !crate::server_backups::enabled() {
            return Ok(backups_unavailable());
        }
    }
    if free_vps {
        // Free VPS: the plan as is, one month, nothing to pay. Its app is chosen in the request.
        if extras {
            return Ok(error(400, "The Free VPS is the plan as is: no managed option, promo code or app."));
        }
        input.billing_months = 1;
    } else if input.billing.is_none() {
        return Ok(error(400, "Billing details are required"));
    }
    if let Some(app) = &input.app {
        let resources = plan_resources(&input.plan);
        let storage = (input.storage_blocks * STORAGE_ADDON_GB_PER_BLOCK) as f64;
        let (ram, disk) = resources.map(|r| (r.ram_mb, r.disk_gb + storage)).unwrap_or((f64::NAN, f64::NAN));
        if let Err(message) = check_app_eligibility(app, &input.distro, ram, disk, None) {
            return Ok(respond(400, json!({ "error": message, "code": "app_not_available" })));
        }
    }
    let Some(host) = order_host(&state, input.host_id.as_deref()).await? else {
        return Ok(host_unavailable());
    };
    // Nothing is paid for backups that could not be made.
    if input.backups && !crate::snapshot_space::has_room_for_new_backups(&host).await {
        return Ok(backups_unavailable());
    }
    if input.app.is_some() && input.app_domain.is_none() {
        return Ok(respond(400, json!({ "error": crate::instance_domains::OWN_DOMAIN_REQUIRED, "code": "app_domain_required" })));
    }
    let mut app_domain = None;
    if let Some(raw) = &input.app_domain {
        if input.app.is_none() {
            return Ok(error(400, "Choose an app before entering its domain"));
        }
        let Some(public_ipv4) = host_public_ipv4(&state, &host.id).await.ok().flatten() else {
            return Ok(error(503, "The platform public IPv4 is unavailable"));
        };
        match prepare_own_app_domain(&state, raw, &public_ipv4, None).await {
            Ok(domain) => app_domain = Some(domain),
            Err(e) => {
                let message = if e.message.is_empty() { "Invalid domain".to_string() } else { e.message };
                return Ok(respond(400, json!({ "error": message, "code": "app_domain_not_ready" })));
            }
        }
    }
    let client = state.db.connect_client().await?;
    client.begin().await?;
    if !custom && !input.confirm_duplicate {
        match recent_order(&client, &user.id).await {
            Ok(None) => {}
            Ok(Some(recent)) => {
                client.rollback().await;
                let message = "You already ordered a server in the last 24 hours. Reload this page to order another one.";
                return Ok(respond(409, json!({ "error": message, "code": "recent_order", "recentOrder": recent })));
            }
            Err(e) => {
                client.rollback().await;
                return Err(e.into());
            }
        }
    }
    match place_order(&state, &client, &user.id, &user.email, &input, app_domain.as_deref(), &host.id).await {
        Ok(order_id) => {
            client.commit().await?;
            Ok(respond(202, json!({ "orderId": order_id, "status": "paid", "redirectUrl": "/dashboard/instances", "hostId": host.id })))
        }
        Err(e) => {
            client.rollback().await;
            drop(client);
            if e.message == "INSUFFICIENT_CREDIT" {
                let body = json!({ "error": "Not enough credit. Add credit to continue.", "needsTopup": true });
                return Ok(respond(402, with_shortfall(&state, &user.id, &e, body).await));
            }
            Ok(order_error(&e, free_vps, &host.id))
        }
    }
}

pub fn order_error(e: &Error, free_vps: bool, host_id: &str) -> axum::response::Response {
    if e.is("CapacityError") {
        // Full on the chosen host only: the order is never moved to another host.
        return respond(409, json!({ "error": e.message, "code": "host_full", "reason": e.code(), "hostId": host_id }));
    }
    if let Some(answer) = account_under_review(e) {
        return answer;
    }
    match e.message.as_str() {
        "PLAN_NOT_FOUND" => return error(404, if free_vps { "The Free VPS is not available right now." } else { "Plan not found" }),
        "FREE_VPS_ALREADY_USED" => {
            return respond(
                409,
                json!({ "error": "You already have a Free VPS. One per account at a time: a new one can be created once the current one is deleted (7 days after it stops, if it is not renewed).", "code": "free_vps_already_used" }),
            );
        }
        "FREE_VPS_SOLD_OUT" => {
            return respond(409, json!({ "error": "The Free VPS is out of stock right now. Try again later.", "code": "free_vps_sold_out" }));
        }
        "FREE_GRANT_UNMANAGED_ONLY" => return error(400, "The free offer is for the unmanaged plan."),
        "CUSTOM_OFFER_ORDERED" => return respond(409, json!({ "error": "This custom plan is already ordered.", "code": "custom_offer_ordered" })),
        _ => {}
    }
    if let Some((status, body)) = promo_error(&e.message) {
        return respond(status, body);
    }
    if e.code() == "23505" {
        return error(409, "This order is already being processed");
    }
    tracing::error!("Order transaction failed: {}", e.message);
    error(500, "Unable to create order")
}

/// Places an order on `host_id` (also used by the Free VPS approval worker for plan "free").
pub async fn place_order(
    state: &AppState,
    client: &Db,
    user_id: &str,
    email: &str,
    input: &OrderInput,
    app_domain: Option<&str>,
    host_id: &str,
) -> Result<String> {
    let free_vps = input.plan == "free";
    let custom = is_custom_plan(Some(&input.plan));
    let mut billing_months = input.billing_months;
    let mut discount = 0.0;
    let order_amount;
    // What the promo code applies to: never the storage or the backups.
    let mut plan_amount = 0.0;
    let paid = !free_vps && !custom && !input.free_grant;
    let storage_blocks = if paid { input.storage_blocks } else { 0 };
    let backups = paid && input.backups;
    let promo_code = if input.free_grant { None } else { input.promo_code.as_deref().map(str::to_uppercase).filter(|p| !p.is_empty()) };
    if free_vps {
        // One Free VPS per account at a time (a stopped one counts until it is deleted).
        client.query("select pg_advisory_xact_lock(hashtext($1))", params![format!("yts-free-vps:{user_id}")]).await?;
        let existing = client
            .query(
                "select 1 from public.yts_orders o left join public.yts_instances i on i.order_id=o.id
         where o.user_id=$1 and coalesce(i.plan_code,o.plan_code)='free' and o.status not in ('refunded','cancelled','failed')
           and coalesce(i.status,'') <> 'deleted' limit 1",
                params![user_id],
            )
            .await?;
        if existing.first().is_some() {
            return Err(Error::msg("FREE_VPS_ALREADY_USED"));
        }
        // An approved request is honoured even if the Free VPS was closed after it was sent.
        if crate::free_vps::closed() && !input.approved_request {
            return Err(Error::msg("FREE_VPS_SOLD_OUT"));
        }
        let max = crate::config::env("YTS_FREE_VPS_MAX").map(|v| zod::js_number(&Value::String(v))).unwrap_or(100.0);
        let count = client.query("select count(*)::text as count from public.yts_instances where plan_code='free' and status <> 'deleted'", params![]).await?;
        let used = count.first().map(|r| zod::js_number(r.get("count").unwrap_or(&Value::Null))).unwrap_or(0.0);
        if used >= max && !input.invited {
            return Err(Error::msg("FREE_VPS_SOLD_OUT"));
        }
    }
    let mut custom_size = None;
    let plan = if custom {
        // Same lock as the admin console edits: the offer cannot change or be ordered twice meanwhile.
        client.query("select pg_advisory_xact_lock(hashtext($1))", params![format!("lxc-custom-offer:{}", input.plan)]).await?;
        let offer = client
            .query(
                r#"select p.code,p.name,p.price,p.vcpu,p.ram_mb as "ramMb",p.disk_gb as "diskGb",
                public.lxc_custom_offer_ordered(o.code) as ordered
         from public.lxc_custom_offers o join public.yts_plans p on p.code=o.code
         where o.code=$1 and o.user_id=$2 and o.status='offered' and (o.expires_at is null or o.expires_at>now())"#,
                params![&input.plan, user_id],
            )
            .await?;
        let row = offer.into_first().ok_or_else(|| Error::msg("PLAN_NOT_FOUND"))?;
        if row.get("ordered").is_some_and(truthy) {
            return Err(Error::msg("CUSTOM_OFFER_ORDERED"));
        }
        custom_size = Some((row.get("vcpu").cloned(), row.get("ramMb").cloned(), row.get("diskGb").cloned()));
        row
    } else {
        client
            .query("select code,name,price from public.yts_plans where code=$1 and active=true", params![&input.plan])
            .await?
            .into_first()
            .ok_or_else(|| Error::msg("PLAN_NOT_FOUND"))?
    };
    let plan_code = str_of(&plan, "code");
    let plan_name = str_of(&plan, "name");
    let price = num_of(&plan, "price");
    if input.free_grant {
        // The grant decides the free months; it is for the plan as is (no managed option).
        if input.managed {
            return Err(Error::msg("FREE_GRANT_UNMANAGED_ONLY"));
        }
        let claim = client.query("select public.free_grant_claim($1,'lxc',$2,$3) as months", params![user_id, plan_code, &input.idempotency_key]).await?;
        let months = claim.first().map(|r| zod::js_number(r.get("months").unwrap_or(&Value::Null))).unwrap_or(f64::NAN);
        if ![1.0, 3.0, 6.0, 12.0].contains(&months) {
            return Err(Error::msg("FREE_GRANT_PERIOD_UNSUPPORTED"));
        }
        billing_months = months as i64;
        order_amount = 0.0;
    } else if free_vps {
        order_amount = 0.0;
    } else {
        let mut amount = billing_total(price, billing_months, input.managed);
        if let Some(code) = &promo_code {
            // One use per account, checked here too; promo_record_redemption enforces it again under a lock.
            let promo = client
                .query(
                    "select public.promo_discount_micros_for_order($1,'lxc',$2,$3,$4) as discount",
                    params![code, js_round(amount * 1_000_000.0) as i64, user_id, billing_months as i32],
                )
                .await?;
            let micros = promo.first().and_then(|r| r.get("discount")).filter(|v| truthy(v)).map(zod::js_number).unwrap_or(0.0);
            discount = (micros / 10_000.0).floor() / 100.0;
            amount = js_round((amount - discount) * 100.0) / 100.0;
        }
        plan_amount = amount;
        let with_storage = order_total(plan_amount, storage_blocks, billing_months)?;
        let backup_amount = crate::server_backups::renewal_price(backups, price, billing_months);
        order_amount = if backups { crate::billing_events::round_money(with_storage + backup_amount) } else { with_storage };
    }
    let hostname = allocate_short_instance_name(client, Some(&input.hostname)).await?;
    let mut snapshot = input.billing.clone().and_then(|b| b.as_object().cloned()).unwrap_or_default();
    snapshot.insert("email".into(), json!(email));
    let snapshot = Value::Object(snapshot);
    let applied_code = if discount > 0.0 { promo_code.clone() } else { None };
    let order = client
        .query(
            "insert into public.yts_orders
        (user_id,plan_code,region,distribution,hostname,ssh_public_key,amount,idempotency_key,payment_mode,billing_snapshot,host_id,billing_months,managed,free_grant,promo_code,discount_amount,app_slug)
       values ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17) returning id",
            params![
                user_id,
                plan_code,
                &input.region,
                &input.distro,
                &hostname,
                input.ssh_key.as_deref().filter(|k| !k.is_empty()),
                order_amount,
                &input.idempotency_key,
                "credit",
                P::json(&snapshot),
                host_id,
                billing_months,
                input.managed,
                input.free_grant,
                applied_code.clone(),
                discount,
                input.app.clone()
            ],
        )
        .await?;
    let order_id = order.first().map(|r| str_of(r, "id").to_string()).unwrap_or_default();
    // Only written when chosen, so orders keep working before the app_domain column exists.
    // The size on the order is what provisioning applies to the server.
    if let Some((vcpu, ram, disk)) = custom_size {
        client.query("update public.yts_orders set vcpu=$1,ram_mb=$2,disk_gb=$3 where id=$4", params![vcpu, ram, disk, &order_id]).await?;
    }
    if storage_blocks > 0 {
        client.query("update public.yts_orders set storage_addon_blocks=$1 where id=$2", params![storage_blocks, &order_id]).await?;
    }
    // The server gets them when its record is made (crate::server_backups::start_with_server).
    if backups {
        client.query("update public.yts_orders set backups=true where id=$1", params![&order_id]).await?;
    }
    if let Some(domain) = app_domain {
        client.query("update public.yts_orders set app_domain=$1 where id=$2", params![domain, &order_id]).await?;
    }
    if discount > 0.0 {
        client
            .query(
                "select public.promo_record_redemption($1,$2,'lxc',$3,$4,$5)",
                params![
                    promo_code.clone(),
                    user_id,
                    &order_id,
                    js_round((plan_amount + discount) * 1_000_000.0) as i64,
                    js_round(discount * 1_000_000.0) as i64
                ],
            )
            .await?;
    }
    if let Some(billing) = &input.billing {
        save_billing_profile(client, user_id, billing, "checkout").await?;
    }
    reserve_allocation(client, &order_id, plan_code, host_id).await?;
    let storage = format!("{}{}", storage_suffix(storage_blocks), crate::server_backups::order_suffix(backups));
    let managed_label = if input.managed { "Managed LXC " } else { "" };
    let code_text = applied_code.as_deref().unwrap_or("");
    // Central billing refuses a 0 amount: a free grant has nothing to charge.
    if order_amount > 0.0 {
        add_ledger_entry(
            state,
            Some(client),
            &LedgerInput {
                user_id: user_id.into(),
                order_id: Some(order_id.clone()),
                kind: "server_purchase".into(),
                description: format!(
                    "{plan_name} {managed_label}{billing_months}-month server purchase{storage}{}",
                    if discount > 0.0 { format!(" ({})", promo_code.as_deref().unwrap_or("null")) } else { String::new() }
                ),
                amount: -order_amount,
                idempotency_key: Some(format!("order-charge:{order_id}")),
                ..Default::default()
            },
        )
        .await?;
    }
    let suffix = if input.free_grant {
        " - free offer".to_string()
    } else if discount > 0.0 {
        format!(" - code {} (-${:.2})", promo_code.as_deref().unwrap_or("null"), discount)
    } else {
        String::new()
    };
    let mut metadata = json!({
        "plan": plan_code, "hostname": hostname, "paymentMode": "credit", "billingMonths": billing_months,
        "managed": input.managed, "monthlyBasePrice": crate::util::num(price), "freeGrant": input.free_grant,
        "promoCode": if discount > 0.0 { json!(code_text) } else { Value::Null }, "discountAmount": crate::util::num(discount),
    });
    if storage_blocks > 0 {
        // The keys of a renewal document.
        metadata["storageAddonBlocks"] = json!(storage_blocks);
        metadata["storageAddonGb"] = json!(storage_blocks * STORAGE_ADDON_GB_PER_BLOCK);
    }
    if backups {
        metadata["backups"] = json!(true);
        metadata["backupMonthlyPrice"] = crate::util::num(crate::server_backups::monthly_price(price));
    }
    create_billing_documents(
        state,
        Some(client),
        &DocumentsInput {
            user_id: user_id.into(),
            order_id: Some(order_id.clone()),
            payment_id: None,
            amount: order_amount,
            description: format!(
                "{plan_name} - {hostname} - {}{billing_months} month{}{storage}{suffix}",
                if input.managed { "Managed LXC - " } else { "" },
                if billing_months > 1 { "s" } else { "" }
            ),
            metadata: Some(metadata),
            billing_snapshot: Some(snapshot),
            idempotency_key: Some(format!("order-documents:{order_id}")),
        },
    )
    .await?;
    client.query("update public.yts_orders set status='paid',paid_at=now(),updated_at=now() where id=$1", params![&order_id]).await?;
    queue_provision_job(client, &order_id, false).await?;
    Ok(order_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Value {
        json!({ "plan": "t1g", "region": "FR", "distro": "Debian 12", "hostname": "web1", "idempotencyKey": "123e4567-e89b-12d3-a456-426614174000" })
    }

    #[test]
    fn order_schema_messages_match_zod() {
        let ok = parse_order(&base()).unwrap();
        assert_eq!(ok.billing_months, 1);
        assert!(!ok.managed);
        let with = |k: &str, v: Value| {
            let mut b = base();
            b[k] = v;
            parse_order(&b).err()
        };
        assert_eq!(with("plan", json!("x")).unwrap(), "Invalid string: must match pattern /^custom-[0-9a-f]{8}$/");
        assert_eq!(with("plan", json!(5)).unwrap(), "Invalid input");
        assert!(with("plan", json!("custom-0a1b2c3d")).is_none());
        assert_eq!(with("region", json!("US")).unwrap(), "Invalid input: expected \"FR\"");
        assert_eq!(with("region", json!("DE-FRA")), None);
        assert_eq!(with("distro", json!("U")).unwrap(), "Too small: expected string to have >=2 characters");
        assert_eq!(with("distro", json!("Windows")).unwrap(), "Unsupported Linux distribution");
        assert_eq!(with("hostname", json!("A")).unwrap(), "Invalid string: must match pattern /^[a-z0-9][a-z0-9-]{1,47}$/");
        assert_eq!(with("billingMonths", json!(2)).unwrap(), "Invalid input");
        assert_eq!(with("idempotencyKey", json!("x")).unwrap(), "Invalid UUID");
        assert_eq!(with("billing", Value::Null).unwrap(), "Invalid input: expected object, received null");
        assert_eq!(with("app", json!("none")), None);
        let mut b = base();
        b["app"] = json!(" none ");
        assert_eq!(parse_order(&b).unwrap().app, None);
        assert_eq!(parse_order(&Value::Null).unwrap_err(), "Invalid input: expected object, received null");
    }

    #[test]
    fn host_choice_is_optional_and_bounded() {
        assert_eq!(parse_order(&base()).unwrap().host_id, None);
        let mut b = base();
        b["hostId"] = json!(" host77 ");
        assert_eq!(parse_order(&b).unwrap().host_id.as_deref(), Some("host77"));
        b["hostId"] = json!("");
        assert_eq!(parse_order(&b).unwrap().host_id, None);
        b["hostId"] = json!("x".repeat(65));
        assert!(parse_order(&b).is_err());
        b["hostId"] = json!(5);
        assert!(parse_order(&b).is_err());
    }

    #[test]
    fn extra_storage_is_optional_and_bounded() {
        assert_eq!(parse_order(&base()).unwrap().storage_blocks, 0);
        let with = |v: Value| {
            let mut b = base();
            b["storageBlocks"] = v;
            parse_order(&b).map(|o| o.storage_blocks)
        };
        assert_eq!(with(json!(0)), Ok(0));
        assert_eq!(with(json!(10)), Ok(10));
        for bad in [json!(11), json!(-1), json!(1.5), json!("2"), Value::Null, json!(true)] {
            assert!(with(bad.clone()).is_err(), "{bad}");
        }
    }

    #[test]
    fn backups_are_optional() {
        assert!(!parse_order(&base()).unwrap().backups);
        let mut b = base();
        b["backups"] = json!(true);
        assert!(parse_order(&b).unwrap().backups);
        b["backups"] = json!("yes");
        assert!(parse_order(&b).is_err());
    }

    #[tokio::test]
    async fn a_full_host_is_reported_for_that_host_only() {
        let e = crate::capacity::capacity_error("The selected host does not currently have enough capacity for this plan", "HOST_FULL");
        let response = order_error(&e, false, "host77");
        assert_eq!(response.status().as_u16(), 409);
        let body = crate::http::read_json(response).await.1;
        assert_eq!(body["code"], "host_full");
        assert_eq!(body["hostId"], "host77");
        assert_eq!(body["reason"], "HOST_FULL");
    }

    #[test]
    fn free_vps_orders_go_through_requests_only() {
        // The order route refuses plan "free"; place_order still knows it for the approval worker.
        let src = include_str!("orders.rs");
        assert!(src.contains(r#""code": "free_vps_requires_request""#));
        assert!(src.contains("pub async fn place_order("));
    }

    #[test]
    fn a_repeated_order_is_answered_before_the_checks_it_could_fail() {
        let src = include_str!("orders.rs");
        let create = src.split("pub async fn create(").nth(1).and_then(|s| s.split("pub fn order_error(").next()).unwrap();
        let duplicate = create.find("where user_id=$1 and idempotency_key=$2 limit 1").unwrap();
        assert!(duplicate < create.find("order_host(&state").unwrap());
        assert!(duplicate < create.find("prepare_own_app_domain(&state").unwrap());
        // A refused order is rolled back: the same key works again after a top-up.
        assert!(create.find("client.rollback().await;").unwrap() < create.find("with_shortfall(&state").unwrap());
    }

    #[test]
    fn a_second_server_is_asked_about_before_it_is_charged() {
        assert!(!parse_order(&base()).unwrap().confirm_duplicate);
        let mut b = base();
        b["confirmDuplicate"] = json!(true);
        assert!(parse_order(&b).unwrap().confirm_duplicate);
        let src = include_str!("orders.rs");
        let create = src.split("pub async fn create(").nth(1).and_then(|s| s.split("pub fn order_error(").next()).unwrap();
        // The same order sent again is answered first, then the question, then the charge.
        let same = create.find("where user_id=$1 and idempotency_key=$2 limit 1").unwrap();
        let asked = create.find("recent_order(&client").unwrap();
        assert!(same < asked && asked < create.find("match place_order(").unwrap());
    }

    #[test]
    fn an_account_under_review_is_told_to_write_to_support() {
        let answer = order_error(&Error::msg("ERROR: account_under_review"), false, "host1");
        assert_eq!(answer.status().as_u16(), 403);
        assert!(account_under_review(&Error::msg("other")).is_none());
    }

    #[test]
    fn promo_errors() {
        assert_eq!(promo_error("ERROR: promo_code_expired").unwrap().0, 409);
        assert_eq!(promo_error("ERROR: promo_code_yearly_only").unwrap().0, 409);
        assert_eq!(promo_error("ERROR: promo_code_invalid promo_code_wrong_product").unwrap().1["code"], "promo_code_wrong_product");
        assert!(promo_error("other").is_none());
        assert!(is_custom_plan_code("custom-deadbeef"));
        assert!(!is_custom_plan_code("custom-DEADBEEF"));
    }
}
