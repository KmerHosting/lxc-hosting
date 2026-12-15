//! Helpers shared by renewals, upgrades and storage add-ons (the `insertEvent`,
//! `createPaidDocuments` and `roundMoney` copies in subscriptions.ts and storage-addons.ts).

use serde_json::{Value, json};

use crate::billing::doc_number;
use crate::db::{Db, P};
use crate::email_outbox::{LifecycleEmail, queue_lifecycle_email};
use crate::error::Result;
use crate::params;

/// `Math.round((value + Number.EPSILON) * 100) / 100`
pub fn round_money(value: f64) -> f64 {
    crate::catalog::js_round((value + f64::EPSILON) * 100.0) / 100.0
}

/// `String(date)` of a node-postgres Date on a UTC host, as event keys built from one contain:
/// "Tue Dec 15 2026 10:00:00 GMT+0000 (Coordinated Universal Time)".
pub fn js_date_string(iso: &str) -> String {
    match chrono::DateTime::parse_from_rfc3339(iso) {
        Ok(d) => format!("{} GMT+0000 (Coordinated Universal Time)", d.with_timezone(&chrono::Utc).format("%a %b %d %Y %H:%M:%S")),
        Err(_) => iso.to_string(),
    }
}

/// `new Date(x).toISOString()` (milliseconds, Z).
pub fn iso(value: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(value)
        .map(|d| d.with_timezone(&chrono::Utc).format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string())
        .unwrap_or_else(|_| value.to_string())
}

pub fn ms_of(value: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(value).ok().map(|d| d.timestamp_millis())
}

pub fn iso_ms(ms: i64) -> String {
    crate::db::iso_from_ms(ms)
}

pub struct Email<'a> {
    pub template: &'a str,
    pub subject: String,
    pub payload: Value,
}

pub struct Event<'a> {
    pub user_id: &'a str,
    pub order_id: Option<&'a str>,
    pub instance_id: &'a str,
    pub level: &'a str,
    pub message: String,
    pub key: Option<String>,
    pub metadata: Value,
    pub email: Option<Email<'a>>,
}

/// An event with an idempotency key; the email is queued only when the event is new.
pub async fn insert_event(client: &Db, input: Event<'_>) -> Result<()> {
    let metadata = if input.metadata.is_null() { json!({}) } else { input.metadata };
    let result = client
        .query(
            "insert into public.yts_events (user_id, order_id, instance_id, level, message, metadata, event_key)
     values ($1,$2,$3,$4,$5,$6,$7)
     on conflict (event_key) where event_key is not null do nothing
     returning id",
            params![input.user_id, input.order_id, input.instance_id, input.level, &input.message, P::json(&metadata), input.key.as_deref()],
        )
        .await?;
    if let (Some(_), Some(key), Some(email)) = (result.first(), &input.key, input.email) {
        queue_lifecycle_email(
            client,
            &LifecycleEmail {
                user_id: input.user_id,
                instance_id: Some(input.instance_id),
                event_key: key,
                template: email.template,
                subject: &email.subject,
                payload: email.payload,
            },
        )
        .await?;
    }
    Ok(())
}

pub struct PaidDocuments<'a> {
    pub user_id: &'a str,
    pub order_id: Option<&'a str>,
    /// None leaves the column out (storage add-ons), Some(None) writes null.
    pub plan_change_id: Option<Option<&'a str>>,
    pub amount: f64,
    pub description: String,
    pub key: String,
    pub metadata: Value,
}

/// A paid invoice and receipt with the customer's billing details at that moment.
pub async fn create_paid_documents(client: &Db, input: PaidDocuments<'_>) -> Result<()> {
    let profile = client
        .query(
            r#"select jsonb_build_object(
       'fullName',coalesce(bp.full_name,u.full_name),
       'email',u.email,
       'addressLine1',coalesce(bp.address_line1,''),
       'addressLine2',coalesce(bp.address_line2,''),
       'city',coalesce(bp.city,''),
       'postalCode',coalesce(bp.postal_code,''),
       'country',coalesce(bp.country,u.country)
     ) as "billingSnapshot"
     from public.yts_users u left join public.yts_billing_profiles bp on bp.user_id=u.id
     where u.id=$1"#,
            params![input.user_id],
        )
        .await?;
    let snapshot = profile.first().and_then(|r| r.get("billingSnapshot")).filter(|v| !v.is_null()).cloned().unwrap_or_else(|| json!({}));
    let metadata = if input.metadata.is_null() { json!({}) } else { input.metadata };
    match input.plan_change_id {
        Some(plan_change_id) => {
            client
                .query(
                    "insert into public.yts_billing_documents
      (user_id, order_id, plan_change_id, kind, number, status, amount, description, metadata, idempotency_key, billing_snapshot)
     values
      ($1,$2,$3,'invoice',$4,'paid',$6,$7,$8,$9,$10),
      ($1,$2,$3,'receipt',$5,'paid',$6,$7,$8,$9,$10)
     on conflict (kind, idempotency_key) where idempotency_key is not null do nothing",
                    params![
                        input.user_id,
                        input.order_id,
                        plan_change_id,
                        doc_number("INV"),
                        doc_number("RCT"),
                        input.amount,
                        &input.description,
                        P::json(&metadata),
                        &input.key,
                        P::json(&snapshot)
                    ],
                )
                .await?;
        }
        None => {
            client
                .query(
                    "insert into public.yts_billing_documents
      (user_id,order_id,kind,number,status,amount,description,metadata,idempotency_key,billing_snapshot)
     values
      ($1,$2,'invoice',$3,'paid',$5,$6,$7,$8,$9),
      ($1,$2,'receipt',$4,'paid',$5,$6,$7,$8,$9)
     on conflict (kind,idempotency_key) where idempotency_key is not null do nothing",
                    params![
                        input.user_id,
                        input.order_id,
                        doc_number("INV"),
                        doc_number("RCT"),
                        input.amount,
                        &input.description,
                        P::json(&metadata),
                        &input.key,
                        P::json(&snapshot)
                    ],
                )
                .await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_and_dates() {
        assert_eq!(round_money(1.005), 1.01);
        assert_eq!(round_money(18.0), 18.0);
        assert_eq!(round_money(2.675), 2.68);
        assert_eq!(js_date_string("2026-12-15T10:00:00.000Z"), "Tue Dec 15 2026 10:00:00 GMT+0000 (Coordinated Universal Time)");
        assert_eq!(iso("2026-12-15T10:00:00Z"), "2026-12-15T10:00:00.000Z");
    }
}
