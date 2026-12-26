//! Real load of each LXC host, shown to the admin: processor, memory, swap and disk in percent,
//! written to `yts_hosts.load_*` every five minutes by the metrics loop. One read-only command per
//! host, at the same time on all of them: a slow or unreachable host holds back nothing else.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::db::Database;
use crate::error::{Error, Result};
use crate::hosts::Host;
use crate::params;

/// Two readings of the processor counters 5 seconds apart, the memory, and the disk of the servers.
const SCRIPT: &str = "head -n1 /proc/stat; sleep 5; head -n1 /proc/stat; \
grep -E '^(MemTotal|MemAvailable|SwapTotal|SwapFree):' /proc/meminfo; \
LC_ALL=C df -P -k /var/snap/lxd/common/lxd/storage-pools/default 2>/dev/null || LC_ALL=C df -P -k /";
const TIMEOUT_MS: u64 = 40_000;

/// Percentages from 0 to 100, one decimal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HostLoad {
    pub cpu: f64,
    pub ram: f64,
    pub swap: f64,
    pub disk: f64,
}

/// `part` of `total` in percent; None when the total is not usable.
fn percent(part: f64, total: f64) -> Option<f64> {
    (total > 0.0).then(|| ((part / total * 100.0).clamp(0.0, 100.0) * 10.0).round() / 10.0)
}

/// Total and idle time of a `cpu ...` line. The guest columns are already part of user and nice.
fn cpu_times(line: &str) -> Option<(f64, f64)> {
    let values: Vec<f64> = line.strip_prefix("cpu ")?.split_whitespace().take(8).map(|v| v.parse().ok()).collect::<Option<_>>()?;
    let idle = values.get(3)? + values.get(4).copied().unwrap_or(0.0);
    Some((values.iter().sum(), idle))
}

/// Reads the output of `SCRIPT`; None when a part is missing.
pub fn parse_load(output: &str) -> Option<HostLoad> {
    let mut cpu = output.lines().filter_map(cpu_times);
    let ((total1, idle1), (total2, idle2)) = (cpu.next()?, cpu.next()?);
    let memory = |key: &str| -> Option<f64> { output.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix(':')?.split_whitespace().next()?.parse().ok()) };
    let (ram, available) = (memory("MemTotal")?, memory("MemAvailable")?);
    let (swap, swap_free) = (memory("SwapTotal")?, memory("SwapFree")?);
    // Filesystem 1024-blocks Used Available Capacity Mounted: same share as df, without the reserved blocks.
    let disk = output.lines().skip_while(|l| !l.starts_with("Filesystem")).nth(1)?;
    let columns: Vec<&str> = disk.split_whitespace().collect();
    let (used, free): (f64, f64) = (columns.get(2)?.parse().ok()?, columns.get(3)?.parse().ok()?);
    let elapsed = total2 - total1;
    Some(HostLoad {
        cpu: percent(elapsed - (idle2 - idle1), elapsed)?,
        ram: percent(ram - available, ram)?,
        // A host without swap uses none.
        swap: percent(swap - swap_free, swap).unwrap_or(0.0),
        disk: percent(used, used + free)?,
    })
}

async fn measure(host: &Host) -> Result<HostLoad> {
    let output = host.exec("sh", &["-c".to_string(), SCRIPT.to_string()], TIMEOUT_MS).await?;
    parse_load(&output.stdout).ok_or_else(|| Error::msg("unreadable answer"))
}

/// Logged once per process: the columns or the right to write them are missing.
static NOT_WRITABLE: AtomicBool = AtomicBool::new(false);

async fn save(db: &Database, host: &Host, load: HostLoad) -> Result<()> {
    let saved = db
        .query(
            "update public.yts_hosts set load_cpu_percent=$2,load_ram_percent=$3,load_swap_percent=$4,load_disk_percent=$5,load_sampled_at=now() where id=$1",
            params![&host.id, load.cpu, load.ram, load.swap, load.disk],
        )
        .await;
    let problem = match saved {
        Ok(r) if r.row_count > 0 => return Ok(()),
        Ok(_) => "no row was updated".to_string(),
        Err(e) if matches!(e.code(), "42703" | "42501") => e.message,
        Err(e) => return Err(e.into()),
    };
    if !NOT_WRITABLE.swap(true, Ordering::SeqCst) {
        tracing::warn!("The load of the hosts can't be saved in yts_hosts yet: {problem}");
    }
    Ok(())
}

/// Measures every enabled host and saves its load. Never fails: problems are logged per host.
pub async fn collect_host_load(db: &Database) {
    let hosts = match crate::hosts::all(db).await {
        Ok(hosts) => hosts,
        Err(e) => return tracing::warn!("Host load not measured: {e}"),
    };
    let work = hosts.iter().filter(|h| h.enabled).map(|host| async move {
        let result = match measure(host).await {
            Ok(load) => save(db, host, load).await,
            Err(e) => Err(e),
        };
        if let Err(e) = result {
            tracing::warn!("Load of host {} not measured: {e}", host.id);
        }
    });
    futures_util::future::join_all(work).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    const OUTPUT: &str = "cpu  1000 0 500 8000 500 0 0 0 300 0
cpu  1700 0 700 8050 550 0 0 0 900 0
MemTotal:       64000000 kB
MemAvailable:   16000000 kB
SwapTotal:       8000000 kB
SwapFree:         700000 kB
Filesystem     1024-blocks      Used Available Capacity Mounted on
/dev/sda1        200000000 180000000  10000000      95% /
";

    #[test]
    fn the_answer_of_a_host_is_read() {
        // 900 of 1000 ticks busy; the guest columns are not counted twice.
        assert_eq!(parse_load(OUTPUT), Some(HostLoad { cpu: 90.0, ram: 75.0, swap: 91.3, disk: 94.7 }));
    }

    #[test]
    fn a_host_without_swap_uses_none() {
        let output = OUTPUT.replace("8000000 kB\nSwapFree:         700000", "0 kB\nSwapFree:         0");
        assert_eq!(parse_load(&output).unwrap().swap, 0.0);
    }

    #[test]
    fn a_partial_answer_is_not_a_measure() {
        assert_eq!(parse_load(""), None);
        for missing in ["cpu  1700", "MemAvailable", "SwapTotal", "/dev/sda1"] {
            let output: String = OUTPUT.lines().filter(|l| !l.starts_with(missing)).map(|l| format!("{l}\n")).collect();
            assert_eq!(parse_load(&output), None, "{missing}");
        }
        // The counters did not move.
        assert_eq!(parse_load(&OUTPUT.replace("cpu  1700 0 700 8050 550", "cpu  1000 0 500 8000 500")), None);
    }

    #[tokio::test]
    async fn this_machine_can_be_measured() {
        let load = measure(&Host::local("here")).await.unwrap();
        for value in [load.cpu, load.ram, load.swap, load.disk] {
            assert!((0.0..=100.0).contains(&value), "{load:?}");
        }
    }
}
