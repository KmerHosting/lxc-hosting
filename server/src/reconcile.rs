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

pub async fn reconcile_lxd_inventory(state: &AppState, user_id: Option<&str>, sync_present: bool) -> Result<ReconcileResult> {
    let client = state.db.connect_client().await?;
    let containers = match lxd::list_lxd_instances().await {
        Ok(c) => c,
        Err(e) => {
            tracing::error!("Unable to list LXD instances for inventory reconciliation: {e}");
            return Ok(ReconcileResult::default());
        }
    };
    // A transient empty LXD inventory must never delete all customer records.
    if containers.is_empty() {
        let expected = client.query("select count(*)::text as count from public.yts_instances where status <> 'deleted'", params![]).await?;
        if expected.first().map(|r| crate::util::num_of(r, "count")).unwrap_or(0.0) > 0.0 {
            tracing::error!("Skipping LXD reconciliation: empty inventory while database instances exist");
            return Ok(ReconcileResult::default());
        }
    }
    let by_name: HashMap<String, Value> = containers.into_iter().map(|c| (str_of(&c, "name").to_string(), c)).collect();
    let mut sql = String::from(
        r#"select i.id,i.order_id as "orderId",i.user_id as "userId",i.lxd_name as "lxdName",i.status
       from public.yts_instances i
       where i.status <> 'deleted'"#,
    );
    let mut args = params![];
    if let Some(user_id) = user_id {
        args.push(user_id.into());
        sql.push_str(" and i.user_id=$1");
    }
    sql.push_str("\n       order by i.created_at asc");
    let result = client.query(&sql, args).await?;
    let mut synced = 0;
    let ipv4_sql = network::instance_ipv4_sql("i", Some("coalesce($2, i.ipv4)"));
    for instance in &result.rows {
        let lxd_name = str_of(instance, "lxdName");
        let Some(container) = by_name.get(lxd_name) else {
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
         where i.id=$4 and (i.status is distinct from $1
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
            r#"select i.id,i.lxd_name as "lxdName",i.status,host(a.private_ipv4) as "allocatedIpv4"
     from public.yts_instances i
     join public.yts_allocations a on a.instance_id=i.id and a.status in ('reserved','active')
     where i.status not in ('deleted','deploying')
     order by i.created_at asc"#,
            params![],
        )
        .await?;
    if rows.rows.is_empty() {
        return Ok(result);
    }
    let containers: HashMap<String, Value> = lxd::list_lxd_instances().await?.into_iter().map(|c| (str_of(&c, "name").to_string(), c)).collect();
    for row in &rows.rows {
        let lxd_name = str_of(row, "lxdName").to_string();
        let Some(container) = containers.get(&lxd_name) else {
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
            Plan::Apply(_) => match lxd::ensure_instance_network_isolation(&lxd_name, str_of(row, "allocatedIpv4")).await {
                Ok(_) => result.applied.push(lxd_name),
                Err(e) => result.failed.push((lxd_name, e.message)),
            },
        }
    }
    Ok(result)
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
            r#"select id, lxd_name as "lxdName" from public.yts_instances
     where status not in ('deleted','deploying') order by created_at asc"#,
            params![],
        )
        .await?;
    for row in &rows.rows {
        if state.is_instance_operation_active(str_of(row, "id")) {
            continue;
        }
        let name = str_of(row, "lxdName");
        match lxd::ensure_instance_udp_port(state, name).await {
            Ok(network::UdpPortPlan::Apply { .. }) => tracing::info!("UDP port opened on {name}"),
            Ok(network::UdpPortPlan::Skip(reason)) => tracing::info!("UDP port skipped for {name}: {reason}"),
            Ok(_) => {}
            Err(e) => tracing::error!("UDP port failed for {name}: {e}"),
        }
        match lxd::ensure_instance_extra_ports(state, name).await {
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
