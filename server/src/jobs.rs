//! Provisioning job queue (src/lib/server/jobs.ts).

use std::time::Duration;

use serde_json::Value;

use crate::billing::{LedgerInput, add_ledger_entry, create_credit_note};
use crate::capacity::{activate_allocation, release_allocation};
use crate::db::Db;
use crate::error::Result;
use crate::params;
use crate::state::AppState;
use crate::util::{js_slice, num_of, str_of};

const WORKER_INTERVAL: Duration = Duration::from_secs(15);

fn worker_id() -> String {
    let host = std::fs::read_to_string("/proc/sys/kernel/hostname").map(|h| h.trim().to_string()).unwrap_or_else(|_| "localhost".into());
    format!("{host}:{}", std::process::id())
}

pub async fn queue_provision_job(client: &Db, order_id: &str, retry: bool) -> Result<String> {
    let key = if retry { format!("provision-order:{order_id}:retry:{}", crate::util::now_ms()) } else { format!("provision-order:{order_id}") };
    let result = client
        .query(
            "insert into public.yts_jobs(type,order_id,idempotency_key)
     values ('provision_order',$1,$2)
     on conflict (idempotency_key) do update set updated_at=now()
     returning id",
            params![order_id, key],
        )
        .await?;
    Ok(result.first().map(|r| str_of(r, "id").to_string()).unwrap_or_default())
}

#[derive(Debug, Clone)]
struct Job {
    id: String,
    order_id: String,
    attempts: i64,
    max_attempts: i64,
}

async fn claim_job(state: &AppState) -> Result<Option<Job>> {
    let client = state.db.connect_client().await?;
    client.begin().await?;
    let result = async {
        client
            .query(
                "update public.yts_jobs set status='pending',locked_at=null,locked_by=null,updated_at=now()
       where status='processing' and locked_at < now() - interval '10 minutes'",
                params![],
            )
            .await?;
        let result = client
            .query(
                r#"with candidate as (
         select id from public.yts_jobs
         where status='pending' and run_after <= now()
         order by created_at for update skip locked limit 1
       )
       update public.yts_jobs j
       set status='processing',attempts=attempts+1,locked_at=now(),locked_by=$1,updated_at=now()
       from candidate c where j.id=c.id
       returning j.id,j.order_id as "orderId",j.attempts,j.max_attempts as "maxAttempts""#,
                params![worker_id()],
            )
            .await?;
        client.commit().await?;
        Ok::<_, crate::error::Error>(result.into_first().map(|r| Job {
            id: str_of(&r, "id").to_string(),
            order_id: str_of(&r, "orderId").to_string(),
            attempts: num_of(&r, "attempts") as i64,
            max_attempts: num_of(&r, "maxAttempts") as i64,
        }))
    }
    .await;
    if result.is_err() {
        client.rollback().await;
    }
    result
}

async fn complete_job(state: &AppState, job: &Job, instance_id: &str) -> Result<()> {
    let client = state.db.connect_client().await?;
    client.begin().await?;
    let result = async {
        client
            .query(
                "update public.yts_jobs set status='completed',completed_at=now(),locked_at=null,locked_by=null,last_error=null,updated_at=now() where id=$1",
                params![&job.id],
            )
            .await?;
        client.query("update public.yts_orders set status='active',provisioning_error=null,updated_at=now() where id=$1", params![&job.order_id]).await?;
        client.query("update public.yts_allocations set instance_id=$1 where order_id=$2", params![instance_id, &job.order_id]).await?;
        activate_allocation(&client, &job.order_id).await?;
        client.commit().await?;
        Ok(())
    }
    .await;
    if result.is_err() {
        client.rollback().await;
    }
    result
}

pub fn provision_refund_key(order_id: &str, retry_count: i64) -> String {
    if retry_count > 0 { format!("provision-refund:{order_id}:retry:{retry_count}") } else { format!("provision-refund:{order_id}") }
}

async fn compensate_job(state: &AppState, job: &Job, error_message: &str) -> Result<()> {
    if let Err(e) = crate::lxd::cleanup_failed_provisioning(state, &job.order_id).await {
        tracing::error!("Provisioning cleanup failed {}: {e}", job.order_id);
    }
    let client = state.db.connect_client().await?;
    client.begin().await?;
    let result = async {
        let order = client
            .query(
                r#"select user_id as "userId",amount,hostname,billing_snapshot as "billingSnapshot",compensated_at as "compensatedAt",retry_count as "retryCount"
       from public.yts_orders where id=$1 for update"#,
                params![&job.order_id],
            )
            .await?;
        if let Some(row) = order.first()
            && row.get("compensatedAt").is_none_or(Value::is_null)
        {
            // Each retry charges the order again, so each attempt needs its own refund key.
            let refund_key = provision_refund_key(&job.order_id, num_of(row, "retryCount") as i64);
            let amount = num_of(row, "amount");
            // Nothing was charged for a $0 order (pool VPS, free offer): no refund to write.
            if amount > 0.0 {
                add_ledger_entry(
                    state,
                    Some(&client),
                    &LedgerInput {
                        user_id: str_of(row, "userId").to_string(),
                        order_id: Some(job.order_id.clone()),
                        kind: "refund".into(),
                        description: format!("Automatic refund for failed provisioning - {}", str_of(row, "hostname")),
                        amount,
                        idempotency_key: Some(refund_key.clone()),
                        ..Default::default()
                    },
                )
                .await?;
                create_credit_note(
                    &client,
                    str_of(row, "userId"),
                    &job.order_id,
                    amount,
                    &format!("Provisioning refund - {}", str_of(row, "hostname")),
                    row.get("billingSnapshot").unwrap_or(&Value::Null),
                    &refund_key,
                )
                .await?;
            }
            client
                .query(
                    "update public.yts_orders set status='refunded',compensated_at=now(),provisioning_error=$1,updated_at=now() where id=$2",
                    params![js_slice(error_message, 1000), &job.order_id],
                )
                .await?;
        }
        client.query("update public.yts_instances set status='failed',updated_at=now() where order_id=$1", params![&job.order_id]).await?;
        release_allocation(&client, &job.order_id).await?;
        client
            .query(
                "update public.yts_jobs set status='failed',last_error=$1,locked_at=null,locked_by=null,updated_at=now() where id=$2",
                params![js_slice(error_message, 2000), &job.id],
            )
            .await?;
        client.commit().await?;
        Ok(())
    }
    .await;
    if result.is_err() {
        client.rollback().await;
    }
    result
}

/// Whether a Free VPS order was withdrawn after it was queued: its request is no longer approved,
/// or its server or order is already cancelled. Paid orders are left to the refund path.
async fn free_order_withdrawn(state: &AppState, order_id: &str) -> Result<bool> {
    let result = state
        .db
        .query(
            "select 1 as withdrawn from public.yts_orders o
              where o.id=$1 and o.plan_code='free' and (
                o.status='cancelled'
                or exists (select 1 from public.lxc_free_vps_requests r where r.order_id=o.id and r.status in ('rejected','cancelled'))
                or exists (select 1 from public.yts_instances i where i.order_id=o.id and i.billing_status='cancelled'))",
            params![order_id],
        )
        .await?;
    Ok(result.first().is_some())
}

/// Ends the job of a withdrawn Free VPS order: no server is left behind, nothing is retried.
/// When the container cannot be removed the job stays claimed, and is taken again 10 minutes later.
async fn withdraw_job(state: &AppState, job: &Job) -> Result<()> {
    crate::lxd::cleanup_failed_provisioning(state, &job.order_id).await?;
    let client = state.db.connect_client().await?;
    client.begin().await?;
    let result = async {
        client.query("select set_config('yts.explicit_instance_delete','on',true)", params![]).await?;
        client
            .query("update public.yts_instances set status='deleted',billing_status='cancelled',updated_at=now() where order_id=$1", params![&job.order_id])
            .await?;
        client.query("update public.yts_orders set status='cancelled',updated_at=now() where id=$1", params![&job.order_id]).await?;
        release_allocation(&client, &job.order_id).await?;
        client
            .query(
                "update public.yts_jobs set status='cancelled',last_error='Order withdrawn before the server was ready',
                   locked_at=null,locked_by=null,updated_at=now() where id=$1",
                params![&job.id],
            )
            .await?;
        client.commit().await?;
        Ok(())
    }
    .await;
    if result.is_err() {
        client.rollback().await;
    }
    result
}

async fn fail_job(state: &AppState, job: &Job, message: &str) -> Result<()> {
    if job.attempts < job.max_attempts {
        let delay = [1, 5, 15].get((job.attempts - 1).max(0) as usize).copied().unwrap_or(15);
        state
            .db
            .query(
                "update public.yts_jobs
       set status='pending',run_after=now()+($1::text||' minutes')::interval,last_error=$2,
           locked_at=null,locked_by=null,updated_at=now() where id=$3",
                params![delay, js_slice(message, 2000), &job.id],
            )
            .await?;
        state
            .db
            .query(
                "update public.yts_orders set status='provisioning',provisioning_error=$1,updated_at=now() where id=$2",
                params![js_slice(message, 1000), &job.order_id],
            )
            .await?;
        return Ok(());
    }
    compensate_job(state, job, message).await
}

pub async fn process_provisioning_jobs(state: &AppState, limit: usize) -> Result<usize> {
    let mut processed = 0;
    while processed < limit {
        let Some(job) = claim_job(state).await? else { break };
        processed += 1;
        if free_order_withdrawn(state, &job.order_id).await? {
            withdraw_job(state, &job).await?;
            continue;
        }
        let provisioned = crate::lxd::provision_order(state, &job.order_id).await;
        // Creating a server takes minutes: the order may have been withdrawn meanwhile.
        if free_order_withdrawn(state, &job.order_id).await? {
            withdraw_job(state, &job).await?;
            continue;
        }
        match provisioned {
            Ok(instance_id) => {
                let done = async {
                    complete_job(state, &job, &instance_id).await?;
                    // The app chosen at deploy time installs afterwards; it can never fail the server.
                    if let Err(e) = crate::instance_apps::queue_order_app(state, &job.order_id).await
                        && !crate::instance_apps::is_missing_apps_table(&e)
                    {
                        tracing::error!("App queue failed {}: {e}", job.order_id);
                    }
                    Ok::<(), crate::error::Error>(())
                }
                .await;
                if let Err(e) = done {
                    fail_job(state, &job, &e.message).await?;
                }
            }
            Err(e) => fail_job(state, &job, &e.message).await?,
        }
    }
    Ok(processed)
}

pub fn start_provisioning_worker(state: &AppState) {
    if !state.start_once("provisioning-worker") {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        if let Err(e) = process_provisioning_jobs(&state, 3).await {
            tracing::error!("Initial provisioning worker failed: {e}");
        }
        let mut interval = tokio::time::interval(WORKER_INTERVAL);
        interval.tick().await;
        loop {
            interval.tick().await;
            // Approved Free VPS requests become orders here (their provisioning job runs below).
            if let Err(e) = crate::free_vps::process_free_vps_requests(&state, 5).await {
                tracing::error!("Free VPS approval worker failed: {e}");
            }
            if let Err(e) = process_provisioning_jobs(&state, 3).await {
                tracing::error!("Provisioning worker failed: {e}");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    // tests/central-debit-reversal.test.ts
    #[test]
    fn each_attempt_has_its_own_refund_key() {
        assert_eq!(provision_refund_key("o1", 0), "provision-refund:o1");
        assert_eq!(provision_refund_key("o1", 2), "provision-refund:o1:retry:2");
        assert!(include_str!("jobs.rs").contains(r#"retry_count as "retryCount""#));
    }
}
