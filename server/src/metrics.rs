//! Per-minute samples of every server (src/lib/server/metrics.ts): CPU, memory, disk, network,
//! monthly traffic quota (blocks the network when it is used up) and status/address sync.

use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use crate::db::P;
use crate::error::Result;
use crate::lxd::{LXD_PROJECT, exec_file, get_lxd_addresses, list_lxd_instances, map_lxd_status, run_lxc, set_instance_traffic_blocked};
use crate::network::instance_ipv4_sql;
use crate::params;
use crate::state::AppState;
use crate::util::{now_ms, str_of};

const SAMPLE_INTERVAL_SECS: u64 = 60;
const DISK_INTERVAL_MS: i64 = 15 * 60_000;
const MISSING_GRACE_MS: i64 = 5 * 60_000;

static DISK_CACHE: LazyLock<Mutex<HashMap<String, (i64, f64)>>> = LazyLock::new(Default::default);
static MISSING_SINCE: LazyLock<Mutex<HashMap<String, i64>>> = LazyLock::new(Default::default);
static MISSING_WARNED: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);

/// `Number(value || 0)`, 0 when not finite.
fn as_number(value: Option<&Value>) -> f64 {
    let parsed = match value {
        None | Some(Value::Null) => 0.0,
        Some(v) => crate::zod::js_number(v),
    };
    if parsed.is_finite() { parsed } else { 0.0 }
}

fn is_safe_name(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

async fn disk_usage(name: &str, previous: Option<&Value>) -> f64 {
    if let Some((at, bytes)) = DISK_CACHE.lock().expect("disk cache").get(name).copied()
        && now_ms() - at < DISK_INTERVAL_MS
    {
        return bytes;
    }
    let fallback = as_number(previous.and_then(|p| p.get("diskUsedBytes")));
    if !is_safe_name(name) {
        return fallback;
    }
    let rootfs = format!("/var/snap/lxd/common/lxd/storage-pools/default/containers/{LXD_PROJECT}_{name}/rootfs");
    match exec_file("du", &["-sx".into(), "--block-size=1".into(), rootfs], 120_000).await {
        Ok(out) => {
            let first = out.stdout.split_whitespace().next().map(|s| Value::String(s.into()));
            let bytes = as_number(first.as_ref());
            DISK_CACHE.lock().expect("disk cache").insert(name.to_string(), (now_ms(), bytes));
            bytes
        }
        Err(_) => fallback,
    }
}

async fn uptime_seconds(name: &str, running: bool) -> f64 {
    if !running {
        return 0.0;
    }
    match run_lxc(&crate::args!["exec", name, "--project", LXD_PROJECT, "--", "cat", "/proc/uptime"], 15_000).await {
        Ok(out) => {
            let first = out.stdout.split(' ').next().map(|s| Value::String(s.into()));
            as_number(first.as_ref()).floor().max(0.0)
        }
        Err(_) => 0.0,
    }
}

pub async fn collect_instance_metrics(state: &AppState) -> Result<()> {
    let client = state.db.connect_client().await?;
    let locked = client
        .query("select pg_try_advisory_lock(hashtext('yts_metrics_collector')) as locked", params![])
        .await?
        .first()
        .and_then(|r| r.get("locked"))
        .is_some_and(crate::util::truthy);
    if !locked {
        return Ok(());
    }
    let result = collect(&client).await;
    let _ = client.query("select pg_advisory_unlock(hashtext('yts_metrics_collector'))", params![]).await;
    result
}

async fn collect(client: &crate::db::Db) -> Result<()> {
    let instances = client
        .query(
            r#"select i.id,i.order_id as "orderId",i.user_id as "userId",i.lxd_name as "lxdName",i.status,
                p.vcpu,p.ram_mb as "ramMb",p.disk_gb as "diskGb",
                coalesce(p.traffic_quota_gb::numeric/1000, p.traffic_tb)::float8 as "trafficTb",i.billing_cycle_started_at as "billingCycleStartedAt",
                i.renews_at as "renewsAt",i.traffic_status as "trafficStatus"
         from public.yts_instances i join public.yts_plans p on p.code=i.plan_code
         where i.status <> 'deleted'"#,
            params![],
        )
        .await?;
    let previous = client
        .query(
            r#"select distinct on (instance_id) instance_id as "instanceId", sampled_at as "sampledAt",
                cpu_usage_ns as "cpuUsageNs", network_rx_bytes as "networkRxBytes",
                network_tx_bytes as "networkTxBytes", disk_used_bytes as "diskUsedBytes"
         from public.yts_instance_metrics order by instance_id, sampled_at desc"#,
            params![],
        )
        .await?;
    let lxd_instances = list_lxd_instances().await?;
    let previous_by_id: HashMap<&str, &Value> = previous.rows.iter().map(|m| (str_of(m, "instanceId"), m)).collect();
    let lxd_by_name: HashMap<&str, &Value> = lxd_instances.iter().map(|i| (str_of(i, "name"), i)).collect();

    for instance in &instances.rows {
        let id = str_of(instance, "id");
        let lxd_name = str_of(instance, "lxdName");
        let Some(runtime) = lxd_by_name.get(lxd_name).copied() else {
            let first_missing = *MISSING_SINCE.lock().expect("missing").entry(id.to_string()).or_insert_with(now_ms);
            // Inventory reads are observational only. A missing container can be caused by a
            // transient LXD/API/project/network failure and must never mutate billing, orders,
            // allocations, domains, or the customer's instance record. Permanent deletion is
            // handled only by the explicit billing/deletion lifecycle.
            if now_ms() - first_missing >= MISSING_GRACE_MS
                && !matches!(str_of(instance, "status"), "provisioning" | "creating")
                && MISSING_WARNED.lock().expect("warned").insert(id.to_string())
            {
                tracing::warn!(instance_id = id, lxd_name, "LXD instance missing from metrics inventory; preserving customer record and billing state");
            }
            continue;
        };
        MISSING_SINCE.lock().expect("missing").remove(id);
        MISSING_WARNED.lock().expect("warned").remove(id);
        let status = map_lxd_status(runtime.get("status").and_then(Value::as_str));
        let running = status == "running";
        let prev = previous_by_id.get(id).copied();
        let cpu_usage_ns = as_number(runtime.pointer("/state/cpu/usage"));
        let mut rx = 0.0;
        let mut tx = 0.0;
        if let Some(networks) = runtime.pointer("/state/network").and_then(Value::as_object) {
            for (name, net) in networks {
                if name == "lo" {
                    continue;
                }
                rx += as_number(net.pointer("/counters/bytes_received"));
                tx += as_number(net.pointer("/counters/bytes_sent"));
            }
        }
        let p = |key: &str| as_number(prev.and_then(|p| p.get(key)));
        let elapsed = match prev {
            Some(pv) => ((now_ms() - crate::billing_events::ms_of(str_of(pv, "sampledAt")).unwrap_or(0)) as f64 / 1000.0).max(1.0),
            None => 0.0,
        };
        let vcpu = as_number(instance.get("vcpu"));
        let cpu_delta = if prev.is_some() { (cpu_usage_ns - p("cpuUsageNs")).max(0.0) } else { 0.0 };
        let cpu_percent = if elapsed != 0.0 { (cpu_delta / 1e9 / elapsed / vcpu.max(1.0) * 100.0).min(100.0) } else { 0.0 };
        let rate = |now: f64, key: &str| if elapsed != 0.0 { ((now - p(key)) / elapsed).round().max(0.0) } else { 0.0 };
        let rx_rate = rate(rx, "networkRxBytes");
        let tx_rate = rate(tx, "networkTxBytes");
        // A counter that went back (restart) counts from zero.
        let delta = |now: f64, key: &str| if prev.is_some() { (if now >= p(key) { now - p(key) } else { now }).max(0.0) } else { 0.0 };
        let rx_delta = delta(rx, "networkRxBytes");
        let tx_delta = delta(tx, "networkTxBytes");
        let (disk_used, uptime) = tokio::join!(disk_usage(lxd_name, prev), uptime_seconds(lxd_name, running));
        let (ipv4, ipv6) = get_lxd_addresses(Some(runtime));
        let memory_total = match as_number(runtime.pointer("/state/memory/total")) {
            0.0 => as_number(instance.get("ramMb")) * 1024.0 * 1024.0,
            total => total,
        };
        client
            .query(
                "insert into public.yts_instance_metrics
          (instance_id, user_id, status, cpu_percent, cpu_usage_ns, memory_used_bytes, memory_total_bytes,
           disk_used_bytes, disk_total_bytes, network_rx_bytes, network_tx_bytes, network_rx_bps,
           network_tx_bps, processes, uptime_seconds)
         values ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15)",
                params![
                    id,
                    str_of(instance, "userId"),
                    status,
                    cpu_percent,
                    cpu_usage_ns,
                    as_number(runtime.pointer("/state/memory/usage")),
                    memory_total,
                    disk_used,
                    as_number(instance.get("diskGb")) * 1024f64.powi(3),
                    rx,
                    tx,
                    rx_rate,
                    tx_rate,
                    as_number(runtime.pointer("/state/processes")),
                    uptime
                ],
            )
            .await?;
        let traffic = client
            .query(
                r#"insert into public.yts_instance_traffic_monthly
          (instance_id,user_id,period_start,period_end,rx_bytes,tx_bytes,quota_bytes)
         values ($1,$2,$3,$4,$5,$6,$7)
         on conflict (instance_id,period_start) do update
         set period_end=excluded.period_end,rx_bytes=public.yts_instance_traffic_monthly.rx_bytes+excluded.rx_bytes,
             tx_bytes=public.yts_instance_traffic_monthly.tx_bytes+excluded.tx_bytes,
             quota_bytes=excluded.quota_bytes,updated_at=now()
         returning (rx_bytes+tx_bytes)::text as "usedBytes",quota_bytes::text as "quotaBytes""#,
                params![
                    id,
                    str_of(instance, "userId"),
                    instance.get("billingCycleStartedAt"),
                    instance.get("renewsAt"),
                    rx_delta,
                    tx_delta,
                    as_number(instance.get("trafficTb")) * 1_000_000_000_000.0
                ],
            )
            .await?;
        let row = traffic.first();
        let used = row.map(|r| crate::zod::js_number(r.get("usedBytes").unwrap_or(&Value::Null))).filter(|n| !n.is_nan()).unwrap_or(0.0);
        let quota_raw = row.and_then(|r| r.get("quotaBytes")).filter(|v| v.as_str().is_some_and(|s| !s.is_empty()));
        let quota = quota_raw.map(crate::zod::js_number).unwrap_or(1.0);
        let should_block = used >= quota;
        let blocked = str_of(instance, "trafficStatus") == "blocked";
        if should_block != blocked {
            let changed: Result<()> = async {
                set_instance_traffic_blocked(lxd_name, should_block).await?;
                let at = should_block.then(|| crate::db::iso_from_ms(now_ms()));
                client
                    .query(
                        "update public.yts_instances set traffic_status=$1,traffic_blocked_at=$2,updated_at=now() where id=$3",
                        params![if should_block { "blocked" } else { "active" }, at.clone(), id],
                    )
                    .await?;
                client
                    .query(
                        "update public.yts_instance_traffic_monthly set blocked_at=$1,updated_at=now()
             where instance_id=$2 and period_start=$3",
                        params![at, id, instance.get("billingCycleStartedAt")],
                    )
                    .await?;
                let quota_number = quota_raw.map(crate::zod::js_number).unwrap_or(0.0);
                client
                    .query(
                        "insert into public.yts_events(user_id,instance_id,level,message,metadata)
             values ($1,$2,$3,$4,$5)",
                        params![
                            str_of(instance, "userId"),
                            id,
                            if should_block { "warning" } else { "info" },
                            if should_block { "Monthly traffic quota reached; network limited" } else { "Monthly traffic quota reset; network restored" },
                            P::json(&json!({ "usedBytes": crate::util::num(used), "quotaBytes": crate::util::num(quota_number) }))
                        ],
                    )
                    .await?;
                Ok(())
            }
            .await;
            if let Err(e) = changed {
                tracing::error!("Traffic limit update failed {id}: {e}");
            }
        }
        // ipv4 stays the allocated address: the server can put any address on its interfaces.
        let ipv4_sql = instance_ipv4_sql("i", Some("$2"));
        client
            .query(
                &format!(
                    "update public.yts_instances i set status=$1, ipv4={ipv4_sql}, ipv6=$3, updated_at=now()
          where i.id=$4 and (i.status is distinct from $1 or i.ipv4 is distinct from {ipv4_sql} or i.ipv6 is distinct from $3)"
                ),
                params![status, ipv4, ipv6, id],
            )
            .await?;
    }
    client.query("delete from public.yts_instance_metrics where sampled_at < now() - interval '24 hours'", params![]).await?;
    Ok(())
}

pub fn start_metrics_collector(state: &AppState) {
    if !state.start_once("metrics-collector") {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(SAMPLE_INTERVAL_SECS));
        loop {
            interval.tick().await;
            if let Err(e) = collect_instance_metrics(&state).await {
                tracing::error!("Metrics collection failed: {e}");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_parsing_matches_js() {
        assert_eq!(as_number(None), 0.0);
        assert_eq!(as_number(Some(&json!("12"))), 12.0);
        assert_eq!(as_number(Some(&json!("abc"))), 0.0);
        assert_eq!(as_number(Some(&json!(""))), 0.0);
        assert!(is_safe_name("vps-1a"));
        assert!(!is_safe_name("../x"));
    }
}
