//! What an open server page asks for again and again, kept in memory so that the database sends
//! each usage sample and each event once instead of at every refresh: a request only reads the
//! rows added since the previous one. A server nobody looks at is forgotten after 30 minutes, and
//! everything is read again from the database once in a while (rows removed or added late).

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::db::Database;
use crate::error::Result;
use crate::params;
use crate::util::{js_string, now_ms, str_of};

/// Samples are only retained for 24 hours.
const KEPT_MS: i64 = 24 * 60 * 60_000;
/// Samples are stored every five minutes: several open tabs share one check.
const METRICS_CHECK: Duration = Duration::from_secs(20);
const METRICS_RELOAD: Duration = Duration::from_secs(6 * 60 * 60);
const EVENTS_RELOAD: Duration = Duration::from_secs(5 * 60);
const UNUSED: Duration = Duration::from_secs(30 * 60);

struct Entry {
    rows: Vec<Value>,
    loaded: Option<Instant>,
    checked: Instant,
}

type Slot = Arc<tokio::sync::Mutex<Entry>>;
type Slots = Mutex<HashMap<String, (Instant, Slot)>>;

static METRICS: LazyLock<Slots> = LazyLock::new(Default::default);
static EVENTS: LazyLock<Slots> = LazyLock::new(Default::default);

/// The entry of one server; the ones not used for a while are dropped on the way.
fn slot(slots: &Slots, id: &str) -> Slot {
    let mut map = slots.lock().expect("page cache");
    map.retain(|_, (used, _)| used.elapsed() < UNUSED);
    let entry = map
        .entry(id.to_string())
        .or_insert_with(|| (Instant::now(), Arc::new(tokio::sync::Mutex::new(Entry { rows: Vec::new(), loaded: None, checked: Instant::now() }))));
    entry.0 = Instant::now();
    entry.1.clone()
}

fn sample_ms(row: &Value) -> i64 {
    crate::billing_events::ms_of(str_of(row, "sampledAt")).unwrap_or(0)
}

/// Adds the new samples (oldest first) and drops the ones older than `since_ms`. The last known
/// sample can come back, its time being compared without its microseconds.
fn add_samples(rows: &mut Vec<Value>, fresh: Vec<Value>, since_ms: i64) {
    let last = rows.last().map_or(i64::MIN, sample_ms);
    rows.extend(fresh.into_iter().filter(|row| sample_ms(row) > last));
    rows.retain(|row| sample_ms(row) >= since_ms);
}

/// Puts the new events (newest first) before the known ones and keeps `keep` of them.
fn add_events(rows: &mut Vec<Value>, fresh: Vec<Value>, keep: usize) {
    rows.splice(0..0, fresh);
    rows.truncate(keep);
}

/// Usage samples of the last `minutes` (at most 24 hours), oldest first.
pub async fn metrics(db: &Database, instance_id: &str, minutes: i64) -> Result<Vec<Value>> {
    let slot = slot(&METRICS, instance_id);
    let mut entry = slot.lock().await;
    let reload = entry.loaded.is_none_or(|at| at.elapsed() >= METRICS_RELOAD);
    if reload || entry.checked.elapsed() >= METRICS_CHECK {
        let since_ms = now_ms() - KEPT_MS;
        let after = match entry.rows.last() {
            Some(row) if !reload => str_of(row, "sampledAt").to_string(),
            _ => crate::db::iso_from_ms(since_ms),
        };
        let fresh = db
            .query(
                r#"select sampled_at as "sampledAt", status, cpu_percent as "cpuPercent",
                  memory_used_bytes as "memoryUsedBytes", memory_total_bytes as "memoryTotalBytes",
                  disk_used_bytes as "diskUsedBytes", disk_total_bytes as "diskTotalBytes",
                  network_rx_bytes as "networkRxBytes", network_tx_bytes as "networkTxBytes",
                  network_rx_bps as "networkRxBps", network_tx_bps as "networkTxBps",
                  processes, uptime_seconds as "uptimeSeconds"
           from public.yts_instance_metrics
           where instance_id=$1 and sampled_at >= $2::timestamptz
           order by sampled_at asc"#,
                params![instance_id, after],
            )
            .await?
            .rows;
        if reload {
            entry.rows.clear();
            entry.loaded = Some(Instant::now());
        }
        add_samples(&mut entry.rows, fresh, since_ms);
        entry.checked = Instant::now();
    }
    let from = now_ms() - minutes * 60_000;
    Ok(entry.rows.iter().filter(|row| sample_ms(row) >= from).cloned().collect())
}

/// The latest `keep` events of a server, newest first.
pub async fn latest_events(db: &Database, instance_id: &str, keep: i64) -> Result<Vec<Value>> {
    let slot = slot(&EVENTS, &format!("{instance_id}:{keep}"));
    let mut entry = slot.lock().await;
    let reload = entry.loaded.is_none_or(|at| at.elapsed() >= EVENTS_RELOAD);
    let after = match entry.rows.first() {
        Some(row) if !reload => js_string(row.get("id")),
        _ => "0".to_string(),
    };
    let fresh = db
        .query(
            r#"select id, level, message, metadata, created_at as "createdAt"
     from public.yts_events
     where instance_id=$1 and id > $2::bigint
     order by id desc limit $3"#,
            params![instance_id, after, keep],
        )
        .await?
        .rows;
    if reload {
        entry.rows.clear();
        entry.loaded = Some(Instant::now());
    }
    add_events(&mut entry.rows, fresh, keep as usize);
    Ok(entry.rows.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample(minute: i64) -> Value {
        json!({ "sampledAt": crate::db::iso_from_ms(minute * 60_000) })
    }

    #[test]
    fn samples_are_added_once_and_expire() {
        let mut rows = vec![sample(0), sample(5), sample(10)];
        // The last known sample comes back with the new one.
        add_samples(&mut rows, vec![sample(10), sample(15)], 5 * 60_000);
        assert_eq!(rows, vec![sample(5), sample(10), sample(15)]);
        add_samples(&mut rows, vec![], 5 * 60_000);
        assert_eq!(rows.len(), 3);
        add_samples(&mut rows, vec![sample(2000)], 1990 * 60_000);
        assert_eq!(rows, vec![sample(2000)]);
    }

    #[test]
    fn events_stay_newest_first() {
        let mut rows = vec![json!({"id": 3}), json!({"id": 2}), json!({"id": 1})];
        add_events(&mut rows, vec![json!({"id": 5}), json!({"id": 4})], 4);
        assert_eq!(rows, vec![json!({"id": 5}), json!({"id": 4}), json!({"id": 3}), json!({"id": 2})]);
        add_events(&mut rows, vec![], 4);
        assert_eq!(rows.len(), 4);
    }

    #[test]
    fn one_entry_per_server() {
        let slots: Slots = Default::default();
        assert!(Arc::ptr_eq(&slot(&slots, "a"), &slot(&slots, "a")));
        assert!(!Arc::ptr_eq(&slot(&slots, "a"), &slot(&slots, "b")));
    }
}
