//! Background sync of LXD state into the database, isolation and UDP sweeps
//! (lxd-reconcile.ts, network-isolation.ts, udp-port-sweep.ts, instance-name.ts).

use std::collections::HashMap;

use serde_json::Value;

use crate::db::Db;
use crate::error::{Error, Result};
use crate::lxd;
use crate::network::{self, IsolationInput, Plan};
use crate::params;
use crate::state::AppState;
use crate::util::str_of;

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct ReconcileResult {
    pub scanned: u64,
    pub synced: u64,
    pub removed: u64,
}

/// SQL expression of an instance's host id (`i` = yts_instances, `o` = its order).
pub const INSTANCE_HOST_SQL: &str = "coalesce(i.host_id, o.host_id, 'kmerhosting-server-1')";

/// The LXD inventory of every host that has servers, keyed by (host id, instance name). A host
/// that cannot be listed, or answers an empty list while the database has servers on it, is left
/// out: its servers are skipped, never treated as missing.
pub async fn inventory_by_host(db: &crate::db::Database, host_ids: &[String]) -> HashMap<(String, String), Value> {
    let mut merged = HashMap::new();
    let mut seen = std::collections::HashSet::new();
    for host_id in host_ids {
        if !seen.insert(host_id.clone()) {
            continue;
        }
        let host = match crate::hosts::get(db, host_id).await {
            Ok(h) => h,
            Err(e) => {
                tracing::error!("Unknown LXD host {host_id} during inventory: {e}");
                continue;
            }
        };
        match lxd::shared_lxd_instances(&host).await {
            Ok(containers) if containers.is_empty() => {
                tracing::error!("Skipping the LXD inventory of {host_id}: empty list while database instances exist");
            }
            Ok(containers) => {
                for c in containers.iter() {
                    merged.insert((host_id.clone(), str_of(c, "name").to_string()), c.clone());
                }
            }
            Err(e) => tracing::error!("Unable to list LXD instances on {host_id} for inventory reconciliation: {e}"),
        }
    }
    merged
}

pub async fn reconcile_lxd_inventory(state: &AppState, user_id: Option<&str>, sync_present: bool) -> Result<ReconcileResult> {
    let client = state.db.connect_client().await?;
    let mut sql = format!(
        r#"select i.id,i.order_id as "orderId",i.user_id as "userId",i.lxd_name as "lxdName",i.status,{INSTANCE_HOST_SQL} as "hostId"
       from public.yts_instances i left join public.yts_orders o on o.id=i.order_id
       where i.status <> 'deleted'"#,
    );
    let mut args = params![];
    if let Some(user_id) = user_id {
        args.push(user_id.into());
        sql.push_str(" and i.user_id=$1");
    }
    sql.push_str("\n       order by i.created_at asc");
    let result = client.query(&sql, args).await?;
    if result.rows.is_empty() {
        return Ok(ReconcileResult { scanned: 0, synced: 0, removed: 0 });
    }
    let host_ids: Vec<String> = result.rows.iter().map(|r| str_of(r, "hostId").to_string()).collect();
    let by_name = inventory_by_host(&state.db, &host_ids).await;
    let mut synced = 0;
    let ipv4_sql = network::instance_ipv4_sql("i", Some("coalesce($2, i.ipv4)"));
    for instance in &result.rows {
        let lxd_name = str_of(instance, "lxdName");
        let Some(container) = by_name.get(&(str_of(instance, "hostId").to_string(), lxd_name.to_string())) else {
            tracing::warn!("Skipping missing LXD instance during reconciliation; explicit deletion is required {lxd_name}");
            continue;
        };
        // A test copy (DEPLOY-TEST.md) only reads: production keeps the stored status up to date.
        if !sync_present || crate::config::test_mode() || state.is_instance_operation_active(str_of(instance, "id")) {
            continue;
        }
        let (ipv4, ipv6) = lxd::get_lxd_addresses(Some(container));
        let status = lxd::status_of(container);
        client
            .query(
                &format!(
                    "update public.yts_instances i set status=$1, ipv4={ipv4_sql},
           ipv6=coalesce($3, i.ipv6), updated_at=now()
         where i.id=$4 and i.status <> 'deleted' and (i.status is distinct from $1
           or i.ipv4 is distinct from {ipv4_sql}
           or i.ipv6 is distinct from coalesce($3, i.ipv6))"
                ),
                params![status, ipv4, ipv6, str_of(instance, "id")],
            )
            .await?;
        synced += 1;
    }
    Ok(ReconcileResult { scanned: result.row_count, synced, removed: 0 })
}

#[derive(Debug, Default)]
pub struct IsolationSweepResult {
    pub applied: Vec<String>,
    pub already_isolated: Vec<String>,
    pub skipped: Vec<(String, String)>,
    pub failed: Vec<(String, String)>,
}

/// Locks the NIC of every existing server to its allocated private IPv4 (network-isolation.ts).
pub async fn sweep_instance_network_isolation(state: &AppState) -> Result<IsolationSweepResult> {
    let mut result = IsolationSweepResult::default();
    let rows = state
        .db
        .query(
            &format!(
                r#"select i.id,i.lxd_name as "lxdName",i.status,host(a.private_ipv4) as "allocatedIpv4",{INSTANCE_HOST_SQL} as "hostId"
     from public.yts_instances i
     left join public.yts_orders o on o.id=i.order_id
     join public.yts_allocations a on a.instance_id=i.id and a.status in ('reserved','active')
     where i.status not in ('deleted','deploying')
     order by i.created_at asc"#
            ),
            params![],
        )
        .await?;
    if rows.rows.is_empty() {
        return Ok(result);
    }
    let host_ids: Vec<String> = rows.rows.iter().map(|r| str_of(r, "hostId").to_string()).collect();
    let containers = inventory_by_host(&state.db, &host_ids).await;
    for row in &rows.rows {
        let lxd_name = str_of(row, "lxdName").to_string();
        let Some(container) = containers.get(&(str_of(row, "hostId").to_string(), lxd_name.clone())) else {
            result.skipped.push((lxd_name, "not found in LXD".into()));
            continue;
        };
        if state.is_instance_operation_active(str_of(row, "id")) {
            result.skipped.push((lxd_name, "an operation is in progress".into()));
            continue;
        }
        let eth0 = lxd::eth0_ipv4_addresses(Some(container));
        let plan = network::plan_instance_isolation(&IsolationInput {
            allocated_ipv4: str_of(row, "allocatedIpv4"),
            status: container.get("status").and_then(Value::as_str),
            device: container.pointer("/expanded_devices/eth0"),
            eth0_ipv4: eth0,
            network_config: container.pointer("/config/user.network-config").and_then(Value::as_str),
        });
        match plan {
            Plan::Ok => result.already_isolated.push(lxd_name),
            Plan::Skip(reason) => result.skipped.push((lxd_name, reason)),
            Plan::Apply(_) => match isolate(state, str_of(row, "hostId"), &lxd_name, str_of(row, "allocatedIpv4")).await {
                Ok(_) => result.applied.push(lxd_name),
                Err(e) => result.failed.push((lxd_name, e.message)),
            },
        }
    }
    Ok(result)
}

async fn isolate(state: &AppState, host_id: &str, lxd_name: &str, ipv4: &str) -> Result<bool> {
    let host = crate::hosts::get(&state.db, host_id).await?;
    lxd::ensure_instance_network_isolation(&host, lxd_name, ipv4).await
}

/// Runs the sweep once per server process, at startup.
pub fn start_network_isolation_sweep(state: &AppState) {
    if !state.start_once("network-isolation-sweep") {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        match sweep_instance_network_isolation(&state).await {
            Ok(result) => {
                tracing::info!(
                    "Network isolation sweep: {} applied, {} already isolated, {} skipped, {} failed",
                    result.applied.len(),
                    result.already_isolated.len(),
                    result.skipped.len(),
                    result.failed.len()
                );
                for name in &result.applied {
                    tracing::info!("Network isolation applied to {name}");
                }
                for (name, reason) in &result.skipped {
                    tracing::warn!("Network isolation skipped for {name}: {reason}");
                }
                for (name, error) in &result.failed {
                    tracing::error!("Network isolation failed for {name}: {error}");
                }
            }
            Err(e) => tracing::error!("Network isolation sweep failed: {e}"),
        }
    });
}

/// Opens the UDP port and the plan's extra ports of every existing server, once, at startup.
pub fn start_udp_port_sweep(state: &AppState) {
    if !state.start_once("udp-port-sweep") {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        if let Err(e) = udp_sweep(&state).await {
            tracing::error!("UDP port sweep failed: {e}");
        }
    });
}

async fn udp_sweep(state: &AppState) -> Result<()> {
    let rows = state
        .db
        .query(
            &format!(
                r#"select i.id, i.lxd_name as "lxdName", {INSTANCE_HOST_SQL} as "hostId"
     from public.yts_instances i left join public.yts_orders o on o.id=i.order_id
     where i.status not in ('deleted','deploying') order by i.created_at asc"#
            ),
            params![],
        )
        .await?;
    for row in &rows.rows {
        if state.is_instance_operation_active(str_of(row, "id")) {
            continue;
        }
        let name = str_of(row, "lxdName");
        let host = match crate::hosts::get(&state.db, str_of(row, "hostId")).await {
            Ok(h) => h,
            Err(e) => {
                tracing::error!("UDP port skipped for {name}: {e}");
                continue;
            }
        };
        match lxd::ensure_instance_udp_port(state, &host, name).await {
            Ok(network::UdpPortPlan::Apply { .. }) => tracing::info!("UDP port opened on {name}"),
            Ok(network::UdpPortPlan::Skip(reason)) => tracing::info!("UDP port skipped for {name}: {reason}"),
            Ok(_) => {}
            Err(e) => tracing::error!("UDP port failed for {name}: {e}"),
        }
        match lxd::ensure_instance_extra_ports(state, &host, name).await {
            Ok(network::ExtraPortsPlan::Apply { .. }) => tracing::info!("Extra ports updated on {name}"),
            Ok(_) => {}
            Err(e) => tracing::error!("Extra ports failed for {name}: {e}"),
        }
    }
    Ok(())
}

/// LXD refuses instance names made only of digits ("Name cannot be a number").
pub fn is_valid_short_instance_name(name: &str) -> bool {
    name.len() == 6 && name.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)) && name.bytes().any(|c| (b'a'..=b'f').contains(&c))
}

fn random_short_name() -> String {
    loop {
        let bytes: [u8; 3] = rand::random();
        let candidate = hex::encode(bytes);
        if is_valid_short_instance_name(&candidate) {
            return candidate;
        }
    }
}

async fn is_available(client: &Db, candidate: &str) -> Result<bool> {
    let result = client
        .query(
            "select not exists (
       select 1 from public.yts_orders where lower(hostname)=lower($1)
     ) and not exists (
       select 1 from public.yts_instances
       where lower(hostname)=lower($1) or lower(lxd_name)=lower($1)
     ) as available",
            params![candidate],
        )
        .await?;
    Ok(result.first().and_then(|r| r.get("available")).is_some_and(crate::util::truthy))
}

pub async fn allocate_short_instance_name(client: &Db, preferred: Option<&str>) -> Result<String> {
    client.query("select pg_advisory_xact_lock(hashtext('yts-instance-name-allocation'))", params![]).await?;
    let normalized = preferred.unwrap_or("").trim().to_lowercase();
    if is_valid_short_instance_name(&normalized) && is_available(client, &normalized).await? {
        return Ok(normalized);
    }
    for _ in 0..32 {
        let candidate = random_short_name();
        if is_available(client, &candidate).await? {
            return Ok(candidate);
        }
    }
    Err(Error::msg("INSTANCE_NAME_ALLOCATION_FAILED"))
}

#[cfg(test)]
mod tests {
    use super::*;

    // tests/instance-name.test.ts
    #[test]
    fn short_names() {
        assert!(!is_valid_short_instance_name("734656"));
        assert!(!is_valid_short_instance_name("000000"));
        assert!(is_valid_short_instance_name("73465a"));
        assert!(is_valid_short_instance_name("abcdef"));
        assert!(!is_valid_short_instance_name("abc12"));
        assert!(!is_valid_short_instance_name("ABC123"));
        assert!(is_valid_short_instance_name("a1b2c3"));
        assert!(!is_valid_short_instance_name("123456"));
        assert!(!is_valid_short_instance_name("A1B2C3"));
        assert!(!is_valid_short_instance_name("a1b2c"));
        assert!(!is_valid_short_instance_name("g1b2c3"));
        for _ in 0..200 {
            assert!(is_valid_short_instance_name(&random_short_name()));
        }
    }
}
