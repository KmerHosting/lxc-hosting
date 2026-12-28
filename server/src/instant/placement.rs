//! Host choice: host77 unless host173 has more free capacity (both more free RAM and more free
//! disk) than host77. The customer never chooses. Capacity is measured live on each host
//! (MemAvailable and free space of /), cached for a minute.

use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use crate::error::{Error, Result};
use crate::hosts::{self, HostRef};
use crate::state::AppState;

pub const PREFERRED_HOST: &str = "host77";

#[derive(Debug, Clone, PartialEq)]
pub struct Capacity {
    pub host_id: String,
    pub free_ram_bytes: u64,
    pub free_disk_bytes: u64,
}

/// Minimum free capacity for a host to take a new project at all.
pub const MIN_FREE_RAM: u64 = 768 * super::MB;
pub const MIN_FREE_DISK: u64 = 10 * super::GB;

/// The preferred host, unless another usable host has strictly more free RAM and more free disk.
pub fn choose(capacities: &[Capacity]) -> Option<String> {
    let usable: Vec<&Capacity> = capacities.iter().filter(|c| c.free_ram_bytes >= MIN_FREE_RAM && c.free_disk_bytes >= MIN_FREE_DISK).collect();
    let preferred = usable.iter().find(|c| c.host_id == PREFERRED_HOST);
    let best_other =
        usable.iter().filter(|c| c.host_id != PREFERRED_HOST).max_by_key(|c| (c.free_ram_bytes.min(c.free_disk_bytes / 16), c.free_disk_bytes)).copied();
    match (preferred, best_other) {
        (Some(p), Some(o)) if o.free_ram_bytes > p.free_ram_bytes && o.free_disk_bytes > p.free_disk_bytes => Some(o.host_id.clone()),
        (Some(p), _) => Some(p.host_id.clone()),
        (None, Some(o)) => Some(o.host_id.clone()),
        (None, None) => None,
    }
}

/// Parses `MemAvailable` (kB) from /proc/meminfo and the available bytes from `df -B1 --output=avail /`.
pub fn parse_probe(meminfo: &str, df: &str) -> Option<(u64, u64)> {
    let ram_kb: u64 = meminfo.lines().find_map(|l| l.strip_prefix("MemAvailable:"))?.split_whitespace().next()?.parse().ok()?;
    let disk: u64 = df.lines().filter_map(|l| l.trim().parse::<u64>().ok()).next()?;
    Some((ram_kb * 1024, disk))
}

async fn probe(host: &HostRef) -> Option<Capacity> {
    let mem = host.exec("cat", &crate::args!["/proc/meminfo"], 15_000).await.ok()?;
    let df = host.exec("df", &crate::args!["-B1", "--output=avail", "/"], 15_000).await.ok()?;
    let (free_ram_bytes, free_disk_bytes) = parse_probe(&mem.stdout, &df.stdout)?;
    Some(Capacity { host_id: host.id.clone(), free_ram_bytes, free_disk_bytes })
}

type Cached = Option<(Vec<Capacity>, Instant)>;
static CACHE: LazyLock<Mutex<Cached>> = LazyLock::new(|| Mutex::new(None));

pub async fn capacities(state: &AppState) -> Result<Vec<Capacity>> {
    if let Some((c, at)) = CACHE.lock().unwrap_or_else(|p| p.into_inner()).clone()
        && at.elapsed() < Duration::from_secs(60)
    {
        return Ok(c);
    }
    let hosts = hosts::enabled(&state.db).await?;
    // INSTANT_HOSTS: comma-separated host ids allowed for new projects (all hosts when unset).
    let only: Vec<String> =
        crate::config::env("INSTANT_HOSTS").unwrap_or_default().split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    let hosts: Vec<HostRef> = hosts.into_iter().filter(|h| only.is_empty() || only.contains(&h.id)).collect();
    let mut out = Vec::new();
    for host in hosts.iter().filter(|h| h.status != "maintenance" && h.free_domain.is_some()) {
        if let Some(c) = probe(host).await {
            out.push(c);
        }
    }
    *CACHE.lock().unwrap_or_else(|p| p.into_inner()) = Some((out.clone(), Instant::now()));
    Ok(out)
}

/// The host a new project goes to. `shown`: the one whose address the page already gave for the A
/// record; it is kept while it still has room.
pub async fn pick_host(state: &AppState, shown: Option<&str>) -> Result<HostRef> {
    let caps = capacities(state).await?;
    let kept = shown.and_then(|id| choose(&caps.iter().filter(|c| c.host_id == id).cloned().collect::<Vec<_>>()));
    let id = kept.or_else(|| choose(&caps)).ok_or_else(|| Error::coded("CapacityError", "HOST_FULL", "No host has room for a new project right now"))?;
    hosts::get(&state.db, &id).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instant::GB;

    fn cap(id: &str, ram_gb: u64, disk_gb: u64) -> Capacity {
        Capacity { host_id: id.into(), free_ram_bytes: ram_gb * GB, free_disk_bytes: disk_gb * GB }
    }

    #[test]
    fn host77_is_preferred_unless_host173_has_more_ram_and_disk() {
        assert_eq!(choose(&[cap("host77", 6, 65), cap("kmerhosting-server-1", 4, 66)]).as_deref(), Some("host77"));
        assert_eq!(choose(&[cap("host77", 6, 65), cap("kmerhosting-server-1", 7, 60)]).as_deref(), Some("host77"));
        assert_eq!(choose(&[cap("host77", 2, 20), cap("kmerhosting-server-1", 4, 66)]).as_deref(), Some("kmerhosting-server-1"));
        // Equal is not more.
        assert_eq!(choose(&[cap("host77", 4, 66), cap("kmerhosting-server-1", 4, 66)]).as_deref(), Some("host77"));
    }

    #[test]
    fn full_or_missing_hosts_are_skipped() {
        assert_eq!(choose(&[cap("host77", 0, 65), cap("kmerhosting-server-1", 2, 30)]).as_deref(), Some("kmerhosting-server-1"));
        assert_eq!(choose(&[cap("kmerhosting-server-1", 2, 30)]).as_deref(), Some("kmerhosting-server-1"));
        assert_eq!(choose(&[cap("host77", 6, 5)]), None);
        assert_eq!(choose(&[]), None);
    }

    #[test]
    fn probes_parse() {
        let mem = "MemTotal:       12000000 kB\nMemFree:  100 kB\nMemAvailable:    6291456 kB\n";
        let df = "    Avail\n69793218560\n";
        assert_eq!(parse_probe(mem, df), Some((6 * GB, 69_793_218_560)));
        assert_eq!(parse_probe("", df), None);
    }
}
