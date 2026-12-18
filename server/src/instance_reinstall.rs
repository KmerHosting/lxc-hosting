//! Operating system reinstall (src/lib/server/instance-reinstall.ts). A reinstall starts from
//! zero: disk, snapshots, catalog apps and every web domain or free subdomain route are removed.
//! Free subdomain labels stay reserved. The caller holds the instance operation lock.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Value, json};

use crate::domain_proxy::remove_instance_domain_proxies;
use crate::instance_access::{Owned, record_instance_event};
use crate::instance_apps::forget_instance_apps;
use crate::lxd::{ReinstallOptions, get_lxd_instance, map_lxd_status, reinstall_instance};
use crate::network::instance_ipv4_sql;
use crate::params;
use crate::state::AppState;
use crate::util::str_of;

pub async fn reinstall_and_wipe(state: &AppState, instance: &Owned, distribution: &str, ssh_public_key: Option<&str>, via: &str) {
    let suffix = if via == "api" { " through the public API" } else { "" };
    let rebuilt = Arc::new(AtomicBool::new(false));
    let storage_gb = (instance.n("diskGb").max(0.0) + instance.n("storageAddonBlocks").max(0.0) * 30.0) as i64;
    let flag = rebuilt.clone();
    let db = state.db.clone();
    let id = instance.id().to_string();
    let dist = distribution.to_string();
    let host = match instance.host(&state.db).await {
        Ok(host) => host,
        Err(e) => {
            let _ = record_instance_event(&state.db, instance, "error", "Operating system reinstall failed", json!({ "to": distribution, "error": e.message }))
                .await;
            return;
        }
    };
    let result = reinstall_instance(
        &host,
        ReinstallOptions {
            name: instance.lxd_name(),
            distribution,
            ipv4: instance.opt("ipv4"),
            ssh_port: instance.i("sshPort"),
            ssh_public_key,
            storage_gb: Some(storage_gb),
        },
        move || async move {
            flag.store(true, Ordering::SeqCst);
            // The new system is on the disk: show it even if a later setup step fails.
            let _ = db.query("update public.yts_instances set distribution=$1, updated_at=now() where id=$2", params![&dist, &id]).await;
        },
    )
    .await;
    let outcome: crate::error::Result<()> = async {
        let result = result?;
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
        wipe_instance_extras(state, instance).await;
        record_instance_event(
            &state.db,
            instance,
            "warning",
            &format!("Operating system reinstalled{suffix}"),
            json!({ "from": instance.v("distribution"), "to": distribution, "snapshotsDeleted": result.snapshots_deleted }),
        )
        .await?;
        Ok(())
    }
    .await;
    if let Err(e) = outcome {
        // The old system is gone once the rebuild ran: its apps and domains must go too.
        if rebuilt.load(Ordering::SeqCst) {
            wipe_instance_extras(state, instance).await;
        }
        let current = get_lxd_instance(&host, instance.lxd_name()).await.ok().flatten();
        let status = match &current {
            Some(c) => map_lxd_status(c.get("status").and_then(Value::as_str)),
            None => "failed",
        };
        let _ = state.db.query("update public.yts_instances set status=$1, updated_at=now() where id=$2", params![status, instance.id()]).await;
        let _ = record_instance_event(
            &state.db,
            instance,
            "error",
            "Operating system reinstall failed",
            json!({ "from": instance.v("distribution"), "to": distribution, "error": e.message }),
        )
        .await;
    }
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
