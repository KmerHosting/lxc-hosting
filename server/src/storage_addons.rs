//! Paid storage add-ons (src/lib/server/storage-addons.ts): 30 GB blocks, prorated, applied by
//! resizing the root disk. A failure after a resize that could not be reverted is never refunded
//! automatically; it waits for support reconciliation.

use serde_json::{Value, json};

use crate::billing::{LedgerInput, add_ledger_entry};
use crate::billing_events::{Event, PaidDocuments, create_paid_documents, insert_event, ms_of, round_money};
use crate::capacity::assert_storage_addon_capacity;
use crate::db::Db;
use crate::error::{Error, Result};
use crate::lxd::resize_instance_root_disk;
use crate::params;
use crate::state::AppState;
use crate::util::{num_of, str_of};

pub const STORAGE_ADDON_GB_PER_BLOCK: i64 = 30;
pub const STORAGE_ADDON_MONTHLY_PRICE: f64 = 1.0;
pub const STORAGE_ADDON_MAX_BLOCKS: i64 = 10;

pub fn storage_addon_period_price(blocks: i64, months: i64) -> Result<f64> {
    if !(0..=STORAGE_ADDON_MAX_BLOCKS).contains(&blocks) {
        return Err(Error::msg("Invalid storage add-on blocks"));
    }
    if ![1, 3, 6, 12].contains(&months) {
        return Err(Error::msg("Invalid storage add-on billing period"));
    }
    Ok(round_money(blocks as f64 * STORAGE_ADDON_MONTHLY_PRICE * months as f64))
}

pub fn storage_addon_prorated_price(blocks: i64, months: i64, fraction: f64) -> Result<f64> {
    if !fraction.is_finite() || !(0.0..=1.0).contains(&fraction) {
        return Err(Error::msg("Invalid storage add-on proration"));
    }
    let full = storage_addon_period_price(blocks, months)?;
    Ok(if full == 0.0 { 0.0 } else { round_money(full * fraction).max(0.01) })
}

/// `YTS_CHECKOUT_STORAGE_ENABLED=1`: extra storage can be chosen in the order form. Off until the
/// column `yts_orders.storage_addon_blocks` exists.
pub fn checkout_storage_enabled() -> bool {
    crate::config::env("YTS_CHECKOUT_STORAGE_ENABLED").as_deref() == Some("1")
}

/// What an order costs: the plan (discounts already taken off) plus its storage at the full price.
/// Without storage it is the plan amount, untouched.
pub fn order_total(plan_amount: f64, blocks: i64, months: i64) -> Result<f64> {
    if blocks == 0 {
        return Ok(plan_amount);
    }
    Ok(round_money(plan_amount + storage_addon_period_price(blocks, months)?))
}

/// The storage in the texts of an order, worded as in those of a renewal; empty without storage.
pub fn storage_suffix(blocks: i64) -> String {
    if blocks == 0 { String::new() } else { format!(" + {} GB storage", blocks * STORAGE_ADDON_GB_PER_BLOCK) }
}

fn int(v: &Value, key: &str) -> i64 {
    v.get(key).and_then(|x| x.as_i64().or_else(|| x.as_f64().map(|f| f as i64))).unwrap_or(0)
}

pub struct StorageQuote {
    pub row: Value,
    pub target_blocks: i64,
    pub amount: f64,
    pub fraction: f64,
}

async fn load_storage_addon(client: &Db, user_id: &str, instance_id: &str, blocks: f64, lock: bool) -> Result<StorageQuote> {
    if blocks.fract() != 0.0 || !(1.0..=STORAGE_ADDON_MAX_BLOCKS as f64).contains(&blocks) {
        return Err(Error::msg("Choose between 1 and 10 storage blocks"));
    }
    let blocks = blocks as i64;
    let result = client
        .query(
            &format!(
                r#"select i.id as "instanceId",i.user_id as "userId",i.order_id as "orderId",
            i.lxd_name as "lxdName",i.hostname,i.billing_status as "billingStatus",
            i.auto_renew as "autoRenew",i.plan_code as "planCode",p.name as "planName",p.disk_gb as "baseDiskGb",
            i.storage_addon_blocks as "storageAddonBlocks",
            i.billing_cycle_started_at as "periodStartedAt",i.renews_at as "periodEndsAt",
            i.billing_months as "billingMonths"
       from public.yts_instances i
       join public.yts_plans p on p.code=i.plan_code
       where i.id=$1 and i.user_id=$2 and i.status <> 'deleted'
       {}"#,
                if lock { "for update of i" } else { "" }
            ),
            params![instance_id, user_id],
        )
        .await?;
    let row = result.into_first().ok_or_else(|| Error::msg("Instance not found"))?;
    if str_of(&row, "planCode") == "free" {
        return Err(Error::msg("Extra storage is for paid plans"));
    }
    if str_of(&row, "billingStatus") != "active" || !row.get("autoRenew").is_some_and(crate::util::truthy) {
        return Err(Error::msg("Restore active automatic renewal before adding storage"));
    }
    let target_blocks = int(&row, "storageAddonBlocks") + blocks;
    if target_blocks > STORAGE_ADDON_MAX_BLOCKS {
        return Err(Error::msg(format!("A server can have at most {} GB of extra storage", STORAGE_ADDON_MAX_BLOCKS * STORAGE_ADDON_GB_PER_BLOCK)));
    }
    let start = ms_of(str_of(&row, "periodStartedAt")).unwrap_or(0);
    let end = ms_of(str_of(&row, "periodEndsAt")).unwrap_or(0);
    let now = crate::util::now_ms();
    if end <= now {
        return Err(Error::msg("Renew the current server before adding storage"));
    }
    let fraction = ((end - now) as f64 / ((end - start).max(1)) as f64).clamp(0.0, 1.0);
    let amount = storage_addon_prorated_price(blocks, int(&row, "billingMonths"), fraction)?;
    Ok(StorageQuote { row, target_blocks, amount, fraction })
}

pub async fn get_storage_addon_quote(state: &AppState, user_id: &str, instance_id: &str, blocks: f64) -> Result<Value> {
    let client = state.db.connect_client().await?;
    let q = load_storage_addon(&client, user_id, instance_id, blocks, false).await?;
    let base = int(&q.row, "baseDiskGb");
    let current = int(&q.row, "storageAddonBlocks");
    let months = int(&q.row, "billingMonths");
    Ok(json!({
        "gbPerBlock": STORAGE_ADDON_GB_PER_BLOCK,
        "monthlyPricePerBlock": 1,
        "blocks": blocks as i64,
        "currentBlocks": current,
        "targetBlocks": q.target_blocks,
        "currentStorageGb": base + current * STORAGE_ADDON_GB_PER_BLOCK,
        "totalStorageGb": base + q.target_blocks * STORAGE_ADDON_GB_PER_BLOCK,
        "amount": q.amount,
        "remainingFraction": q.fraction,
        "renewsAt": q.row.get("periodEndsAt"),
        "billingMonths": months,
        "nextRenewalStorageAddonAmount": storage_addon_period_price(q.target_blocks, months)?,
    }))
}

pub struct StorageResult {
    pub change_id: String,
    pub amount: f64,
    pub status: String,
}

pub async fn create_storage_addon(state: &AppState, user_id: &str, instance_id: &str, blocks: f64, idempotency_key: &str) -> Result<StorageResult> {
    let key_len = crate::zod::len16(idempotency_key);
    if !(16..=200).contains(&key_len) {
        return Err(Error::msg("Invalid storage add-on request"));
    }
    let client = state.db.connect_client().await?;
    client.begin().await?;
    let created: Result<std::result::Result<(String, f64), StorageResult>> = async {
        let replay = client
            .query(
                "select id,amount,status
       from public.yts_storage_addon_changes
       where user_id=$1 and idempotency_key=$2",
                params![user_id, idempotency_key],
            )
            .await?;
        if let Some(r) = replay.first() {
            return Ok(Err(StorageResult { change_id: str_of(r, "id").into(), amount: num_of(r, "amount"), status: str_of(r, "status").into() }));
        }
        let quote = load_storage_addon(&client, user_id, instance_id, blocks, true).await?;
        let blocks = blocks as i64;
        let active = client
            .query(
                "select id,status from public.yts_storage_addon_changes
       where instance_id=$1 and status in ('paid','applying','failed') limit 1",
                params![instance_id],
            )
            .await?;
        if let Some(a) = active.first() {
            if str_of(a, "status") == "failed" {
                return Err(Error::msg("This server has a storage change that requires support reconciliation"));
            }
            return Err(Error::msg("Another storage change is already in progress"));
        }
        assert_storage_addon_capacity(&client, instance_id, (blocks * STORAGE_ADDON_GB_PER_BLOCK) as f64).await?;
        let amount = quote.amount;
        let order_id = quote.row.get("orderId").and_then(Value::as_str).map(str::to_string);
        let change = client
            .query(
                "insert into public.yts_storage_addon_changes
        (user_id,instance_id,blocks_added,previous_blocks,target_blocks,gb_added,
         monthly_price,amount,remaining_fraction,status,idempotency_key)
       values ($1,$2,$3,$4,$5,$6,$7,$8,$9,'paid',$10)
       returning id",
                params![
                    user_id,
                    instance_id,
                    blocks,
                    int(&quote.row, "storageAddonBlocks"),
                    quote.target_blocks,
                    blocks * STORAGE_ADDON_GB_PER_BLOCK,
                    STORAGE_ADDON_MONTHLY_PRICE,
                    amount,
                    quote.fraction,
                    idempotency_key
                ],
            )
            .await?;
        let change_id = change.first().map(|r| str_of(r, "id").to_string()).unwrap_or_default();
        add_ledger_entry(
            state,
            Some(&client),
            &LedgerInput {
                user_id: user_id.into(),
                order_id: order_id.clone(),
                kind: "storage_addon".into(),
                description: format!("LXC storage add-on (+{} GB)", blocks * STORAGE_ADDON_GB_PER_BLOCK),
                amount: -amount,
                idempotency_key: Some(format!("storage-addon:{idempotency_key}")),
                ..Default::default()
            },
        )
        .await?;
        insert_event(
            &client,
            Event {
                user_id,
                order_id: order_id.as_deref(),
                instance_id,
                level: "info",
                message: format!("Paid storage add-on queued (+{} GB)", blocks * STORAGE_ADDON_GB_PER_BLOCK),
                key: Some(format!("storage-addon-created:{change_id}")),
                metadata: json!({ "blocks": blocks, "targetBlocks": quote.target_blocks, "amount": amount, "gbAdded": blocks * STORAGE_ADDON_GB_PER_BLOCK }),
                email: None,
            },
        )
        .await?;
        Ok(Ok((change_id, amount)))
    }
    .await;
    let (change_id, amount) = match created {
        Ok(Ok(v)) => {
            client.commit().await?;
            v
        }
        Ok(Err(replay)) => {
            client.commit().await?;
            return Ok(replay);
        }
        Err(e) => {
            client.rollback().await;
            if e.message == "INSUFFICIENT_CREDIT" {
                return Err(Error { message: "Insufficient credit balance".into(), ..e });
            }
            return Err(e);
        }
    };
    drop(client);
    apply_paid_storage_addon(state, &change_id).await;
    let result = state
        .db
        .query(
            r#"select status,error_message as "errorMessage"
     from public.yts_storage_addon_changes where id=$1"#,
            params![&change_id],
        )
        .await?;
    let row = result.first().cloned().unwrap_or(Value::Null);
    match str_of(&row, "status") {
        "completed" => Ok(StorageResult { change_id, amount, status: "completed".into() }),
        "paid" | "applying" => Ok(StorageResult { change_id, amount, status: "queued".into() }),
        _ => Err(Error::msg(
            row.get("errorMessage")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(|s| crate::customer_text::public_error(s, crate::customer_text::STORAGE_FAILED))
                .unwrap_or_else(|| "Unable to apply storage add-on".into()),
        )),
    }
}

/// Applies a paid change; returns missing | completed | refunded | failed | queued.
pub async fn apply_paid_storage_addon(state: &AppState, change_id: &str) -> String {
    match apply_inner(state, change_id).await {
        Ok(s) => s,
        Err(e) => {
            tracing::error!("Storage add-on apply failed {change_id}: {e}");
            "failed".into()
        }
    }
}

async fn apply_inner(state: &AppState, change_id: &str) -> Result<String> {
    let result = state
        .db
        .query(
            r#"select c.id,c.user_id as "userId",c.instance_id as "instanceId",
            i.order_id as "orderId",i.lxd_name as "lxdName",i.hostname,
            p.disk_gb as "baseDiskGb",c.previous_blocks as "previousBlocks",
            c.target_blocks as "targetBlocks",c.gb_added as "gbAdded",c.amount,c.status,
            c.updated_at as "updatedAt"
       from public.yts_storage_addon_changes c
       join public.yts_instances i on i.id=c.instance_id
       join public.yts_plans p on p.code=i.plan_code
       where c.id=$1"#,
            params![change_id],
        )
        .await?;
    let Some(change) = result.into_first() else { return Ok("missing".into()) };
    let status = str_of(&change, "status").to_string();
    if status == "completed" {
        return Ok(status);
    }
    if status == "refunded" || status == "failed" {
        return Ok(status);
    }
    let updated = ms_of(str_of(&change, "updatedAt"));
    let stale_applying = status == "applying" && updated.is_some_and(|u| u <= crate::util::now_ms() - 10 * 60_000);
    if status == "applying" && !stale_applying {
        return Ok("queued".into());
    }
    if status != "paid" && !stale_applying {
        return Ok("queued".into());
    }
    let instance_id = str_of(&change, "instanceId").to_string();
    let Some(_guard) = state.instance_operation(&instance_id) else { return Ok("queued".into()) };
    let id = str_of(&change, "id").to_string();
    let user_id = str_of(&change, "userId").to_string();
    let order_id = change.get("orderId").and_then(Value::as_str).map(str::to_string);
    let lxd_name = str_of(&change, "lxdName").to_string();
    let amount = num_of(&change, "amount");
    let gb_added = int(&change, "gbAdded");
    let base = num_of(&change, "baseDiskGb");
    let previous_gb = (base + (int(&change, "previousBlocks") * STORAGE_ADDON_GB_PER_BLOCK) as f64) as i64;
    let target_blocks = int(&change, "targetBlocks");
    let target_gb = (base + (target_blocks * STORAGE_ADDON_GB_PER_BLOCK) as f64) as i64;
    let mut runtime_resized = false;
    let host = crate::hosts::for_instance_id(&state.db, &instance_id).await?;

    let applied: Result<Option<String>> = async {
        let claimed = state
            .db
            .query(
                "update public.yts_storage_addon_changes
       set status='applying',updated_at=now()
       where id=$1
         and (
           status='paid'
           or (status='applying' and updated_at <= now() - interval '10 minutes')
         )
       returning id",
                params![&id],
            )
            .await?;
        if claimed.first().is_none() {
            return Ok(Some("queued".into()));
        }
        resize_instance_root_disk(&host, &lxd_name, target_gb).await?;
        runtime_resized = true;
        let client = state.db.connect_client().await?;
        client.begin().await?;
        let committed: Result<()> = async {
            client.query("update public.yts_instances set storage_addon_blocks=$1,updated_at=now() where id=$2", params![target_blocks, &instance_id]).await?;
            client
                .query(
                    "update public.yts_storage_addon_changes
         set status='completed',completed_at=now(),updated_at=now(),error_message=null
         where id=$1",
                    params![&id],
                )
                .await?;
            create_paid_documents(
                &client,
                PaidDocuments {
                    user_id: &user_id,
                    order_id: order_id.as_deref(),
                    plan_change_id: None,
                    amount,
                    description: format!("LXC storage add-on (+{gb_added} GB)"),
                    key: format!("storage-addon:{id}"),
                    metadata: json!({ "instanceId": instance_id, "gbAdded": gb_added, "targetStorageGb": target_gb, "storageAddonBlocks": target_blocks }),
                },
            )
            .await?;
            insert_event(
                &client,
                Event {
                    user_id: &user_id,
                    order_id: order_id.as_deref(),
                    instance_id: &instance_id,
                    level: "info",
                    message: format!("Storage expanded to {target_gb} GB"),
                    key: Some(format!("storage-addon-completed:{id}")),
                    metadata: json!({ "gbAdded": gb_added, "targetStorageGb": target_gb, "amount": amount }),
                    email: None,
                },
            )
            .await?;
            Ok(())
        }
        .await;
        match committed {
            Ok(()) => {
                client.commit().await?;
                Ok(None)
            }
            Err(e) => {
                client.rollback().await;
                Err(e)
            }
        }
    }
    .await;
    let original_error = match applied {
        Ok(Some(s)) => return Ok(s),
        Ok(None) => return Ok("completed".into()),
        Err(e) => e.message,
    };
    let mut runtime_rollback_succeeded = !runtime_resized;
    if runtime_resized {
        match resize_instance_root_disk(&host, &lxd_name, previous_gb).await {
            Ok(()) => runtime_rollback_succeeded = true,
            Err(e) => tracing::error!("Storage add-on rollback failed {id}: {e}"),
        }
    }
    let client = state.db.connect_client().await?;
    client.begin().await?;
    let recovered: Result<()> = async {
        let locked = client.query("select status from public.yts_storage_addon_changes where id=$1 for update", params![&id]).await?;
        if locked.first().map(|r| str_of(r, "status")) == Some("applying") {
            if runtime_rollback_succeeded {
                add_ledger_entry(
                    state,
                    Some(&client),
                    &LedgerInput {
                        user_id: user_id.clone(),
                        order_id: order_id.clone(),
                        kind: "refund".into(),
                        description: "Refund for failed LXC storage add-on".into(),
                        amount,
                        idempotency_key: Some(format!("storage-addon-refund:{id}")),
                        ..Default::default()
                    },
                )
                .await?;
                client
                    .query(
                        "update public.yts_storage_addon_changes
             set status='refunded',error_message=$2,updated_at=now()
             where id=$1",
                        params![&id, &original_error],
                    )
                    .await?;
                insert_event(
                    &client,
                    Event {
                        user_id: &user_id,
                        order_id: order_id.as_deref(),
                        instance_id: &instance_id,
                        level: "error",
                        message: "Storage add-on failed and was refunded to account credit".into(),
                        key: Some(format!("storage-addon-refunded:{id}")),
                        metadata: json!({ "amount": amount, "error": original_error }),
                        email: None,
                    },
                )
                .await?;
            } else {
                let reconciliation = format!("Storage resize may have been applied but state commit failed: {original_error}");
                client
                    .query(
                        "update public.yts_storage_addon_changes
             set status='failed',error_message=$2,updated_at=now()
             where id=$1",
                        params![&id, reconciliation],
                    )
                    .await?;
                insert_event(
                    &client,
                    Event {
                        user_id: &user_id,
                        order_id: order_id.as_deref(),
                        instance_id: &instance_id,
                        level: "error",
                        message: "Storage add-on requires manual reconciliation; no automatic refund was issued".into(),
                        key: Some(format!("storage-addon-reconcile:{id}")),
                        metadata: json!({ "amount": amount, "targetStorageGb": target_gb, "previousStorageGb": previous_gb, "error": original_error }),
                        email: None,
                    },
                )
                .await?;
            }
        }
        Ok(())
    }
    .await;
    match recovered {
        Ok(()) => {
            client.commit().await?;
            Ok(if runtime_rollback_succeeded { "refunded".into() } else { "failed".into() })
        }
        Err(e) => {
            client.rollback().await;
            tracing::error!("Storage add-on recovery failed {id}: {e}");
            Ok("failed".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // tests/storage-addons.test.ts: LXC storage add-on pricing is stable.
    #[test]
    fn pricing() {
        assert_eq!(STORAGE_ADDON_GB_PER_BLOCK, 30);
        assert_eq!(STORAGE_ADDON_MONTHLY_PRICE, 1.0);
        assert_eq!(STORAGE_ADDON_MAX_BLOCKS, 10);
        assert_eq!(storage_addon_period_price(1, 1).unwrap(), 1.0);
        assert_eq!(storage_addon_period_price(1, 12).unwrap(), 12.0);
        assert_eq!(storage_addon_period_price(3, 6).unwrap(), 18.0);
        assert_eq!(storage_addon_prorated_price(1, 12, 0.5).unwrap(), 6.0);
        assert!(storage_addon_period_price(11, 1).is_err());
        assert!(storage_addon_period_price(1, 2).is_err());
        assert_eq!(storage_addon_prorated_price(0, 1, 0.5).unwrap(), 0.0);
        assert_eq!(storage_addon_prorated_price(1, 1, 0.001).unwrap(), 0.01);
    }

    #[test]
    fn an_order_costs_what_its_renewal_costs() {
        use crate::catalog::billing_total;
        for (price, managed) in [(1.0, false), (1.99, true), (4.99, true), (14.99, false)] {
            for months in [1, 3, 6, 12] {
                let plan = billing_total(price, months, managed);
                // Without storage: exactly the amount of the plan.
                assert_eq!(order_total(plan, 0, months).unwrap(), plan);
                for blocks in 1..=STORAGE_ADDON_MAX_BLOCKS {
                    // The renewal formula of subscriptions.rs.
                    let renewal = round_money(plan + storage_addon_period_price(blocks, months).unwrap());
                    assert_eq!(order_total(plan, blocks, months).unwrap(), renewal);
                }
            }
        }
        // A discount is taken off the plan before this, never off the storage.
        assert_eq!(order_total(5.38, 2, 3).unwrap(), 11.38);
        assert!(order_total(5.0, 11, 1).is_err());
        assert_eq!(storage_suffix(0), "");
        assert_eq!(storage_suffix(2), " + 60 GB storage");
    }

    // The safety rules the source test checks by reading the code.
    #[test]
    fn failure_handling_rules_are_in_place() {
        let source = include_str!("storage_addons.rs");
        assert!(source.contains("runtime_rollback_succeeded"));
        assert!(source.contains("requires manual reconciliation; no automatic refund was issued"));
        assert!(source.contains("stale_applying"));
        assert!(source.contains("interval '10 minutes'"));
        assert!(source.contains("assert_storage_addon_capacity(&client"));
        assert!(source.contains("storage-addon:{idempotency_key}"));
    }
}
