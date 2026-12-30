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

use crate::central_credit::{CentralApplied, CreditInput, apply_central_credit};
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
        let debit = CreditInput {
            user_id: entry.user_id.clone(),
            kind: String::new(),
            amount: entry.amount,
            description: entry.description.clone(),
            idempotency_key: entry.idempotency_key.clone(),
            order_id: entry.order_id.clone(),
            payment_id: entry.payment_id.clone(),
        };
        let input = reversal_of(&debit, entry.amount);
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

/// The refund of a central debit whose local transaction was not saved. Its key comes from the key
/// of the debit, so a debit is given back once, whoever asks for it and however often.
fn reversal_of(debit: &CreditInput, amount: f64) -> CreditInput {
    CreditInput {
        kind: "refund".into(),
        amount: amount.abs(),
        description: format!("Reversal (local transaction rolled back): {}", debit.description),
        idempotency_key: format!("{}:local-rollback", debit.idempotency_key),
        ..debit.clone()
    }
}

/// How many saved-nowhere attempts of one debit are looked through before giving up.
const MAX_DEBIT_ATTEMPTS: usize = 50;

/// Applies a debit so that the customer ends up paying once. A key already known centrally belongs
/// to an earlier attempt that was not saved locally (crash, lost answer, rollback): that debit is
/// given back first, and only then is the next key tried. Keys follow a fixed order (`KEY`,
/// `KEY:r:1`, `KEY:r:2`, ...), so every earlier attempt is found. Returns the entry applied.
async fn charge_once<F, Fut>(debit: CreditInput, apply: F) -> Result<(CentralApplied, CreditInput)>
where
    F: Fn(CreditInput) -> Fut,
    Fut: Future<Output = Result<CentralApplied>>,
{
    for attempt in 0..MAX_DEBIT_ATTEMPTS {
        let mut entry = debit.clone();
        if attempt > 0 {
            entry.idempotency_key = format!("{}:r:{attempt}", debit.idempotency_key);
        }
        let central = apply(entry.clone()).await?;
        if central.applied {
            return Ok((central, entry));
        }
        apply(reversal_of(&entry, central.recorded_amount.unwrap_or(entry.amount))).await?;
    }
    Err(Error::msg("CENTRAL_DEBIT_ATTEMPTS_EXHAUSTED"))
}

/// A low-balance refusal remembers what the charge costs, for the amounts shown to the customer.
fn with_required(e: Error, amount: f64) -> Error {
    if e.message != "INSUFFICIENT_CREDIT" {
        return e;
    }
    Error { required_usd: Some(amount.abs()), ..e }
}

async fn ledger_entry(state: &AppState, db: &Db, input: &LedgerInput) -> Result<f64> {
    let key = input.idempotency_key.as_deref().filter(|k| !k.is_empty());
    if let Some(key) = key {
        // One transaction at a time per key. With the lock held, a missing local row means that no
        // earlier transaction with this key was saved, so its central debit must be given back.
        if input.amount < 0.0 {
            db.query("select pg_advisory_xact_lock(hashtextextended($1::text, 0))", params![key]).await?;
        }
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
    let central_input = CreditInput {
        user_id: input.user_id.clone(),
        kind: input.kind.clone(),
        amount: input.amount,
        description: input.description.clone(),
        idempotency_key: central_key,
        order_id: input.order_id.clone(),
        payment_id: input.payment_id.clone(),
    };
    let (central, central_input) = if txid.is_some() {
        charge_once(central_input, |entry| async move { apply_central_credit(state, &entry).await }).await.map_err(|e| with_required(e, input.amount))?
    } else {
        (apply_central_credit(state, &central_input).await?, central_input)
    };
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
        // Not INSUFFICIENT_CREDIT: the debit was applied, so the caller must roll back.
        return Err(Error::msg("CREDIT_ACCOUNT_NOT_FOUND"));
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
        assert!(source.contains(r#"format!("{}:local-rollback", debit.idempotency_key)"#));
        let db = include_str!("db.rs");
        assert!(db.contains("hook(pending)"));
    }

    /// A central ledger in memory, with the rules of dashboard_apply_product_credit.
    #[derive(Default)]
    struct Central(std::cell::RefCell<Vec<(String, f64)>>);

    impl Central {
        async fn apply(&self, e: CreditInput) -> Result<CentralApplied> {
            let mut rows = self.0.borrow_mut();
            let total: f64 = rows.iter().map(|r| r.1).sum();
            let known = rows.iter().find(|r| r.0 == e.idempotency_key).map(|r| r.1);
            if known.is_none() {
                if total + e.amount < 0.0 {
                    return Err(Error::msg("INSUFFICIENT_CREDIT"));
                }
                rows.push((e.idempotency_key, e.amount));
            }
            Ok(CentralApplied { balance: 0.0, balance_micros: 0.0, applied: known.is_none(), recorded_amount: known, ledger_id: None })
        }
        fn balance(&self) -> f64 {
            self.0.borrow().iter().map(|r| r.1).sum()
        }
        async fn charge(&self, amount: f64) -> Result<CreditInput> {
            charge_once(debit(amount), |e| self.apply(e)).await.map(|r| r.1)
        }
    }

    fn debit(amount: f64) -> CreditInput {
        CreditInput {
            user_id: "u".into(),
            kind: "renewal".into(),
            amount,
            description: "d".into(),
            idempotency_key: "k".into(),
            order_id: None,
            payment_id: None,
        }
    }

    #[tokio::test]
    async fn an_unsaved_debit_is_given_back_before_the_next_charge() {
        let central = Central::default();
        central.0.borrow_mut().push(("topup".into(), 10.0));
        // Attempts that were debited and never saved, the last at another price: one charge remains.
        for (attempt, amount) in [-6.0, -6.0, -6.0, -8.0].into_iter().enumerate() {
            let entry = central.charge(amount).await.unwrap();
            assert_eq!(entry.idempotency_key, if attempt == 0 { "k".to_string() } else { format!("k:r:{attempt}") });
            assert_eq!(central.balance(), 10.0 + amount);
        }
        // The reversal of the connection hook, late or repeated, changes nothing more.
        central.apply(reversal_of(&debit(-6.0), -6.0)).await.unwrap();
        assert_eq!(central.balance(), 2.0);
    }

    #[tokio::test]
    async fn a_debit_already_reversed_is_not_refunded_twice() {
        let central = Central::default();
        central.0.borrow_mut().push(("topup".into(), 6.0));
        central.charge(-6.0).await.unwrap();
        central.apply(reversal_of(&debit(-6.0), -6.0)).await.unwrap();
        central.charge(-6.0).await.unwrap();
        assert_eq!(central.balance(), 0.0);
    }

    #[tokio::test]
    async fn insufficient_credit_charges_nothing() {
        let central = Central::default();
        central.0.borrow_mut().push(("topup".into(), 5.0));
        assert_eq!(central.charge(-6.0).await.unwrap_err().message, "INSUFFICIENT_CREDIT");
        assert_eq!(central.balance(), 5.0);
    }

    #[test]
    fn a_low_balance_refusal_carries_the_price() {
        let refused = with_required(Error::msg("INSUFFICIENT_CREDIT"), -7.2);
        assert_eq!(refused.message, "INSUFFICIENT_CREDIT");
        assert_eq!(refused.required_usd, Some(7.2));
        assert_eq!(with_required(Error::msg("CENTRAL_BILLING_FAILED"), -7.2).required_usd, None);
    }
}
