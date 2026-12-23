//! Renewals, cancellations, deletions and plan upgrades (src/lib/server/subscriptions.ts). The
//! billing cycle runs every 5 minutes under an advisory lock; each server is processed in its own
//! transaction while it holds the instance operation lock.

use std::time::Duration;

use serde_json::{Value, json};

use crate::billing::{LedgerInput, add_ledger_entry};
use crate::billing_events::{Email, Event, PaidDocuments, create_paid_documents, insert_event, iso, iso_ms, js_date_string, ms_of, round_money};
use crate::capacity::release_allocation;
use crate::catalog::{billing_total, is_custom_plan, managed_monthly_price};
use crate::db::{Db, P};
use crate::domain_proxy::remove_instance_domain_proxies;
use crate::email_outbox::{LifecycleEmail, queue_lifecycle_email};
use crate::error::{Error, Result};
use crate::free_usage::{DAY_MS, DELETE_AFTER_DAYS, INACTIVE_AFTER_DAYS, WARN_AFTER_DAYS, inactive};
use crate::instance_access::free_server_sql;
use crate::lxd::{
    apply_instance_plan_profile, delete_managed_instance, ensure_instance_extra_ports, get_lxd_instance, map_lxd_status, perform_instance_action,
    resize_instance_root_disk,
};
use crate::params;
use crate::state::{AppState, OperationGuard};
use crate::storage_addons::{STORAGE_ADDON_GB_PER_BLOCK, apply_paid_storage_addon, storage_addon_period_price};
use crate::util::{num_of, str_of, truthy};

const BILLING_INTERVAL_SECS: u64 = 5 * 60;

#[derive(Debug, Clone)]
struct LifecycleAction {
    kind: &'static str,
    instance_id: String,
    user_id: String,
    order_id: Option<String>,
    lxd_name: String,
    ssh_port: Option<i64>,
    reason: String,
}

fn int(v: &Value, key: &str) -> i64 {
    v.get(key).and_then(|x| x.as_i64().or_else(|| x.as_f64().map(|f| f as i64))).unwrap_or(0)
}

fn opt<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

async fn process_instance_billing(state: &AppState, instance_id: &str, force_suspended: bool) -> Result<Option<(LifecycleAction, OperationGuard)>> {
    let Some(guard) = state.instance_operation(instance_id) else { return Ok(None) };
    let client = state.db.connect_client().await?;
    client.begin().await?;
    match billing_step(state, &client, instance_id, force_suspended).await {
        Ok(action) => {
            client.commit().await?;
            Ok(action.map(|a| (a, guard)))
        }
        Err(e) => {
            client.rollback().await;
            Err(e)
        }
    }
}

/// `LXC_KEEP_AFTER_EXPIRY`: server names, separated by commas, that are not stopped when their paid
/// period ends with automatic renewal off. A cancellation the customer scheduled still applies.
fn kept_after_expiry(list: Option<&str>, lxd_name: &str) -> bool {
    list.unwrap_or("").split(',').map(str::trim).any(|name| !name.is_empty() && name == lxd_name)
}

async fn billing_step(state: &AppState, client: &Db, instance_id: &str, force_suspended: bool) -> Result<Option<LifecycleAction>> {
    let result = client
        .query(
            r#"select i.id, i.user_id as "userId", i.order_id as "orderId", i.lxd_name as "lxdName", i.hostname,
              i.ssh_port as "sshPort", i.status, i.billing_status as "billingStatus",
              i.auto_renew as "autoRenew", i.cancel_at as "cancelAt", i.renews_at as "renewsAt",
              i.grace_ends_at as "graceEndsAt", i.delete_at as "deleteAt",
              i.renewal_attempts as "renewalAttempts", i.plan_code as "planCode", i.last_used_at as "lastUsedAt",
              p.name as "planName", p.price, u.credit_balance as "creditBalance",
              i.billing_months as "billingMonths", i.managed,
              i.storage_addon_blocks as "storageAddonBlocks"
       from public.yts_instances i
       join public.yts_plans p on p.code=i.plan_code
       join public.yts_users u on u.id=i.user_id
       -- Pool VPS are billed through their pool in the dash; only the deletion of a VPS of a
       -- cancelled pool (delete_at set by POST /pools/:id/status) runs here.
       where i.id=$1 and i.status <> 'deleted'
         and (i.pool_id is null or (i.billing_status='cancelled' and i.delete_at <= now()))
       for update of i"#,
            params![instance_id],
        )
        .await?;
    let Some(instance) = result.into_first() else { return Ok(None) };
    let id = str_of(&instance, "id");
    let user_id = str_of(&instance, "userId");
    let order_id = opt(&instance, "orderId");
    let hostname = str_of(&instance, "hostname");
    let plan_name = str_of(&instance, "planName");
    let billing_status = str_of(&instance, "billingStatus");
    let plan_code = str_of(&instance, "planCode");
    let auto_renew = instance.get("autoRenew").is_some_and(truthy);
    let now = crate::util::now_ms();
    let renews_at_iso = iso(str_of(&instance, "renewsAt"));
    let renews_at = ms_of(str_of(&instance, "renewsAt")).unwrap_or(i64::MAX);
    let delete_at = opt(&instance, "deleteAt").and_then(ms_of);
    let action = |kind: &'static str, reason: &str| LifecycleAction {
        kind,
        instance_id: id.to_string(),
        user_id: user_id.to_string(),
        order_id: order_id.map(str::to_string),
        lxd_name: str_of(&instance, "lxdName").to_string(),
        ssh_port: instance.get("sshPort").and_then(Value::as_i64),
        reason: reason.to_string(),
    };
    let event = |level: &'static str, message: String, key: String, metadata: Value, email: Option<Email<'static>>| Event {
        user_id,
        order_id,
        instance_id: id,
        level,
        message,
        key: Some(key),
        metadata,
        email,
    };

    if matches!(billing_status, "suspended" | "cancelled") && delete_at.is_some_and(|d| d <= now) && !force_suspended {
        let delete_iso = iso(str_of(&instance, "deleteAt"));
        insert_event(client, event("warning", "Permanent server deletion started".into(), format!("deletion-started:{id}:{delete_iso}"), json!({}), None))
            .await?;
        return Ok(Some(action("delete", billing_status)));
    }
    if plan_code == "free" && billing_status == "active" {
        let last_used = opt(&instance, "lastUsedAt");
        if inactive(last_used.and_then(ms_of), now) {
            // Not used for 30 days: stopped with its data, deleted later unless it is reactivated.
            let removal = iso_ms(now + DELETE_AFTER_DAYS * DAY_MS);
            client
                .query(
                    "update public.yts_instances
         set billing_status='suspended', suspended_at=now(), delete_at=$1,
             next_renewal_attempt_at=null, updated_at=now()
         where id=$2",
                    params![&removal, id],
                )
                .await?;
            insert_event(
                client,
                event(
                    "warning",
                    "Free VPS inactive: not used for 30 days".into(),
                    format!("free-inactive:{id}:{}", iso(last_used.unwrap_or(""))),
                    json!({ "deleteAt": removal }),
                    Some(Email {
                        template: "free-inactive",
                        subject: format!("Free VPS inactive - {hostname}"),
                        payload: json!({ "hostname": hostname, "planName": plan_name, "deleteAt": removal }),
                    }),
                ),
            )
            .await?;
            return Ok(Some(action("stop", "free-inactive")));
        }
        if renews_at <= now {
            // Free indefinitely: the next traffic month starts by itself, without an email. The
            // metrics job counts it from zero and gives the network back to a blocked server.
            client
                .query(
                    "update public.yts_instances
         set billing_cycle_started_at=case when renews_at + interval '1 month' > now() then renews_at else now() end,
             renews_at=case when renews_at + interval '1 month' > now() then renews_at else now() end + interval '1 month',
             updated_at=now()
         where id=$1",
                    params![id],
                )
                .await?;
        }
        return Ok(None);
    }
    let cancel_due = billing_status == "cancellation_scheduled" && opt(&instance, "cancelAt").and_then(ms_of).is_some_and(|c| c <= now);
    // Automatic renewal turned off without a scheduled cancellation: ends with its paid period.
    let renewal_off = plan_code != "free"
        && !auto_renew
        && billing_status == "active"
        && renews_at <= now
        && !kept_after_expiry(crate::config::env("LXC_KEEP_AFTER_EXPIRY").as_deref(), str_of(&instance, "lxdName"));
    if cancel_due || renewal_off {
        let ended_at = js_date_string(opt(&instance, "cancelAt").unwrap_or(str_of(&instance, "renewsAt")));
        let removal = iso_ms(now + 7 * DAY_MS);
        if renewal_off {
            // The DB guard only knows scheduled cancellations: tell it this end is explicit too.
            client.query("select set_config('yts.explicit_instance_delete','on',true)", params![]).await?;
        }
        client
            .query(
                "update public.yts_instances
         set billing_status='cancelled', suspended_at=now(), delete_at=$1,
             next_renewal_attempt_at=null, updated_at=now()
         where id=$2",
                params![&removal, id],
            )
            .await?;
        insert_event(
            client,
            event(
                "warning",
                "Server cancelled at the end of its paid period".into(),
                format!("cancelled:{id}:{ended_at}"),
                json!({ "deleteAt": removal }),
                Some(Email {
                    template: "cancelled",
                    subject: format!("Server cancelled - {hostname}"),
                    payload: json!({ "hostname": hostname, "planName": plan_name, "deleteAt": removal }),
                }),
            ),
        )
        .await?;
        return Ok(Some(action("stop", "cancelled")));
    }
    // A Free VPS is never charged, whatever its auto_renew says.
    if plan_code != "free"
        && auto_renew
        && renews_at <= now
        && (matches!(billing_status, "active" | "past_due") || (force_suspended && billing_status == "suspended"))
    {
        let months = int(&instance, "billingMonths");
        let managed = instance.get("managed").is_some_and(truthy);
        let blocks = int(&instance, "storageAddonBlocks");
        let price = round_money(billing_total(num_of(&instance, "price"), months, managed) + storage_addon_period_price(blocks, months)?);
        let renewal_key = format!("renewal:{id}:{renews_at_iso}");
        // Charge first, without comparing the balance: an earlier attempt that was debited but not
        // saved lowers the balance, and add_ledger_entry gives that debit back before charging.
        let charged = add_ledger_entry(
            state,
            Some(client),
            &LedgerInput {
                user_id: user_id.into(),
                order_id: order_id.map(str::to_string),
                kind: "renewal".into(),
                description: "LXC server renewal".into(),
                amount: -price,
                idempotency_key: Some(renewal_key.clone()),
                ..Default::default()
            },
        )
        .await;
        let next_balance = match charged {
            Ok(balance) => Some(balance),
            Err(e) if e.message == "INSUFFICIENT_CREDIT" => None,
            Err(e) => return Err(e),
        };
        if let Some(next_balance) = next_balance {
            let storage = if blocks != 0 { format!(" + {} GB storage", blocks * STORAGE_ADDON_GB_PER_BLOCK) } else { String::new() };
            create_paid_documents(
                client,
                PaidDocuments {
                    user_id,
                    order_id,
                    plan_change_id: Some(None),
                    amount: price,
                    description: format!("{plan_name} {}{months}-month renewal{storage}", if managed { "Managed LXC " } else { "" }),
                    key: renewal_key.clone(),
                    metadata: json!({
                        "instanceId": id, "plan": plan_code, "billingMonths": months, "managed": managed,
                        "storageAddonBlocks": blocks, "storageAddonGb": blocks * STORAGE_ADDON_GB_PER_BLOCK,
                        "periodStartedAt": renews_at_iso,
                    }),
                },
            )
            .await?;
            let renewed = client
                .query(
                    r#"update public.yts_instances
           set billing_status='active', billing_cycle_started_at=renews_at,
               renews_at=renews_at + make_interval(months => billing_months), grace_ends_at=null,
               suspended_at=null, delete_at=null, renewal_attempts=0,
               last_renewal_attempt_at=now(), next_renewal_attempt_at=null, updated_at=now()
           where id=$1 returning renews_at as "nextRenewalAt""#,
                    params![id],
                )
                .await?;
            let next_renewal = renewed.first().and_then(|r| r.get("nextRenewalAt")).cloned().unwrap_or(Value::Null);
            insert_event(
                client,
                event(
                    "info",
                    "Server renewed from account credit".into(),
                    renewal_key,
                    json!({ "amount": price, "balanceAfter": next_balance }),
                    Some(Email {
                        template: "renewal-success",
                        subject: format!("Server renewed - {hostname}"),
                        payload: json!({ "hostname": hostname, "planName": plan_name, "amount": price, "balance": next_balance, "renewsAt": next_renewal }),
                    }),
                ),
            )
            .await?;
            if billing_status == "suspended" {
                return Ok(Some(action("start", "renewed")));
            }
            return Ok(None);
        }
        let grace_ends = opt(&instance, "graceEndsAt").and_then(ms_of).unwrap_or(renews_at + 7 * DAY_MS);
        let grace_iso = iso_ms(grace_ends);
        let attempt = int(&instance, "renewalAttempts") + 1;
        if now >= grace_ends {
            let removal = iso_ms(now + 14 * DAY_MS);
            client
                .query(
                    "update public.yts_instances
             set billing_status='suspended', grace_ends_at=$1, suspended_at=now(), delete_at=$2,
                 renewal_attempts=$3, last_renewal_attempt_at=now(), next_renewal_attempt_at=null,
                 updated_at=now() where id=$4",
                    params![&grace_iso, &removal, attempt, id],
                )
                .await?;
            insert_event(
                client,
                event(
                    "warning",
                    "Server suspended because account credit is insufficient".into(),
                    format!("suspended:{renewal_key}"),
                    json!({ "amountDue": price, "deleteAt": removal }),
                    Some(Email {
                        template: "suspended",
                        subject: format!("Server suspended - {hostname}"),
                        payload: json!({ "hostname": hostname, "planName": plan_name, "amount": price, "graceEndsAt": grace_iso, "deleteAt": removal }),
                    }),
                ),
            )
            .await?;
            return Ok(Some(action("stop", "insufficient_credit")));
        }
        const OFFSETS: [i64; 3] = [1, 3, 7];
        let day_offset = OFFSETS[((attempt - 1) as usize).min(OFFSETS.len() - 1)];
        let next_attempt = iso_ms(grace_ends.min(renews_at + day_offset * DAY_MS));
        client
            .query(
                "update public.yts_instances
             set billing_status='past_due', grace_ends_at=$1, renewal_attempts=$2,
                 last_renewal_attempt_at=now(), next_renewal_attempt_at=$3, updated_at=now()
             where id=$4",
                params![&grace_iso, attempt, &next_attempt, id],
            )
            .await?;
        // Email the first and the last attempt only (never two failure emails within 48 hours).
        let email = (attempt != 2).then(|| Email {
            template: "renewal-failed",
            subject: format!("Renewal failed - {hostname}"),
            payload: json!({ "hostname": hostname, "planName": plan_name, "amount": price, "nextAttempt": next_attempt, "graceEndsAt": grace_iso }),
        });
        insert_event(
            client,
            event(
                "warning",
                "Renewal failed because account credit is insufficient".into(),
                format!("{renewal_key}:attempt:{attempt}"),
                json!({ "amountDue": price, "attempt": attempt, "nextAttempt": next_attempt, "graceEndsAt": grace_iso }),
                email,
            ),
        )
        .await?;
    }
    Ok(None)
}

async fn execute_lifecycle_action(state: &AppState, action: &LifecycleAction) {
    let outcome: Result<()> = async {
        let host = crate::hosts::for_instance_id(&state.db, &action.instance_id).await?;
        // A host that does not answer is not a missing server: stop here, before anything is removed
        // or released. A due deletion stays due and is tried again by the next billing cycle.
        let runtime = get_lxd_instance(&host, &action.lxd_name).await?;
        let status = match &runtime {
            Some(r) => map_lxd_status(r.get("status").and_then(Value::as_str)),
            None => "failed",
        };
        match action.kind {
            "delete" => {
                remove_instance_domain_proxies(state, &action.instance_id).await?;
                if let Err(e) = state.db.query("delete from public.yts_instance_apps where instance_id=$1", params![&action.instance_id]).await
                    && e.code() != "42P01"
                {
                    return Err(e.into());
                }
                if runtime.is_some() {
                    delete_managed_instance(&host, &action.lxd_name, action.ssh_port).await?;
                }
                let client = state.db.connect_client().await?;
                client.begin().await?;
                let done: Result<()> = async {
                    // This deletion is due: tell the DB guards it is explicit.
                    client.query("select set_config('yts.explicit_instance_delete','on',true)", params![]).await?;
                    client.query("update public.yts_instances set status='deleted',updated_at=now() where id=$1", params![&action.instance_id]).await?;
                    if let Some(order_id) = &action.order_id {
                        release_allocation(&client, order_id).await?;
                    }
                    Ok(())
                }
                .await;
                match done {
                    Ok(()) => client.commit().await?,
                    Err(e) => {
                        client.rollback().await;
                        return Err(e);
                    }
                }
            }
            "stop" if matches!(status, "running" | "frozen") => {
                perform_instance_action(&host, &action.lxd_name, "stop").await?;
                state.db.query("update public.yts_instances set status='stopped', updated_at=now() where id=$1", params![&action.instance_id]).await?;
            }
            "start" if status == "stopped" => {
                perform_instance_action(&host, &action.lxd_name, "start").await?;
                state.db.query("update public.yts_instances set status='running', updated_at=now() where id=$1", params![&action.instance_id]).await?;
            }
            _ => {}
        }
        Ok(())
    }
    .await;
    if let Err(e) = outcome {
        let _ = state
            .db
            .query(
                // One event a day: a deletion is retried at every cycle while its host is down.
                "insert into public.yts_events (user_id, order_id, instance_id, level, message, metadata, event_key)
       values ($1,$2,$3,'error',$4,$5,$6)
       on conflict (event_key) where event_key is not null do nothing",
                params![
                    &action.user_id,
                    action.order_id.as_deref(),
                    &action.instance_id,
                    format!("Billing lifecycle {} failed", action.kind),
                    P::json(&json!({ "error": e.message, "reason": action.reason })),
                    format!("lifecycle-failed:{}:{}:{}", action.instance_id, action.kind, chrono::Utc::now().format("%F"))
                ],
            )
            .await;
    }
}

/// Free VPS: one warning, 3 days before an unused server becomes inactive.
async fn create_free_vps_reminders(client: &Db, user_id: Option<&str>) -> Result<()> {
    let inserted = client
        .query(
            r#"insert into public.yts_events (user_id, order_id, instance_id, level, message, metadata, event_key)
     select i.user_id, i.order_id, i.id, 'info', 'Your Free VPS becomes inactive in 3 days',
            jsonb_build_object('hostname', i.hostname, 'planName', p.name, 'inactiveAt', i.last_used_at + make_interval(days => $2::integer)),
            'free-unused:' || i.id || ':' || i.last_used_at::text
     from public.yts_instances i join public.yts_plans p on p.code=i.plan_code
     where i.status <> 'deleted' and i.plan_code='free' and i.billing_status='active'
       and ($1::uuid is null or i.user_id=$1)
       and i.last_used_at <= now() - make_interval(days => $3::integer)
       and i.last_used_at > now() - make_interval(days => $2::integer)
     on conflict (event_key) where event_key is not null do nothing
     returning user_id as "userId", instance_id as "instanceId", event_key as "eventKey", metadata"#,
            params![user_id, INACTIVE_AFTER_DAYS, WARN_AFTER_DAYS],
        )
        .await?;
    for row in &inserted.rows {
        let meta = row.get("metadata").cloned().unwrap_or(Value::Null);
        let hostname = crate::util::js_string(meta.get("hostname"));
        let _ = queue_lifecycle_email(
            client,
            &LifecycleEmail {
                user_id: str_of(row, "userId"),
                instance_id: opt(row, "instanceId"),
                event_key: str_of(row, "eventKey"),
                template: "free-unused",
                subject: &format!("Your Free VPS becomes inactive in 3 days - {hostname}"),
                payload: json!({ "hostname": meta.get("hostname"), "inactiveAt": meta.get("inactiveAt") }),
            },
        )
        .await;
    }
    Ok(())
}

// Renewal reminders are sent by the dash database job; only the deletion warnings of suspended
// or cancelled servers are queued here.
async fn create_renewal_reminders(client: &Db, user_id: Option<&str>) -> Result<()> {
    for hours in [72, 24] {
        client
            .query(
                &format!(
                    "with inserted as (
         insert into public.yts_events (user_id, order_id, instance_id, level, message, metadata, event_key)
         select i.user_id, i.order_id, i.id, 'warning', $1,
                jsonb_build_object(
                  'hostname', i.hostname, 'planName', p.name, 'deleteAt', i.delete_at,
                  'hoursRemaining', $2::integer
                ),
                'deletion-reminder:' || i.id || ':' || i.delete_at::text || ':{hours}'
         from public.yts_instances i join public.yts_plans p on p.code=i.plan_code
         where i.status <> 'deleted' and i.pool_id is null and i.billing_status in ('suspended','cancelled')
           and i.delete_at is not null and ($3::uuid is null or i.user_id=$3)
           and now() >= i.delete_at - interval '{hours} hours' and now() < i.delete_at
         on conflict (event_key) where event_key is not null do nothing
         returning user_id, instance_id, event_key, metadata
       )
       insert into public.yts_email_outbox
         (user_id, instance_id, event_key, template, subject, payload)
       select user_id, instance_id, event_key, 'deletion-warning',
              'Deletion warning - ' || (metadata->>'hostname'), metadata
       from inserted
       on conflict (event_key) do nothing"
                ),
                params![format!("Server data will be permanently deleted in {hours} hours"), hours, user_id],
            )
            .await?;
    }
    Ok(())
}

pub async fn process_billing_cycle(state: &AppState, user_id: Option<&str>, force_suspended: bool) -> Result<()> {
    let control = state.db.connect_client().await?;
    let locked = control
        .query("select pg_try_advisory_lock(hashtext('yts_billing_cycle')) as locked", params![])
        .await?
        .first()
        .and_then(|r| r.get("locked"))
        .is_some_and(truthy);
    if !locked {
        return Ok(());
    }
    let result = cycle(state, &control, user_id, force_suspended).await;
    let _ = control.query("select pg_advisory_unlock(hashtext('yts_billing_cycle'))", params![]).await;
    result
}

async fn cycle(state: &AppState, control: &Db, user_id: Option<&str>, force_suspended: bool) -> Result<()> {
    create_renewal_reminders(control, user_id).await?;
    create_free_vps_reminders(control, user_id).await?;
    let candidates = control
        .query(
            "select id from public.yts_instances
       where status <> 'deleted' and ($1::uuid is null or user_id=$1)
         and (
           (pool_id is not null and billing_status='cancelled' and delete_at <= now())
           or (pool_id is null and (
           (billing_status='cancellation_scheduled' and cancel_at <= now())
           or (plan_code='free' and billing_status='active'
               and (renews_at <= now() or last_used_at <= now() - make_interval(days => $3::integer)))
           or (plan_code<>'free' and not auto_renew and billing_status='active' and renews_at <= now())
           or (auto_renew and billing_status in ('active','past_due') and renews_at <= now()
               and (next_renewal_attempt_at is null or next_renewal_attempt_at <= now()))
           or (billing_status in ('suspended','cancelled') and delete_at <= now())
           or ($2::boolean and billing_status='suspended' and delete_at > now())
           ))
         )
       order by renews_at asc limit 100",
            params![user_id, force_suspended, INACTIVE_AFTER_DAYS],
        )
        .await?;
    for candidate in &candidates.rows {
        let id = str_of(candidate, "id");
        match process_instance_billing(state, id, force_suspended).await {
            Ok(Some((action, guard))) => {
                execute_lifecycle_action(state, &action).await;
                drop(guard);
            }
            Ok(None) => {}
            Err(e) => tracing::error!("Billing cycle instance failed {id}: {e}"),
        }
    }
    let paid_changes = control.query("select id from public.yts_plan_changes where status='paid' order by paid_at asc nulls last limit 25", params![]).await?;
    for change in &paid_changes.rows {
        apply_paid_plan_change(state, str_of(change, "id")).await?;
    }
    let paid_storage = control
        .query(
            "select id from public.yts_storage_addon_changes
       where status='paid'
          or (status='applying' and updated_at <= now() - interval '10 minutes')
       order by created_at asc
       limit 25",
            params![],
        )
        .await?;
    for change in &paid_storage.rows {
        apply_paid_storage_addon(state, str_of(change, "id")).await;
    }
    Ok(())
}

pub fn start_billing_collector(state: &AppState) {
    if !state.start_once("billing-collector") {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(BILLING_INTERVAL_SECS));
        loop {
            interval.tick().await;
            if let Err(e) = process_billing_cycle(&state, None, false).await {
                tracing::error!("Billing cycle failed: {e}");
            }
        }
    });
}

pub struct Upgrade {
    pub row: Value,
    pub amount: f64,
    pub fraction: f64,
}

async fn load_upgrade(client: &Db, user_id: &str, instance_id: &str, target: &str, lock: bool) -> Result<Upgrade> {
    let result = client
        .query(
            &format!(
                r#"select i.id as "instanceId", i.user_id as "userId", i.order_id as "orderId", i.lxd_name as "lxdName", i.hostname,
            i.billing_status as "billingStatus", i.auto_renew as "autoRenew",
            current.code as "currentPlanCode", current.name as "currentPlanName", current.price as "currentPrice",
            current.vcpu as "currentVcpu", current.ram_mb as "currentRamMb", current.disk_gb as "currentDiskGb",
            target.code as "targetPlanCode", target.name as "targetPlanName", target.price as "targetPrice",
            target.vcpu as "targetVcpu", target.ram_mb as "targetRamMb", target.disk_gb as "targetDiskGb",
            target.lxd_profile as "targetProfile", i.billing_cycle_started_at as "periodStartedAt",
            i.renews_at as "periodEndsAt", i.billing_months as "billingMonths", i.managed,
            {} as "freeServer",
            now() as "newPeriodStartsAt", now() + interval '1 month' as "newPeriodEndsAt"
     from public.yts_instances i
     join public.yts_plans current on current.code=i.plan_code
     join public.yts_plans target on target.code=$3 and target.active
     where i.id=$1 and i.user_id=$2 and i.status <> 'deleted'
     {}"#,
                free_server_sql("i"),
                if lock { "for update of i" } else { "" }
            ),
            params![instance_id, user_id, target],
        )
        .await?;
    let mut row = result.into_first().ok_or_else(|| Error::msg("Instance or target plan not found"))?;
    // Its size is set on the server itself, so a plan profile would not resize it.
    if is_custom_plan(opt(&row, "currentPlanCode")) {
        return Err(Error::msg("A custom plan changes through KmerHosting support"));
    }
    let free_server = row.get("freeServer").is_some_and(truthy);
    // A free server has no automatic renewal: buying the upgrade is what turns it on.
    if str_of(&row, "billingStatus") != "active" || (!row.get("autoRenew").is_some_and(truthy) && !free_server) {
        return Err(Error::msg("Resume active billing before upgrading"));
    }
    if num_of(&row, "targetPrice") <= num_of(&row, "currentPrice")
        || int(&row, "targetVcpu") < int(&row, "currentVcpu")
        || int(&row, "targetRamMb") < int(&row, "currentRamMb")
        || int(&row, "targetDiskGb") < int(&row, "currentDiskGb")
    {
        return Err(Error::msg("Only upgrades to a larger plan are supported"));
    }
    let managed = row.get("managed").is_some_and(truthy);
    if free_server {
        // One full month of the new plan, charged now, in a billing cycle that starts now.
        let amount = billing_total(num_of(&row, "targetPrice"), 1, managed);
        let obj = row.as_object_mut().expect("row");
        obj.insert("billingMonths".into(), json!(1));
        let start = obj.get("newPeriodStartsAt").cloned().unwrap_or(Value::Null);
        let end = obj.get("newPeriodEndsAt").cloned().unwrap_or(Value::Null);
        obj.insert("periodStartedAt".into(), start);
        obj.insert("periodEndsAt".into(), end);
        return Ok(Upgrade { row, amount, fraction: 1.0 });
    }
    let start = ms_of(str_of(&row, "periodStartedAt")).unwrap_or(0);
    let end = ms_of(str_of(&row, "periodEndsAt")).unwrap_or(0);
    let now = crate::util::now_ms();
    if end <= now {
        return Err(Error::msg("Renew the current server before upgrading"));
    }
    let fraction = ((end - now) as f64 / ((end - start).max(1)) as f64).clamp(0.0, 1.0);
    let multiplier = if managed { 1.2 } else { 1.0 };
    let amount =
        round_money((num_of(&row, "targetPrice") - num_of(&row, "currentPrice")) * multiplier * int(&row, "billingMonths") as f64 * fraction).max(0.01);
    Ok(Upgrade { row, amount, fraction })
}

pub async fn get_upgrade_quote(state: &AppState, user_id: &str, instance_id: &str, target: &str) -> Result<Value> {
    let client = state.db.connect_client().await?;
    let u = load_upgrade(&client, user_id, instance_id, target, false).await?;
    let managed = u.row.get("managed").is_some_and(truthy);
    Ok(json!({
        "fromPlan": { "code": u.row.get("currentPlanCode"), "name": u.row.get("currentPlanName"), "price": managed_monthly_price(num_of(&u.row, "currentPrice"), managed) },
        "toPlan": { "code": u.row.get("targetPlanCode"), "name": u.row.get("targetPlanName"), "price": managed_monthly_price(num_of(&u.row, "targetPrice"), managed) },
        "amount": u.amount,
        "remainingFraction": u.fraction,
        "renewsAt": u.row.get("periodEndsAt"),
        "billingMonths": u.row.get("billingMonths"),
        "managed": managed,
        "newCycle": u.row.get("freeServer").is_some_and(truthy),
    }))
}

pub async fn create_upgrade(state: &AppState, user_id: &str, instance_id: &str, target: &str) -> Result<Value> {
    let client = state.db.connect_client().await?;
    client.begin().await?;
    let created: Result<Value> = async {
        let u = load_upgrade(&client, user_id, instance_id, target, true).await?;
        let existing = client.query("select id from public.yts_plan_changes where instance_id=$1 and status in ('pending_payment','paid','applying')", params![instance_id]).await?;
        if existing.first().is_some() {
            return Err(Error::msg("Another upgrade is already in progress"));
        }
        let row = &u.row;
        let change = client
            .query(
                "insert into public.yts_plan_changes
        (user_id, instance_id, from_plan_code, to_plan_code, status, payment_mode, amount,
         remaining_fraction, period_started_at, period_ends_at, paid_at)
       values ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11) returning id",
                params![
                    user_id,
                    instance_id,
                    str_of(row, "currentPlanCode"),
                    str_of(row, "targetPlanCode"),
                    "paid",
                    "credit",
                    u.amount,
                    u.fraction,
                    opt(row, "periodStartedAt"),
                    opt(row, "periodEndsAt"),
                    iso_ms(crate::util::now_ms())
                ],
            )
            .await?;
        let change_id = change.first().map(|r| str_of(r, "id").to_string()).unwrap_or_default();
        let order_id = opt(row, "orderId");
        add_ledger_entry(
            state,
            Some(&client),
            &LedgerInput {
                user_id: user_id.into(),
                order_id: order_id.map(str::to_string),
                kind: "upgrade".into(),
                description: "LXC plan upgrade".into(),
                amount: -u.amount,
                idempotency_key: Some(format!("upgrade:{change_id}")),
                ..Default::default()
            },
        )
        .await?;
        let managed = row.get("managed").is_some_and(truthy);
        insert_event(
            &client,
            Event {
                user_id,
                order_id,
                instance_id,
                level: "info",
                message: "Paid plan upgrade queued".into(),
                key: Some(format!("upgrade-created:{change_id}")),
                metadata: json!({ "from": row.get("currentPlanCode"), "to": row.get("targetPlanCode"), "amount": u.amount, "billingMonths": row.get("billingMonths"), "managed": managed }),
                email: None,
            },
        )
        .await?;
        Ok(json!({
            "changeId": change_id,
            "amount": u.amount,
            "quote": { "fromPlan": row.get("currentPlanName"), "toPlan": row.get("targetPlanName"), "renewsAt": row.get("periodEndsAt"), "billingMonths": row.get("billingMonths"), "managed": managed },
        }))
    }
    .await;
    match created {
        Ok(v) => {
            client.commit().await?;
            Ok(v)
        }
        Err(e) => {
            client.rollback().await;
            Err(e)
        }
    }
}

pub async fn apply_paid_plan_change(state: &AppState, change_id: &str) -> Result<()> {
    let change = state
        .db
        .query(
            r#"select c.id, c.user_id as "userId", c.instance_id as "instanceId", i.order_id as "orderId",
            i.lxd_name as "lxdName", i.hostname, c.from_plan_code as "fromPlanCode", c.to_plan_code as "toPlanCode",
            p.name as "targetPlanName", p.lxd_profile as "targetProfile", p.disk_gb as "targetDiskGb",
            i.storage_addon_blocks as "storageAddonBlocks", c.amount, c.status,
            -- Only an upgrade from a free server starts a period later than the current one.
            c.period_started_at > i.billing_cycle_started_at as "newCycle"
     from public.yts_plan_changes c
     join public.yts_instances i on i.id=c.instance_id
     join public.yts_plans p on p.code=c.to_plan_code
     where c.id=$1"#,
            params![change_id],
        )
        .await?
        .into_first();
    let Some(change) = change.filter(|c| str_of(c, "status") == "paid") else { return Ok(()) };
    let instance_id = str_of(&change, "instanceId").to_string();
    let Some(_guard) = state.instance_operation(&instance_id) else { return Ok(()) };
    let id = str_of(&change, "id").to_string();
    let user_id = str_of(&change, "userId");
    let order_id = opt(&change, "orderId");
    let hostname = str_of(&change, "hostname");
    let lxd_name = str_of(&change, "lxdName");
    let target_name = str_of(&change, "targetPlanName");
    let amount = num_of(&change, "amount");
    let applied: Result<()> = async {
        let claimed = state
            .db
            .query("update public.yts_plan_changes set status='applying', updated_at=now() where id=$1 and status='paid' returning id", params![&id])
            .await?;
        if claimed.first().is_none() {
            return Ok(());
        }
        let host = crate::hosts::for_instance_id(&state.db, &instance_id).await?;
        apply_instance_plan_profile(&host, lxd_name, str_of(&change, "targetProfile")).await?;
        let blocks = int(&change, "storageAddonBlocks");
        if blocks > 0 {
            resize_instance_root_disk(&host, lxd_name, (num_of(&change, "targetDiskGb") + (blocks * STORAGE_ADDON_GB_PER_BLOCK) as f64) as i64).await?;
        }
        let client = state.db.connect_client().await?;
        client.begin().await?;
        let committed: Result<()> = async {
            client
                .query("update public.yts_instances set plan_code=$1, updated_at=now() where id=$2", params![str_of(&change, "toPlanCode"), &instance_id])
                .await?;
            client
                .query(
                    "update public.yts_allocations set plan_code=$1, updated_at=now() where instance_id=$2",
                    params![str_of(&change, "toPlanCode"), &instance_id],
                )
                .await?;
            if change.get("newCycle").is_some_and(truthy) {
                // The customer bought this: paid month from the purchase date, renewing automatically.
                client
                    .query(
                        "update public.yts_instances i
           set auto_renew=true, billing_months=1, billing_status='active',
               billing_cycle_started_at=c.period_started_at, renews_at=c.period_ends_at,
               cancel_at=null, cancellation_requested_at=null, delete_at=null, grace_ends_at=null,
               suspended_at=null, renewal_attempts=0, next_renewal_attempt_at=null
           from public.yts_plan_changes c
           where c.id=$1 and i.id=c.instance_id",
                        params![&id],
                    )
                    .await?;
            }
            client.query("update public.yts_plan_changes set status='completed', completed_at=now(), updated_at=now() where id=$1", params![&id]).await?;
            create_paid_documents(
                &client,
                PaidDocuments {
                    user_id,
                    order_id,
                    plan_change_id: Some(Some(&id)),
                    amount,
                    description: format!("{target_name} prorated plan upgrade"),
                    key: format!("upgrade:{id}"),
                    metadata: json!({ "from": change.get("fromPlanCode"), "to": change.get("toPlanCode"), "instanceId": instance_id }),
                },
            )
            .await?;
            insert_event(
                &client,
                Event {
                    user_id,
                    order_id,
                    instance_id: &instance_id,
                    level: "info",
                    message: format!("Server upgraded to {target_name}"),
                    key: Some(format!("upgrade-completed:{id}")),
                    metadata: json!({ "from": change.get("fromPlanCode"), "to": change.get("toPlanCode"), "amount": amount }),
                    email: Some(Email {
                        template: "upgrade-completed",
                        subject: format!("Server upgraded - {hostname}"),
                        payload: json!({ "hostname": hostname, "fromPlan": change.get("fromPlanCode"), "toPlan": target_name, "amount": amount }),
                    }),
                },
            )
            .await?;
            Ok(())
        }
        .await;
        match committed {
            Ok(()) => client.commit().await?,
            Err(e) => {
                client.rollback().await;
                return Err(e);
            }
        }
        drop(client);
        // A larger plan includes more extra ports. Never fail (or refund) a completed upgrade over them.
        if let Err(e) = ensure_instance_extra_ports(state, &host, lxd_name).await {
            tracing::warn!("Unable to update the extra ports of {lxd_name}: {e}");
        }
        Ok(())
    }
    .await;
    if let Err(error) = applied {
        let client = state.db.connect_client().await?;
        client.begin().await?;
        let refunded: Result<()> = async {
            let locked = client.query("select status from public.yts_plan_changes where id=$1 for update", params![&id]).await?;
            if locked.first().map(|r| str_of(r, "status")) == Some("applying") {
                add_ledger_entry(
                    state,
                    Some(&client),
                    &LedgerInput {
                        user_id: user_id.into(),
                        order_id: order_id.map(str::to_string),
                        kind: "refund".into(),
                        description: "Refund for failed plan upgrade".into(),
                        amount,
                        idempotency_key: Some(format!("upgrade-refund:{id}")),
                        ..Default::default()
                    },
                )
                .await?;
                // Leave 'applying', or no later upgrade of this server could ever start.
                client
                    .query(
                        "update public.yts_plan_changes set status='refunded', error_message=$2, updated_at=now() where id=$1",
                        params![&id, crate::util::js_slice(&error.message, 500)],
                    )
                    .await?;
                insert_event(
                    &client,
                    Event {
                        user_id,
                        order_id,
                        instance_id: &instance_id,
                        level: "error",
                        message: "Plan upgrade failed and was refunded to account credit".into(),
                        key: Some(format!("upgrade-refunded:{id}")),
                        metadata: json!({}),
                        email: Some(Email {
                            template: "upgrade-refunded",
                            subject: format!("Upgrade refunded - {hostname}"),
                            payload: json!({ "hostname": hostname, "fromPlan": change.get("fromPlanCode"), "toPlan": target_name, "amount": amount }),
                        }),
                    },
                )
                .await?;
            }
            Ok(())
        }
        .await;
        match refunded {
            Ok(()) => client.commit().await?,
            Err(_) => client.rollback().await,
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::kept_after_expiry;

    #[test]
    fn only_named_servers_are_kept_after_expiry() {
        assert!(kept_after_expiry(Some("aaa111, bbb222"), "bbb222"));
        assert!(!kept_after_expiry(Some("aaa111"), "aaa11"));
        assert!(!kept_after_expiry(Some(" , "), ""));
        assert!(!kept_after_expiry(None, "aaa111"));
    }
}
