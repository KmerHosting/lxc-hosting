//! Server metrics (src/lib/server/metrics.ts): CPU, memory, disk, network, monthly traffic quota
//! (blocks the network when it is used up) and status/address sync.
//!
//! Every minute the collector reads LXD, syncs status and addresses (written only when they
//! change) and enforces the traffic quota. Every five minutes it stores one sample per server,
//! whose CPU and network rates are the average since the previous stored sample, and adds the
//! traffic of those five minutes to the monthly total: one insert and one upsert for all servers.
//! The previous counters live in memory; the database is read only when the process starts.
//! Samples older than 24 hours are purged once an hour. The same loop measures the load of the hosts
//! themselves every five minutes (crate::host_load).

use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use crate::db::P;
use crate::error::Result;
use crate::hosts::Host;
use crate::lxd::{LXD_PROJECT, get_lxd_addresses, map_lxd_status, run_lxc, set_instance_traffic_blocked};
use crate::network::instance_ipv4_sql;
use crate::params;
use crate::state::AppState;
use crate::util::{now_ms, str_of};

const SAMPLE_INTERVAL_SECS: u64 = 60;
/// The load of the hosts is measured on one tick in this many (every 5 minutes).
const HOST_LOAD_TICKS: u64 = 5;
/// One stored sample per server every 5 minutes (a little early is fine: ticks drift).
const WRITE_INTERVAL_MS: i64 = 5 * 60_000 - 5_000;
const PURGE_INTERVAL_MS: i64 = 60 * 60_000;
const DISK_INTERVAL_MS: i64 = 15 * 60_000;
const MISSING_GRACE_MS: i64 = 5 * 60_000;

static DISK_CACHE: LazyLock<Mutex<HashMap<String, (i64, f64)>>> = LazyLock::new(Default::default);
static MISSING_SINCE: LazyLock<Mutex<HashMap<String, i64>>> = LazyLock::new(Default::default);
static MISSING_WARNED: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);
static COLLECTOR: LazyLock<tokio::sync::Mutex<Collector>> = LazyLock::new(Default::default);

/// Counters of the last stored sample: the base of the averages written in the next one.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Stored {
    at_ms: i64,
    cpu_usage_ns: f64,
    rx: f64,
    tx: f64,
    disk_used: f64,
}

/// Traffic counted since the last write, for one server and one billing period.
#[derive(Debug, Clone, PartialEq)]
struct PendingTraffic {
    user_id: String,
    period_start: Value,
    period_end: Value,
    quota: f64,
    rx: f64,
    tx: f64,
}

#[derive(Default)]
struct Collector {
    loaded: bool,
    stored: HashMap<String, Stored>,
    /// Network counters seen at the previous minute: the base of the traffic deltas.
    seen: HashMap<String, (f64, f64)>,
    pending: HashMap<String, PendingTraffic>,
    last_write_ms: i64,
    last_purge_ms: i64,
}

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

/// Bytes since the previous reading; a counter that went back (restart) counts from zero.
fn counter_delta(now: f64, previous: Option<f64>) -> f64 {
    match previous {
        Some(prev) => (if now >= prev { now - prev } else { now }).max(0.0),
        None => 0.0,
    }
}

/// CPU percent and network rates averaged since the previous stored sample.
fn averages(prev: Option<&Stored>, now_ms: i64, cpu_usage_ns: f64, rx: f64, tx: f64, vcpu: f64) -> (f64, f64, f64) {
    let Some(prev) = prev else { return (0.0, 0.0, 0.0) };
    let elapsed = ((now_ms - prev.at_ms) as f64 / 1000.0).max(1.0);
    let cpu_delta = (cpu_usage_ns - prev.cpu_usage_ns).max(0.0);
    let cpu_percent = (cpu_delta / 1e9 / elapsed / vcpu.max(1.0) * 100.0).min(100.0);
    let rate = |now: f64, before: f64| ((now - before) / elapsed).round().max(0.0);
    (cpu_percent, rate(rx, prev.rx), rate(tx, prev.tx))
}

async fn disk_usage(host: &Host, name: &str, fallback: f64) -> f64 {
    if let Some((at, bytes)) = DISK_CACHE.lock().expect("disk cache").get(name).copied()
        && now_ms() - at < DISK_INTERVAL_MS
    {
        return bytes;
    }
    if !is_safe_name(name) {
        return fallback;
    }
    let rootfs = format!("/var/snap/lxd/common/lxd/storage-pools/default/containers/{LXD_PROJECT}_{name}/rootfs");
    match host.exec("du", &["-sx".into(), "--block-size=1".into(), rootfs], 120_000).await {
        Ok(out) => {
            let first = out.stdout.split_whitespace().next().map(|s| Value::String(s.into()));
            let bytes = as_number(first.as_ref());
            DISK_CACHE.lock().expect("disk cache").insert(name.to_string(), (now_ms(), bytes));
            bytes
        }
        Err(_) => fallback,
    }
}

async fn uptime_seconds(host: &Host, name: &str, running: bool) -> f64 {
    if !running {
        return 0.0;
    }
    match run_lxc(host, &crate::args!["exec", name, "--project", LXD_PROJECT, "--", "cat", "/proc/uptime"], 15_000).await {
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
    let mut collector = COLLECTOR.lock().await;
    let result = collect(&state.db, &client, &mut collector).await;
    let _ = client.query("select pg_advisory_unlock(hashtext('yts_metrics_collector'))", params![]).await;
    result
}

/// Last stored sample of every live server, read once at startup (one index probe per server).
async fn load_stored(client: &crate::db::Db, collector: &mut Collector) -> Result<()> {
    let rows = client
        .query(
            r#"select m.instance_id as "instanceId", m.sampled_at as "sampledAt",
                m.cpu_usage_ns as "cpuUsageNs", m.network_rx_bytes as "networkRxBytes",
                m.network_tx_bytes as "networkTxBytes", m.disk_used_bytes as "diskUsedBytes"
         from public.yts_instances i
         cross join lateral (
           select instance_id, sampled_at, cpu_usage_ns, network_rx_bytes, network_tx_bytes, disk_used_bytes
           from public.yts_instance_metrics
           where instance_id = i.id
           order by sampled_at desc
           limit 1
         ) m
         where i.status <> 'deleted'"#,
            params![],
        )
        .await?;
    for row in &rows.rows {
        let id = str_of(row, "instanceId").to_string();
        let stored = Stored {
            at_ms: crate::billing_events::ms_of(str_of(row, "sampledAt")).unwrap_or(0),
            cpu_usage_ns: as_number(row.get("cpuUsageNs")),
            rx: as_number(row.get("networkRxBytes")),
            tx: as_number(row.get("networkTxBytes")),
            disk_used: as_number(row.get("diskUsedBytes")),
        };
        // Traffic since that sample was not added to the monthly total yet: count from there.
        collector.seen.insert(id.clone(), (stored.rx, stored.tx));
        collector.stored.insert(id, stored);
    }
    collector.loaded = true;
    Ok(())
}

/// Adds pending traffic to the monthly totals in one statement.
async fn flush_traffic(client: &crate::db::Db, pending: &HashMap<String, PendingTraffic>) -> Result<()> {
    if pending.is_empty() {
        return Ok(());
    }
    let rows: Vec<Value> = pending
        .iter()
        .map(|(id, t)| {
            json!({
                "instance_id": id, "user_id": t.user_id, "period_start": t.period_start,
                "period_end": t.period_end, "rx_bytes": t.rx.round(), "tx_bytes": t.tx.round(), "quota_bytes": t.quota.round()
            })
        })
        .collect();
    client
        .query(
            r#"insert into public.yts_instance_traffic_monthly
          (instance_id,user_id,period_start,period_end,rx_bytes,tx_bytes,quota_bytes)
         select instance_id,user_id,period_start,period_end,rx_bytes,tx_bytes,quota_bytes
         from jsonb_to_recordset($1::jsonb) as r(instance_id uuid, user_id uuid, period_start timestamptz,
           period_end timestamptz, rx_bytes numeric, tx_bytes numeric, quota_bytes numeric)
         on conflict (instance_id,period_start) do update
         set period_end=excluded.period_end,rx_bytes=public.yts_instance_traffic_monthly.rx_bytes+excluded.rx_bytes,
             tx_bytes=public.yts_instance_traffic_monthly.tx_bytes+excluded.tx_bytes,
             quota_bytes=excluded.quota_bytes,updated_at=now()"#,
            params![P::json(&Value::Array(rows))],
        )
        .await?;
    Ok(())
}

/// Flushes one server's pending traffic now (billing period changed, or the quota state flips).
async fn flush_one(client: &crate::db::Db, collector: &mut Collector, id: &str) -> Result<()> {
    if let Some(t) = collector.pending.remove(id) {
        let one = HashMap::from([(id.to_string(), t.clone())]);
        if let Err(e) = flush_traffic(client, &one).await {
            collector.pending.insert(id.to_string(), t);
            return Err(e);
        }
    }
    Ok(())
}

async fn collect(db: &crate::db::Database, client: &crate::db::Db, collector: &mut Collector) -> Result<()> {
    if !collector.loaded {
        load_stored(client, collector).await?;
    }
    let instances = client
        .query(
            &format!(
                r#"select i.id,i.order_id as "orderId",i.user_id as "userId",i.lxd_name as "lxdName",i.status,
                p.vcpu,p.ram_mb as "ramMb",p.disk_gb as "diskGb",
                coalesce(p.traffic_quota_gb::numeric/1000, p.traffic_tb)::float8 as "trafficTb",i.billing_cycle_started_at as "billingCycleStartedAt",
                i.renews_at as "renewsAt",i.traffic_status as "trafficStatus",
                (select (t.rx_bytes+t.tx_bytes)::text from public.yts_instance_traffic_monthly t
                  where t.instance_id=i.id
                    and t.period_start=date_trunc('milliseconds', i.billing_cycle_started_at)) as "usedBytes",
                {} as "hostId"
         from public.yts_instances i join public.yts_plans p on p.code=i.plan_code
         left join public.yts_orders o on o.id=i.order_id
         where i.status <> 'deleted'"#,
                crate::reconcile::INSTANCE_HOST_SQL
            ),
            params![],
        )
        .await?;
    // Every host's inventory, merged (a host that cannot be listed leaves its servers "missing",
    // which is only observed, never acted on).
    let host_ids: Vec<String> = instances.rows.iter().map(|r| str_of(r, "hostId").to_string()).collect();
    let lxd_by_name = crate::reconcile::inventory_by_host(db, &host_ids).await;
    let now = now_ms();
    let write_due = now - collector.last_write_ms >= WRITE_INTERVAL_MS;
    let mut samples: Vec<Value> = Vec::new();
    let mut stored_next: Vec<(String, Stored)> = Vec::new();

    for instance in &instances.rows {
        let id = str_of(instance, "id");
        let lxd_name = str_of(instance, "lxdName");
        let Some(runtime) = lxd_by_name.get(&(str_of(instance, "hostId").to_string(), lxd_name.to_string())) else {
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
        let host = match crate::hosts::get(db, str_of(instance, "hostId")).await {
            Ok(h) => h,
            Err(e) => {
                tracing::error!("Metrics skipped for {lxd_name}: {e}");
                continue;
            }
        };
        MISSING_WARNED.lock().expect("warned").remove(id);
        let status = map_lxd_status(runtime.get("status").and_then(Value::as_str));
        let running = status == "running";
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

        // Traffic, every minute: counted in memory, added to the monthly total at the next write.
        let seen = collector.seen.insert(id.to_string(), (rx, tx));
        let rx_delta = counter_delta(rx, seen.map(|s| s.0));
        let tx_delta = counter_delta(tx, seen.map(|s| s.1));
        let period_start = instance.get("billingCycleStartedAt").cloned().unwrap_or(Value::Null);
        if collector.pending.get(id).is_some_and(|t| t.period_start != period_start) {
            flush_one(client, collector, id).await?;
        }
        let quota = as_number(instance.get("trafficTb")) * 1_000_000_000_000.0;
        let pending = collector.pending.entry(id.to_string()).or_insert_with(|| PendingTraffic {
            user_id: str_of(instance, "userId").to_string(),
            period_start: period_start.clone(),
            period_end: Value::Null,
            quota,
            rx: 0.0,
            tx: 0.0,
        });
        pending.period_end = instance.get("renewsAt").cloned().unwrap_or(Value::Null);
        pending.quota = quota;
        pending.rx += rx_delta;
        pending.tx += tx_delta;
        let pending_bytes = pending.rx + pending.tx;
        let recorded = instance.get("usedBytes").map(crate::zod::js_number).filter(|n| n.is_finite()).unwrap_or(0.0);
        let used = recorded + pending_bytes;
        let should_block = used >= quota;
        let blocked = str_of(instance, "trafficStatus") == "blocked";
        if should_block != blocked {
            let changed: Result<()> = async {
                // The monthly row must hold the traffic that crossed the quota before it is marked.
                flush_one(client, collector, id).await?;
                set_instance_traffic_blocked(&host, lxd_name, should_block).await?;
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
                client
                    .query(
                        "insert into public.yts_events(user_id,instance_id,level,message,metadata)
             values ($1,$2,$3,$4,$5)",
                        params![
                            str_of(instance, "userId"),
                            id,
                            if should_block { "warning" } else { "info" },
                            if should_block { "Monthly traffic quota reached; network limited" } else { "Monthly traffic quota reset; network restored" },
                            P::json(&json!({ "usedBytes": crate::util::num(used), "quotaBytes": crate::util::num(quota) }))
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
        let (ipv4, ipv6) = get_lxd_addresses(Some(runtime));
        let ipv4_sql = instance_ipv4_sql("i", Some("$2"));
        client
            .query(
                &format!(
                    "update public.yts_instances i set status=$1, ipv4={ipv4_sql}, ipv6=$3, updated_at=now()
          where i.id=$4 and i.status <> 'deleted' and (i.status is distinct from $1 or i.ipv4 is distinct from {ipv4_sql} or i.ipv6 is distinct from $3)"
                ),
                params![status, ipv4, ipv6, id],
            )
            .await?;

        if !write_due {
            continue;
        }
        // Stored sample, every five minutes: rates are the average since the previous one.
        let prev = collector.stored.get(id).copied();
        let (cpu_percent, rx_rate, tx_rate) = averages(prev.as_ref(), now, cpu_usage_ns, rx, tx, as_number(instance.get("vcpu")));
        let (disk_used, uptime) = tokio::join!(disk_usage(&host, lxd_name, prev.map_or(0.0, |p| p.disk_used)), uptime_seconds(&host, lxd_name, running));
        let memory_total = match as_number(runtime.pointer("/state/memory/total")) {
            0.0 => as_number(instance.get("ramMb")) * 1024.0 * 1024.0,
            total => total,
        };
        samples.push(json!({
            "instance_id": id,
            "user_id": str_of(instance, "userId"),
            "status": status,
            "cpu_percent": cpu_percent,
            "cpu_usage_ns": cpu_usage_ns.round(),
            "memory_used_bytes": as_number(runtime.pointer("/state/memory/usage")).round(),
            "memory_total_bytes": memory_total.round(),
            "disk_used_bytes": disk_used.round(),
            "disk_total_bytes": (as_number(instance.get("diskGb")) * 1024f64.powi(3)).round(),
            "network_rx_bytes": rx.round(),
            "network_tx_bytes": tx.round(),
            "network_rx_bps": rx_rate,
            "network_tx_bps": tx_rate,
            "processes": as_number(runtime.pointer("/state/processes")).round(),
            "uptime_seconds": uptime
        }));
        stored_next.push((id.to_string(), Stored { at_ms: now, cpu_usage_ns, rx, tx, disk_used }));
    }

    if write_due {
        // Samples and traffic together: after a restart, traffic is counted from the last sample.
        client.begin().await?;
        let written: Result<()> = async {
            if !samples.is_empty() {
                client
                    .query(
                        "insert into public.yts_instance_metrics
          (instance_id, user_id, status, cpu_percent, cpu_usage_ns, memory_used_bytes, memory_total_bytes,
           disk_used_bytes, disk_total_bytes, network_rx_bytes, network_tx_bytes, network_rx_bps,
           network_tx_bps, processes, uptime_seconds)
         select instance_id, user_id, status, cpu_percent, cpu_usage_ns, memory_used_bytes, memory_total_bytes,
           disk_used_bytes, disk_total_bytes, network_rx_bytes, network_tx_bytes, network_rx_bps,
           network_tx_bps, processes, uptime_seconds
         from jsonb_to_recordset($1::jsonb) as r(instance_id uuid, user_id uuid, status text, cpu_percent numeric,
           cpu_usage_ns numeric, memory_used_bytes numeric, memory_total_bytes numeric, disk_used_bytes numeric,
           disk_total_bytes numeric, network_rx_bytes numeric, network_tx_bytes numeric, network_rx_bps numeric,
           network_tx_bps numeric, processes numeric, uptime_seconds numeric)",
                        params![P::json(&Value::Array(samples))],
                    )
                    .await?;
            }
            flush_traffic(client, &collector.pending).await?;
            client.commit().await?;
            Ok(())
        }
        .await;
        if let Err(e) = written {
            client.rollback().await;
            return Err(e);
        }
        collector.pending.clear();
        collector.stored.extend(stored_next);
        collector.last_write_ms = now;
    }
    if now - collector.last_purge_ms >= PURGE_INTERVAL_MS {
        client.query("delete from public.yts_instance_metrics where sampled_at < now() - interval '24 hours'", params![]).await?;
        collector.last_purge_ms = now;
    }
    Ok(())
}

pub fn start_metrics_collector(state: &AppState) {
    if !state.start_once("metrics-collector") {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(SAMPLE_INTERVAL_SECS));
        let mut tick: u64 = 0;
        loop {
            interval.tick().await;
            if tick.is_multiple_of(HOST_LOAD_TICKS) {
                // On its own: a host that answers late does not delay the servers' metrics.
                let state = state.clone();
                tokio::spawn(async move { crate::host_load::collect_host_load(&state.db).await });
            }
            tick += 1;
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

    #[test]
    fn counter_delta_handles_restarts() {
        assert_eq!(counter_delta(150.0, None), 0.0);
        assert_eq!(counter_delta(150.0, Some(100.0)), 50.0);
        // The counter went back (container restart): count from zero.
        assert_eq!(counter_delta(30.0, Some(100.0)), 30.0);
    }

    #[test]
    fn averages_cover_the_whole_window() {
        assert_eq!(averages(None, 1_000, 5e9, 10.0, 10.0, 1.0), (0.0, 0.0, 0.0));
        let prev = Stored { at_ms: 0, cpu_usage_ns: 0.0, rx: 0.0, tx: 0.0, disk_used: 0.0 };
        // 300 s, 2 vCPU, 150 CPU-seconds used: 25 %; 3,000,000 bytes received: 10,000 B/s.
        let (cpu, rx, tx) = averages(Some(&prev), 300_000, 150e9, 3_000_000.0, 0.0, 2.0);
        assert!((cpu - 25.0).abs() < 1e-9);
        assert_eq!(rx, 10_000.0);
        assert_eq!(tx, 0.0);
        // Never above 100 %, never negative.
        let (cpu, _, _) = averages(Some(&prev), 1_000, 50e9, 0.0, 0.0, 1.0);
        assert_eq!(cpu, 100.0);
        let later = Stored { cpu_usage_ns: 10e9, rx: 500.0, ..prev };
        assert_eq!(averages(Some(&later), 60_000, 1e9, 100.0, 0.0, 1.0), (0.0, 0.0, 0.0));
    }
}
