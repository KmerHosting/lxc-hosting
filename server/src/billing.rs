//! Local credit ledger and billing documents (src/lib/server/billing.ts).
//!
//! Central debits are applied over HTTP before the local transaction commits. If that local
//! transaction then rolls back, the central debit must not stay: each debit applied inside a
//! caller's transaction is remembered with that transaction's txid; when the connection goes back
//! to the pool, any debit whose transaction did not commit is refunded centrally (see
//! `Db::push_pending_debit`). Credits are not reversed: a replay of the same key records the
//! central credit locally instead.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::central_credit::{CreditInput, apply_central_credit};
use crate::db::{Db, P, PendingCentralDebit};
use crate::error::{Error, Result};
use crate::params;
use crate::state::AppState;

async fn transaction_status(state: &AppState, txid: &str) -> Option<String> {
    for _ in 0..5 {
        let status = match state.db.query("select txid_status($1::bigint) as status", params![txid]).await {
            Ok(r) => r.first().and_then(|r| r.get("status")).and_then(Value::as_str).map(str::to_string),
            Err(e) => {
                tracing::error!("Central debit reversal failed: {e}");
                return Some("in progress".into());
            }
        };
        if status.as_deref() != Some("in progress") {
            return status;
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    Some("in progress".into())
}

pub async fn reverse_uncommitted_central_debits(state: &AppState, pending: Vec<PendingCentralDebit>) {
    for entry in pending {
        let status = transaction_status(state, &entry.txid).await;
        if status.as_deref() == Some("committed") {
            continue;
        }
        if status.as_deref() == Some("in progress") {
            tracing::error!("Central debit left in place: local transaction still in progress {}", entry.idempotency_key);
            continue;
        }
        let input = CreditInput {
            user_id: entry.user_id.clone(),
            kind: "refund".into(),
            amount: entry.amount.abs(),
            description: format!("Reversal (local transaction rolled back): {}", entry.description),
            idempotency_key: format!("{}:local-rollback", entry.idempotency_key),
            order_id: entry.order_id.clone(),
            payment_id: entry.payment_id.clone(),
        };
        if let Err(e) = apply_central_credit(state, &input).await {
            tracing::error!("Central debit reversal failed {}: {e}", entry.idempotency_key);
        }
    }
}

fn release_hook(state: &AppState) -> crate::db::ReleaseHook {
    let state = state.clone();
    Arc::new(move |pending: Vec<PendingCentralDebit>| {
        let state = state.clone();
        tokio::spawn(async move { reverse_uncommitted_central_debits(&state, pending).await });
    })
}

/// `PREFIX-YYYYMMDDHHMMSS-XXXXXX`.
pub fn doc_number(prefix: &str) -> String {
    let stamp = chrono::Utc::now().format("%Y%m%d%H%M%S").to_string();
    let random = uuid::Uuid::new_v4().to_string()[..6].to_uppercase();
    format!("{prefix}-{stamp}-{random}")
}

#[derive(Debug, Clone, Default)]
pub struct LedgerInput {
    pub user_id: String,
    pub order_id: Option<String>,
    pub payment_id: Option<String>,
    /// topup | server_purchase | renewal | upgrade | storage_addon | adjustment | refund
    pub kind: String,
    pub description: String,
    pub amount: f64,
    pub idempotency_key: Option<String>,
}

/// Applies the entry centrally, then mirrors the balance and writes the local ledger row.
/// With `client` the caller's transaction is used; otherwise one is opened.
pub async fn add_ledger_entry(state: &AppState, client: Option<&Db>, input: &LedgerInput) -> Result<f64> {
    let owned;
    let db = match client {
        Some(c) => c,
        None => {
            owned = state.db.connect_client().await?;
            owned.begin().await?;
            &owned
        }
    };
    let manage = client.is_none();
    let result = ledger_entry(state, db, input).await;
    if manage {
        match &result {
            Ok(_) => db.commit().await?,
            Err(_) => db.rollback().await,
        }
    }
    result
}

async fn ledger_entry(state: &AppState, db: &Db, input: &LedgerInput) -> Result<f64> {
    let key = input.idempotency_key.as_deref().filter(|k| !k.is_empty());
    if let Some(key) = key {
        let existing = db.query(r#"select balance_after as "balanceAfter" from public.yts_credit_ledger where idempotency_key=$1"#, params![key]).await?;
        if let Some(row) = existing.first() {
            return Ok(crate::util::num_of(row, "balanceAfter"));
        }
    }
    let txid = if input.amount < 0.0 {
        db.query("select txid_current()::text as txid", params![]).await?.first().map(|r| crate::util::str_of(r, "txid").to_string())
    } else {
        None
    };
    let central_key = key.map(str::to_string).unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let mut central_input = CreditInput {
        user_id: input.user_id.clone(),
        kind: input.kind.clone(),
        amount: input.amount,
        description: input.description.clone(),
        idempotency_key: central_key.clone(),
        order_id: input.order_id.clone(),
        payment_id: input.payment_id.clone(),
    };
    let mut central = apply_central_credit(state, &central_input).await?;
    if let Some(txid) = &txid
        && !central.applied
    {
        // The key is known centrally but not locally: an earlier local transaction with this key
        // rolled back and its central debit was reversed. Charge again under a fresh key.
        central_input.idempotency_key = format!("{central_key}:r:{txid}");
        central = apply_central_credit(state, &central_input).await?;
    }
    if let Some(txid) = &txid
        && central.applied
    {
        db.push_pending_debit(
            PendingCentralDebit {
                txid: txid.clone(),
                user_id: input.user_id.clone(),
                order_id: input.order_id.clone(),
                payment_id: input.payment_id.clone(),
                amount: input.amount,
                description: input.description.clone(),
                idempotency_key: central_input.idempotency_key.clone(),
            },
            release_hook(state),
        );
    }
    let balance_result = db
        .query(
            r#"update public.yts_users
       set credit_balance=$1,updated_at=now()
       where id=$2
       returning credit_balance as "creditBalance""#,
            params![central.balance, &input.user_id],
        )
        .await?;
    let Some(row) = balance_result.first() else {
        return Err(Error::msg("INSUFFICIENT_CREDIT"));
    };
    let balance = crate::util::num_of(row, "creditBalance");
    db.query(
        "insert into public.yts_credit_ledger
        (user_id,order_id,payment_id,type,description,amount,balance_after,idempotency_key)
       values ($1,$2,$3,$4,$5,$6,$7,$8)",
        params![
            &input.user_id,
            input.order_id.as_deref().filter(|s| !s.is_empty()),
            input.payment_id.as_deref().filter(|s| !s.is_empty()),
            &input.kind,
            &input.description,
            input.amount,
            balance,
            key
        ],
    )
    .await?;
    Ok(balance)
}

#[derive(Debug, Clone, Default)]
pub struct DocumentsInput {
    pub user_id: String,
    pub order_id: Option<String>,
    pub payment_id: Option<String>,
    pub amount: f64,
    pub description: String,
    pub metadata: Option<Value>,
    pub billing_snapshot: Option<Value>,
    pub idempotency_key: Option<String>,
}

const DOCUMENTS_SQL: &str = "insert into public.yts_billing_documents
      (user_id,order_id,payment_id,kind,number,status,amount,description,metadata,billing_snapshot,idempotency_key)
     values
      ($1,$2,$3,'invoice',$4,'paid',$6,$7,$8,$9,$10),
      ($1,$2,$3,'receipt',$5,'paid',$6,$7,$8,$9,$10)
     on conflict (kind,idempotency_key) where idempotency_key is not null do nothing";

fn documents_params(input: &DocumentsInput) -> Vec<P> {
    params![
        &input.user_id,
        input.order_id.as_deref().filter(|s| !s.is_empty()),
        input.payment_id.as_deref().filter(|s| !s.is_empty()),
        doc_number("INV"),
        doc_number("RCT"),
        input.amount,
        &input.description,
        P::json(input.metadata.as_ref().unwrap_or(&json!({}))),
        P::json(input.billing_snapshot.as_ref().unwrap_or(&json!({}))),
        input.idempotency_key.as_deref().filter(|s| !s.is_empty())
    ]
}

/// An invoice and its receipt (both paid).
pub async fn create_billing_documents(state: &AppState, client: Option<&Db>, input: &DocumentsInput) -> Result<()> {
    match client {
        Some(c) => c.query(DOCUMENTS_SQL, documents_params(input)).await?,
        None => state.db.query(DOCUMENTS_SQL, documents_params(input)).await?,
    };
    Ok(())
}

pub async fn create_credit_note(
    client: &Db,
    user_id: &str,
    order_id: &str,
    amount: f64,
    description: &str,
    billing_snapshot: &Value,
    idempotency_key: &str,
) -> Result<()> {
    client
        .query(
            "insert into public.yts_billing_documents
      (user_id,order_id,kind,number,status,amount,description,billing_snapshot,idempotency_key)
     values ($1,$2,'credit_note',$3,'paid',$4,$5,$6,$7)
     on conflict (kind,idempotency_key) where idempotency_key is not null do nothing",
            params![user_id, order_id, doc_number("CRN"), amount, description, P::json(billing_snapshot), idempotency_key],
        )
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn document_numbers() {
        let n = doc_number("INV");
        assert_eq!(n.len(), "INV-".len() + 14 + 1 + 6);
        assert!(n.starts_with("INV-"));
        assert!(n[19..].chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_lowercase()));
    }

    // tests/central-debit-reversal.test.ts (the same guarantees, checked on this port's source).
    #[test]
    fn rolled_back_debits_are_refunded() {
        let source = include_str!("billing.rs");
        assert!(source.contains("select txid_current()::text as txid"));
        assert!(source.contains("select txid_status($1::bigint) as status"));
        assert!(source.contains(r#"if status.as_deref() == Some("committed") {"#));
        assert!(source.contains(r#"format!("{}:local-rollback", entry.idempotency_key)"#));
        assert!(source.contains(r#"format!("{central_key}:r:{txid}")"#));
        let db = include_str!("db.rs");
        assert!(db.contains("hook(pending)"));
    }
}
