//! Central KmerHosting credit (src/lib/server/central-credit.ts). The balance lives in the central
//! Dashboard billing function; LXC keeps a mirror in yts_users.credit_balance.

use std::time::Duration;

use serde_json::{Value, json};

use crate::error::{Error, Result};
use crate::state::AppState;

pub const DEFAULT_CENTRAL_BILLING_URL: &str = "https://igihzeyfgwhnuiflamvn.supabase.co/functions/v1/dashboard-billing";

/// Micro-USD per dollar (the central Dashboard scale).
pub const USD_MICROS_PER_DOLLAR: f64 = 1_000_000.0;

/// `KH_CENTRAL_BILLING_URL`, `/dash-billing` rewritten to `/dashboard-billing`.
pub fn central_billing_url(configured: Option<&str>) -> String {
    let url = configured.filter(|s| !s.is_empty()).unwrap_or(DEFAULT_CENTRAL_BILLING_URL);
    for suffix in ["/dash-billing/", "/dash-billing"] {
        if let Some(base) = url.strip_suffix(suffix) {
            return format!("{base}/dashboard-billing");
        }
    }
    url.to_string()
}

pub fn central_entry_type(kind: &str, amount: f64) -> &'static str {
    match kind {
        "topup" => "manual_credit",
        "refund" => "service_refund",
        "adjustment" if amount < 0.0 => "service_debit",
        "adjustment" => "adjustment",
        _ => "service_debit",
    }
}

pub fn central_micros_to_usd(balance_micros: f64) -> Result<f64> {
    if !balance_micros.is_finite() || balance_micros < 0.0 {
        return Err(Error::msg("INVALID_CENTRAL_BILLING_BALANCE"));
    }
    Ok(balance_micros / USD_MICROS_PER_DOLLAR)
}

pub fn usd_to_central_micros(amount: f64) -> Result<i64> {
    let micros = crate::catalog::js_round(amount * USD_MICROS_PER_DOLLAR);
    if !amount.is_finite() || !micros.is_finite() || micros.abs() > 9_007_199_254_740_991.0 || micros == 0.0 {
        return Err(Error::msg("INVALID_CENTRAL_BILLING_AMOUNT"));
    }
    Ok(micros as i64)
}

async fn central_request(state: &AppState, body: Value) -> Result<Value> {
    let key = crate::config::env("KH_CENTRAL_BILLING_KEY").unwrap_or_default();
    if key.is_empty() {
        return Err(Error::msg("CENTRAL_BILLING_UNCONFIGURED"));
    }
    let url = central_billing_url(crate::config::env("KH_CENTRAL_BILLING_URL").as_deref());
    let response = state
        .http
        .post(url)
        .header("content-type", "application/json")
        .header("x-kmerhosting-service-key", key)
        .body(body.to_string())
        .send()
        .await
        .map_err(|e| Error::msg(format!("fetch failed: {e}")))?;
    let ok = response.status().is_success();
    let payload: Value = response.json().await.unwrap_or_else(|_| json!({}));
    if !ok {
        let code = payload.pointer("/error/code").and_then(Value::as_str).unwrap_or("");
        return Err(Error::msg(match code {
            "insufficient_central_credit" => "INSUFFICIENT_CREDIT".to_string(),
            "central_identity_not_linked" => "CENTRAL_IDENTITY_NOT_LINKED".to_string(),
            "" => "CENTRAL_BILLING_FAILED".to_string(),
            other => format!("CENTRAL_BILLING_{other}"),
        }));
    }
    Ok(payload)
}

fn micros_of(payload: &Value) -> f64 {
    crate::util::number_or_zero(payload.get("balanceMicros").unwrap_or(&Value::Null))
}

pub struct CentralBalance {
    pub balance: f64,
    pub balance_micros: f64,
    pub updated_at: Option<String>,
}

pub async fn get_central_credit_balance(state: &AppState, user_id: &str) -> Result<CentralBalance> {
    let payload = central_request(state, json!({ "product": "lxc", "externalUserId": user_id, "action": "balance" })).await?;
    let balance_micros = micros_of(&payload);
    Ok(CentralBalance {
        balance: central_micros_to_usd(balance_micros)?,
        balance_micros,
        updated_at: payload.get("updatedAt").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string),
    })
}

/// How long a refusal waits for the balance before it is answered without the amounts.
const BALANCE_READ_TIMEOUT: Duration = Duration::from_secs(5);

/// Adds `requiredUsd`, `balanceUsd` and `missingUsd` to the answer of a low-balance refusal. A
/// balance that can't be read leaves the answer as it is. This calls the central Dashboard: roll
/// back and release the database connection first.
pub async fn with_shortfall(state: &AppState, user_id: &str, refusal: &Error, mut body: Value) -> Value {
    let Some(required) = refusal.required_usd else { return body };
    match tokio::time::timeout(BALANCE_READ_TIMEOUT, get_central_credit_balance(state, user_id)).await {
        Ok(Ok(credit)) => add_shortfall(&mut body, required, credit.balance),
        Ok(Err(e)) => tracing::warn!("Balance of a low-balance refusal not read: {e}"),
        Err(_) => tracing::warn!("Balance of a low-balance refusal not read: timeout"),
    }
    body
}

fn add_shortfall(body: &mut Value, required: f64, balance: f64) {
    let Some(map) = body.as_object_mut() else { return };
    // In whole micro-USD, so 7.2 - 1.1 stays 6.1.
    let micros = |usd: f64| crate::catalog::js_round(usd * USD_MICROS_PER_DOLLAR);
    let missing = (micros(required) - micros(balance)).max(0.0) / USD_MICROS_PER_DOLLAR;
    map.insert("requiredUsd".into(), crate::util::num(required));
    map.insert("balanceUsd".into(), crate::util::num(balance));
    map.insert("missingUsd".into(), crate::util::num(missing));
}

#[derive(Debug, Clone)]
pub struct CreditInput {
    pub user_id: String,
    pub kind: String,
    pub amount: f64,
    pub description: String,
    pub idempotency_key: String,
    pub order_id: Option<String>,
    pub payment_id: Option<String>,
}

pub struct CentralApplied {
    pub balance: f64,
    pub balance_micros: f64,
    pub applied: bool,
    /// Not applied: the amount recorded by the first request with this key, when it is told.
    pub recorded_amount: Option<f64>,
    pub ledger_id: Option<String>,
}

pub async fn apply_central_credit(state: &AppState, input: &CreditInput) -> Result<CentralApplied> {
    let amount_micros = usd_to_central_micros(input.amount)?;
    let order_id = input.order_id.as_deref().filter(|s| !s.is_empty());
    let payment_id = input.payment_id.as_deref().filter(|s| !s.is_empty());
    let payload = central_request(
        state,
        json!({
            "product": "lxc",
            "externalUserId": input.user_id,
            "amountMicros": amount_micros,
            "entryType": central_entry_type(&input.kind, input.amount),
            "idempotencyKey": input.idempotency_key,
            "sourceReference": order_id.or(payment_id).unwrap_or(&input.idempotency_key),
            "description": input.description,
            "metadata": { "orderId": order_id, "paymentId": payment_id, "product": "lxc" },
        }),
    )
    .await?;
    let balance_micros = micros_of(&payload);
    Ok(CentralApplied {
        balance: central_micros_to_usd(balance_micros)?,
        balance_micros,
        applied: payload.get("applied") != Some(&Value::Bool(false)),
        recorded_amount: payload.get("amountMicros").and_then(Value::as_f64).map(|m| m / USD_MICROS_PER_DOLLAR),
        ledger_id: payload.get("ledgerId").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_and_conversions() {
        assert_eq!(central_billing_url(Some("https://x.test/functions/v1/dash-billing/")), "https://x.test/functions/v1/dashboard-billing");
        assert_eq!(central_billing_url(None), DEFAULT_CENTRAL_BILLING_URL);
        assert_eq!(usd_to_central_micros(12.5).unwrap(), 12_500_000);
        assert_eq!(usd_to_central_micros(-0.01).unwrap(), -10_000);
        assert!(usd_to_central_micros(0.0).is_err());
        assert_eq!(central_micros_to_usd(2_500_000.0).unwrap(), 2.5);
        assert!(central_micros_to_usd(-1.0).is_err());
        assert_eq!(central_entry_type("adjustment", -1.0), "service_debit");
        assert_eq!(central_entry_type("renewal", -1.0), "service_debit");
        assert_eq!(central_entry_type("topup", 1.0), "manual_credit");
    }

    #[test]
    fn shortfall_is_added_next_to_the_existing_fields() {
        let mut body = json!({ "error": "Not enough credit. Add credit to continue.", "needsTopup": true });
        add_shortfall(&mut body, 7.2, 1.1);
        assert_eq!(
            body,
            json!({ "error": "Not enough credit. Add credit to continue.", "needsTopup": true, "requiredUsd": 7.2, "balanceUsd": 1.1, "missingUsd": 6.1 })
        );
        // Whole amounts are plain integers, and a balance topped up meanwhile leaves nothing missing.
        let mut body = json!({});
        add_shortfall(&mut body, 1.0, 5.0);
        assert_eq!(body, json!({ "requiredUsd": 1, "balanceUsd": 5, "missingUsd": 0 }));
    }
}
