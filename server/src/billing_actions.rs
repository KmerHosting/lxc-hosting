//! Upgrade and storage add-on logic shared by the portal routes and the internal (API key) route
//! (src/lib/server/billing-actions.ts).

use serde_json::{Value, json};

use crate::central_credit::with_shortfall;
use crate::instance_access::get_owned_instance;
use crate::state::AppState;
use crate::storage_addons::{create_storage_addon, get_storage_addon_quote};
use crate::subscriptions::{apply_paid_plan_change, create_upgrade, get_upgrade_quote};

/// `{ status, body }`.
pub type ActionResult = (u16, Value);

pub const UPGRADE_PLANS: [&str; 7] = ["t512", "t1g", "t2g", "t4g", "t8g", "t12g", "t16g"];

fn upgrade_error(message: &str) -> &str {
    // The raw refusal of the central billing, as create_upgrade returns it.
    if message == "INSUFFICIENT_CREDIT" {
        return "Insufficient credit balance";
    }
    const ALLOWED: [&str; 6] = [
        "Instance or target plan not found",
        "Resume active billing before upgrading",
        "Only upgrades to a larger plan are supported",
        "Renew the current server before upgrading",
        "Another upgrade is already in progress",
        "Insufficient credit balance",
    ];
    if ALLOWED.contains(&message) { message } else { "Unable to process upgrade" }
}

fn storage_error(message: &str) -> &str {
    const ALLOWED: [&str; 13] = [
        "Instance not found",
        "Extra storage is for paid plans",
        "Restore active automatic renewal before adding storage",
        "Renew the current server before adding storage",
        "Choose between 1 and 10 storage blocks",
        "Another storage change is already in progress",
        "This server has a storage change that requires support reconciliation",
        "Insufficient credit balance",
        "Invalid storage add-on request",
        "A server can have at most 300 GB of extra storage",
        "The selected host does not currently have enough storage capacity",
        "Storage expansion is unavailable because the server allocation is missing",
        "Storage expansion is temporarily unavailable on this host",
    ];
    if ALLOWED.contains(&message) { message } else { "Unable to process storage add-on" }
}

/// The body of a refused purchase; a low balance also says that a top-up is needed.
pub(crate) fn purchase_refusal(message: &str, billing_url: &str) -> Value {
    let needs_topup = message == "Insufficient credit balance";
    json!({
        "error": if needs_topup { "Not enough credit. Add credit to continue." } else { message },
        "needsTopup": needs_topup,
        "billingUrl": billing_url,
    })
}

/// `upgradePlanSchema.safeParse(value)`.
pub fn parse_upgrade_plan(value: Option<&Value>) -> Option<&str> {
    value.and_then(Value::as_str).filter(|p| UPGRADE_PLANS.contains(p))
}

/// `storageBlocksSchema` (z.coerce.number().int().min(1).max(10)).
pub fn parse_storage_blocks(value: &Value) -> Option<f64> {
    let n = crate::zod::js_number(value);
    (n.is_finite() && n.fract() == 0.0 && (1.0..=10.0).contains(&n)).then_some(n)
}

/// `storagePurchaseSchema`: blocks int 1..10 (default 1), idempotencyKey string of 16..200.
fn parse_storage_purchase(raw: &Value) -> Option<(f64, String)> {
    let obj = raw.as_object()?;
    let blocks = match obj.get("blocks") {
        None => 1.0,
        Some(v) => {
            let n = v.as_f64()?;
            if n.fract() != 0.0 || !(1.0..=10.0).contains(&n) {
                return None;
            }
            n
        }
    };
    let key = obj.get("idempotencyKey")?.as_str()?;
    let len = crate::zod::len16(key);
    (16..=200).contains(&len).then(|| (blocks, key.to_string()))
}

/// A pool VPS is sized from its reseller pool: no paid upgrade or storage here.
async fn pool_vps_blocked(state: &AppState, user_id: &str, instance_id: &str) -> crate::error::Result<Option<ActionResult>> {
    let instance = get_owned_instance(&state.db, user_id, instance_id).await?;
    Ok(instance.filter(|i| i.pool_id().is_some()).map(|_| (409, json!({ "error": "This VPS is sized from its reseller pool." }))))
}

/// A Free VPS cannot get more storage: upgrade it to a paid plan first.
async fn free_vps_blocked(state: &AppState, user_id: &str, instance_id: &str) -> crate::error::Result<Option<ActionResult>> {
    let instance = get_owned_instance(&state.db, user_id, instance_id).await?;
    if instance.as_ref().is_some_and(|i| i.pool_id().is_some()) {
        return Ok(Some((409, json!({ "error": "This VPS is sized from its reseller pool." }))));
    }
    if instance.as_ref().map(|i| i.plan_code()) != Some("free") {
        return Ok(None);
    }
    Ok(Some((409, json!({ "error": "Extra storage is not available on a Free VPS. Upgrade to a paid plan first." }))))
}

pub async fn upgrade_quote_action(state: &AppState, user_id: &str, instance_id: &str, plan: Option<&Value>) -> crate::error::Result<ActionResult> {
    if let Some(blocked) = pool_vps_blocked(state, user_id, instance_id).await? {
        return Ok(blocked);
    }
    let Some(target) = parse_upgrade_plan(plan) else { return Ok((400, json!({ "error": "Invalid target plan" }))) };
    Ok(match get_upgrade_quote(state, user_id, instance_id, target).await {
        Ok(quote) => (200, json!({ "quote": quote })),
        Err(e) => (409, json!({ "error": upgrade_error(&e.message) })),
    })
}

pub async fn upgrade_purchase_action(state: &AppState, user_id: &str, instance_id: &str, raw: &Value) -> crate::error::Result<ActionResult> {
    if let Some(blocked) = pool_vps_blocked(state, user_id, instance_id).await? {
        return Ok(blocked);
    }
    let Some(target) = raw.as_object().and_then(|o| parse_upgrade_plan(o.get("targetPlan"))) else {
        return Ok((400, json!({ "error": "Invalid upgrade request" })));
    };
    // Before the payment: the change could not be applied now.
    if let Some(text) = crate::rescue::refusal(state, instance_id) {
        return Ok((409, json!({ "error": text })));
    }
    match create_upgrade(state, user_id, instance_id, target).await {
        Ok(upgrade) => {
            let change_id = crate::util::str_of(&upgrade, "changeId").to_string();
            let worker = state.clone();
            tokio::spawn(async move {
                if let Err(e) = apply_paid_plan_change(&worker, &change_id).await {
                    tracing::error!("Plan upgrade failed {change_id}: {e}");
                }
            });
            Ok((202, json!({ "ok": true, "status": "applying", "amount": upgrade.get("amount") })))
        }
        Err(e) => {
            let body = purchase_refusal(upgrade_error(&e.message), "/dashboard/billing");
            Ok((409, with_shortfall(state, user_id, &e, body).await))
        }
    }
}

pub async fn storage_quote_action(state: &AppState, user_id: &str, instance_id: &str, blocks: Option<&str>) -> crate::error::Result<ActionResult> {
    if let Some(blocked) = free_vps_blocked(state, user_id, instance_id).await? {
        return Ok(blocked);
    }
    // `blocks || "1"`
    let raw = Value::String(blocks.filter(|b| !b.is_empty()).unwrap_or("1").to_string());
    let Some(parsed) = parse_storage_blocks(&raw) else {
        return Ok((400, json!({ "error": "Choose a valid storage block quantity" })));
    };
    Ok(match get_storage_addon_quote(state, user_id, instance_id, parsed).await {
        Ok(quote) => (200, json!({ "quote": quote })),
        Err(e) => (409, json!({ "error": storage_error(&e.message) })),
    })
}

pub async fn storage_purchase_action(state: &AppState, user_id: &str, instance_id: &str, raw: &Value) -> crate::error::Result<ActionResult> {
    if let Some(blocked) = free_vps_blocked(state, user_id, instance_id).await? {
        return Ok(blocked);
    }
    let Some((blocks, key)) = parse_storage_purchase(raw) else {
        return Ok((400, json!({ "error": "Invalid storage add-on request" })));
    };
    if let Some(text) = crate::rescue::refusal(state, instance_id) {
        return Ok((409, json!({ "error": text })));
    }
    match create_storage_addon(state, user_id, instance_id, blocks, &key).await {
        Ok(result) => Ok((
            if result.status == "queued" { 202 } else { 200 },
            json!({ "ok": true, "changeId": result.change_id, "amount": result.amount, "status": result.status }),
        )),
        Err(e) => {
            let body = purchase_refusal(storage_error(&e.message), "https://dash.kmerhosting.com/?view=credit");
            Ok((409, with_shortfall(state, user_id, &e, body).await))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schemas() {
        assert_eq!(parse_upgrade_plan(Some(&json!("t2g"))), Some("t2g"));
        assert_eq!(parse_upgrade_plan(Some(&json!("free"))), None);
        assert_eq!(parse_storage_blocks(&json!("3")), Some(3.0));
        assert_eq!(parse_storage_blocks(&json!("1e1")), Some(10.0));
        assert_eq!(parse_storage_blocks(&json!("11")), None);
        assert_eq!(parse_storage_blocks(&json!("2.5")), None);
        assert_eq!(parse_storage_purchase(&json!({ "idempotencyKey": "x".repeat(16) })), Some((1.0, "x".repeat(16))));
        assert_eq!(parse_storage_purchase(&json!({ "blocks": null, "idempotencyKey": "x".repeat(16) })), None);
        assert_eq!(parse_storage_purchase(&json!({ "blocks": 2, "idempotencyKey": "short" })), None);
        assert_eq!(upgrade_error("boom"), "Unable to process upgrade");
        assert_eq!(storage_error("Instance not found"), "Instance not found");
    }

    #[test]
    fn a_low_balance_asks_for_a_topup_on_upgrade_and_storage() {
        // create_upgrade returns the raw central refusal, create_storage_addon its own text.
        let upgrade = purchase_refusal(upgrade_error("INSUFFICIENT_CREDIT"), "/dashboard/billing");
        let storage = purchase_refusal(storage_error("Insufficient credit balance"), "/dashboard/billing");
        assert_eq!(upgrade, json!({ "error": "Not enough credit. Add credit to continue.", "needsTopup": true, "billingUrl": "/dashboard/billing" }));
        assert_eq!(upgrade, storage);
        let other = purchase_refusal(upgrade_error("Another upgrade is already in progress"), "/dashboard/billing");
        assert_eq!(other, json!({ "error": "Another upgrade is already in progress", "needsTopup": false, "billingUrl": "/dashboard/billing" }));
    }
}
