//! Operating system reinstall (src/lib/server/instance-reinstall.ts). A reinstall starts from
//! zero: disk, snapshots, catalog apps and every web domain or free subdomain route are removed.
//! Free subdomain labels stay reserved. The caller holds the instance operation lock.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::{Value, json};

use crate::customer_text;
use crate::domain_proxy::remove_instance_domain_proxies;
use crate::error::Result;
use crate::hosts::Host;
use crate::instance_access::{Owned, get_owned_instance, record_instance_event};
use crate::instance_apps::forget_instance_apps;
use crate::lxd::{self, ReinstallOptions, ReinstallResult, finish_reinstall, reinstall_instance};
use crate::network::instance_ipv4_sql;
use crate::params;
use crate::reconcile::{FailureCount, ops_alert};
use crate::state::AppState;
use crate::util::str_of;

fn options<'a>(instance: &'a Owned, distribution: &'a str, ssh_public_key: Option<&'a str>) -> ReinstallOptions<'a> {
    ReinstallOptions {
        name: instance.lxd_name(),
        distribution,
        ipv4: instance.opt("ipv4"),
        ssh_port: instance.i("sshPort"),
        ssh_public_key,
        storage_gb: Some((instance.n("diskGb").max(0.0) + instance.n("storageAddonBlocks").max(0.0) * 30.0) as i64),
    }
}

/// Every event of a reinstall carries `reinstall`: started, setup (new system on the disk),
/// unfinished (setup failed), done or failed. The repair below looks for the unfinished ones.
async fn record(state: &AppState, instance: &Owned, level: &str, message: &str, step: &str, details: Value) {
    let details = crate::routes::spread(details, json!({ "reinstall": step }));
    if let Err(e) = record_instance_event(&state.db, instance, level, message, details).await {
        tracing::error!("Unable to record the reinstall of {}: {e}", instance.lxd_name());
    }
}

async fn save_finished(state: &AppState, instance: &Owned, distribution: &str, result: &ReinstallResult) -> Result<()> {
    state
        .db
        .query(
            &format!(
                "update public.yts_instances
       set distribution=$1, status=$2, ipv4={}, ipv6=$4, updated_at=now()
       where id=$5",
                instance_ipv4_sql("yts_instances", Some("$3"))
            ),
            params![distribution, result.status, &result.ipv4, result.ipv6.as_deref(), instance.id()],
        )
        .await?;
    Ok(())
}

pub async fn reinstall_and_wipe(state: &AppState, instance: &Owned, distribution: &str, ssh_public_key: Option<&str>, via: &str) {
    let suffix = if via == "api" { " through the public API" } else { "" };
    let details = json!({ "from": instance.v("distribution"), "to": distribution });
    let with_error = |e: &crate::error::Error| crate::routes::spread(details.clone(), json!({ "error": e.message }));
    let host = match instance.host(&state.db).await {
        Ok(host) => host,
        Err(e) => {
            let _ = state.db.query("update public.yts_instances set status=$1, updated_at=now() where id=$2", params![instance.status(), instance.id()]).await;
            return record(state, instance, "error", customer_text::REINSTALL_NOT_STARTED, "failed", with_error(&e)).await;
        }
    };
    let was_running = instance.status() == "running";
    let rebuilt = AtomicBool::new(false);
    let result = reinstall_instance(&host, options(instance, distribution, ssh_public_key), || async {
        rebuilt.store(true, Ordering::SeqCst);
        // The new system is on the disk: show it even if a later setup step fails.
        let _ = state.db.query("update public.yts_instances set distribution=$1, updated_at=now() where id=$2", params![distribution, instance.id()]).await;
        record(state, instance, "info", customer_text::REINSTALL_SETUP, "setup", details.clone()).await;
        // The old system is gone: its apps and domains must go too.
        wipe_instance_extras(state, instance).await;
    })
    .await;
    let outcome: Result<usize> = async {
        let result = result?;
        save_finished(state, instance, distribution, &result).await?;
        Ok(result.snapshots_deleted)
    }
    .await;
    let error = match outcome {
        Ok(snapshots) => {
            let message = format!("{}{suffix}", customer_text::REINSTALL_DONE);
            let details = crate::routes::spread(details.clone(), json!({ "snapshotsDeleted": snapshots }));
            return record(state, instance, "warning", &message, "done", details).await;
        }
        Err(e) => e,
    };
    tracing::error!("Reinstall of {} failed: {error}", instance.lxd_name());
    let rebuilt = rebuilt.load(Ordering::SeqCst);
    if !rebuilt && was_running {
        restart_old_system(&host, instance.lxd_name()).await;
    }
    save_real_status(state, instance, &host).await;
    let (level, message, step) = if rebuilt {
        ("warning", customer_text::REINSTALL_UNFINISHED, "unfinished")
    } else if error.is(lxd::NOTHING_CHANGED) && error.code() == lxd::IMAGE_MISSING {
        ("error", customer_text::SYSTEM_UNAVAILABLE, "failed")
    } else if error.is(lxd::NOTHING_CHANGED) {
        ("error", customer_text::REINSTALL_NOT_STARTED, "failed")
    } else {
        ("error", customer_text::REINSTALL_FAILED, "failed")
    };
    record(state, instance, level, message, step, with_error(&error)).await;
}

/// A failed rebuild can leave the old system stopped: a server that was running starts again.
async fn restart_old_system(host: &Host, name: &str) {
    let stopped = lxd::reachable_instance(host, name).await.is_some_and(|i| lxd::status_of(&i) == "stopped");
    if stopped && let Err(e) = lxd::perform_instance_action(host, name, "start").await {
        tracing::error!("{name} did not start again after a failed reinstall: {e}");
    }
}

/// Without an answer the server is shown as running or stopped as before; the regular status check
/// corrects it.
async fn save_real_status(state: &AppState, instance: &Owned, host: &Host) {
    let current = lxd::reachable_instance(host, instance.lxd_name()).await;
    let status = current.as_ref().map(lxd::status_of).unwrap_or(if instance.status() == "deploying" { "running" } else { instance.status() });
    let _ = state.db.query("update public.yts_instances set status=$1, updated_at=now() where id=$2", params![status, instance.id()]).await;
}

/// How often unfinished setups are continued, and for how long.
const REPAIR_EVERY: Duration = Duration::from_secs(300);
const REPAIR_SQL: &str = r#"select e.instance_id::text as "instanceId", e.user_id::text as "userId", e.id::text as "eventId", e.metadata->>'to' as distribution,
            o.ssh_public_key as "sshPublicKey",
            exists (select 1 from public.yts_events p where p.instance_id=e.instance_id and p.id > e.id
                    and p.message like 'Root password changed%') as "ownPassword",
            exists (select 1 from public.yts_events p where p.instance_id=e.instance_id and p.id > e.id
                    and p.message = 'Instance stop completed') as "stoppedByOwner"
     from (select distinct on (instance_id) instance_id, user_id, id, metadata
             from public.yts_events
            where created_at > now() - interval '48 hours' and metadata->>'reinstall' is not null
            order by instance_id, id desc) e
     join public.yts_instances i on i.id=e.instance_id and i.status <> 'deleted'
     left join public.yts_orders o on o.id=i.order_id
     where e.metadata->>'reinstall' in ('setup','unfinished')
       and i.billing_status in ('active','cancellation_scheduled')"#;
/// Failed passes in a row before the Admin Console is told.
const REPAIR_ALERT_AFTER: u32 = 2;

/// Continues the setup of a new system that did not finish: a busy moment, or a restart of the
/// portal. Looks at startup, then every five minutes.
pub fn start_setup_repair(state: &AppState) {
    if !state.start_once("setup-repair") {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        let mut failures = FailureCount::default();
        let mut interval = tokio::time::interval(REPAIR_EVERY);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            interval.tick().await;
            if let Err(e) = repair_setups(&state, &mut failures).await {
                tracing::error!("Setup repair failed: {e}");
            }
        }
    });
}

async fn repair_setups(state: &AppState, failures: &mut FailureCount) -> Result<()> {
    for row in state.db.query(REPAIR_SQL, params![]).await?.rows {
        let Some(instance) = get_owned_instance(&state.db, str_of(&row, "userId"), str_of(&row, "instanceId")).await? else { continue };
        // A reinstall still running, or another action: the next pass looks again.
        let Some(_guard) = state.instance_operation(instance.id()) else { continue };
        let name = instance.lxd_name();
        let key = format!("reinstall:{name}");
        let user_id = Some(instance.user_id());
        match repair_setup(state, &instance, &row).await {
            Ok(false) => {}
            Ok(true) => {
                tracing::info!("Setup of {name} finished");
                if failures.succeeded(&key, REPAIR_ALERT_AFTER) {
                    let text = format!("The new system of {name} is ready");
                    ops_alert(state, &key, "Finish a reinstall", user_id, "setup_unfinished", &text, REPAIR_ALERT_AFTER, "recovered").await;
                }
            }
            Err(e) => {
                tracing::error!("Setup of {name} still unfinished: {e}");
                if failures.failed(&key, REPAIR_ALERT_AFTER) {
                    let text = format!("{name} has its new system but SSH is not ready: check it by hand");
                    ops_alert(state, &key, "Finish a reinstall", user_id, "setup_unfinished", &text, REPAIR_ALERT_AFTER, "failed").await;
                }
            }
        }
    }
    Ok(())
}

/// True when the server is ready, false when there is nothing to do now.
async fn repair_setup(state: &AppState, instance: &Owned, row: &Value) -> Result<bool> {
    let host = instance.host(&state.db).await?;
    let name = instance.lxd_name();
    let distribution = str_of(row, "distribution");
    let flag = |key: &str| row.get(key).is_some_and(crate::util::truthy);
    let Some(runtime) = lxd::get_lxd_instance(&host, name).await? else { return Err("the server does not exist".into()) };
    if lxd::status_of(&runtime) != "running" && flag("stoppedByOwner") {
        return Ok(false);
    }
    if !lxd::is_ssh_ready(&host, name).await {
        // A password chosen by the customer meanwhile is kept.
        let password = (!flag("ownPassword")).then(lxd::random_password);
        let options = options(instance, distribution, row.get("sshPublicKey").and_then(Value::as_str));
        let result = finish_reinstall(&host, &options, password.as_deref()).await?;
        save_finished(state, instance, distribution, &result).await?;
    }
    record(state, instance, "warning", customer_text::REINSTALL_DONE, "done", json!({ "to": distribution })).await;
    Ok(true)
}

async fn wipe_instance_extras(state: &AppState, instance: &Owned) {
    // Apps first: they own some of the domain routes.
    if let Err(e) = forget_instance_apps(state, instance).await {
        tracing::error!("App cleanup after reinstall failed: {e}");
    }
    let domains =
        state.db.query("select domain from public.yts_instance_domains where instance_id=$1", params![instance.id()]).await.map(|r| r.rows).unwrap_or_default();
    if let Err(e) = remove_instance_domain_proxies(state, instance.id()).await {
        tracing::error!("Domain cleanup after reinstall failed: {e}");
    }
    if !domains.is_empty() {
        let names: Vec<&str> = domains.iter().map(|r| str_of(r, "domain")).collect();
        let _ = record_instance_event(
            &state.db,
            instance,
            "warning",
            "Web domains and subdomains removed by the operating system reinstall",
            json!({ "domains": names }),
        )
        .await;
    }
}
