//! Room for a new snapshot on the host of a server. With the `dir` storage a snapshot is a full
//! copy of the files of the server, and it is not counted in the customer's disk: without this
//! check, snapshots could fill the disk of the host and stop every server on it.

use crate::db::Database;
use crate::error::{Error, Result};
use crate::hosts::Host;
use crate::instance_access::Owned;
use crate::params;
use crate::util::num_of;

const GB: f64 = 1024.0 * 1024.0 * 1024.0;
/// Free space a host must still have once the snapshot is made.
const KEEP_FREE_BYTES: f64 = 30.0 * GB;
const POOL: &str = "/var/snap/lxd/common/lxd/storage-pools/default";

pub const NO_ROOM: &str = "There is not enough space for a new snapshot right now. Nothing was changed. Please try again later, or contact support.";

/// `kh-backup` makes no backup below this free space (its KH_RESERVE_GB).
const KEEP_FREE_FOR_BACKUPS_BYTES: f64 = 40.0 * GB;

/// What a new server with an app uses, rounded up.
const NEW_SERVER_BYTES: f64 = 10.0 * GB;

/// Whether the host keeps its reserve after a copy of `size` bytes.
fn fits(free: f64, size: f64, reserve: f64) -> bool {
    free - size >= reserve
}

/// Size of the copy: what the server used at its last reading, else its whole disk.
fn copy_size(used: f64, disk_gb: f64) -> f64 {
    if used > 0.0 { used } else { disk_gb * GB }
}

/// The free bytes in the answer of `df -B1 --output=avail`.
fn parse_free(df: &str) -> Option<f64> {
    df.lines().find_map(|l| l.trim().parse::<u64>().ok()).map(|b| b as f64)
}

/// False when a snapshot of this server would leave its host short of space. The free space is
/// read at the moment of the request; when it can't be read, no snapshot is made.
pub async fn has_room(db: &Database, host: &Host, instance: &Owned) -> Result<bool> {
    room_keeping(db, host, instance, KEEP_FREE_BYTES).await
}

/// The same for the first backup of a server, which is kept on its host too.
pub async fn has_room_for_backups(db: &Database, host: &Host, instance: &Owned) -> Result<bool> {
    room_keeping(db, host, instance, KEEP_FREE_FOR_BACKUPS_BYTES).await
}

/// The same for a server that does not exist yet: room for the first copies of a fresh system.
/// False when the host does not answer.
pub async fn has_room_for_new_backups(host: &Host) -> bool {
    match free_space(host).await {
        Ok(free) => fits(free, NEW_SERVER_BYTES, KEEP_FREE_FOR_BACKUPS_BYTES),
        Err(e) => {
            tracing::warn!("Backups not ordered on {}: {e}", host.id);
            false
        }
    }
}

async fn free_space(host: &Host) -> Result<f64> {
    let df = host.exec("df", &crate::args!["-B1", "--output=avail", POOL], 15_000).await?;
    parse_free(&df.stdout).ok_or_else(|| Error::msg("The free space of the host can't be read"))
}

async fn room_keeping(db: &Database, host: &Host, instance: &Owned, reserve: f64) -> Result<bool> {
    let free = free_space(host).await?;
    let last = db
        .query(
            "select disk_used_bytes::text as used from public.yts_instance_metrics where instance_id=$1 order by sampled_at desc limit 1",
            params![instance.id()],
        )
        .await?;
    let used = last.first().map(|r| num_of(r, "used")).unwrap_or(0.0);
    let size = copy_size(used, instance.n("diskGb") + instance.n("storageAddonBlocks") * 30.0);
    let room = fits(free, size, reserve);
    if !room {
        tracing::warn!("Copy refused on {}: {:.0} GB free, the copy needs {:.1} GB", host.id, free / GB, size / GB);
    }
    Ok(room)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_host_keeps_its_reserve() {
        assert!(fits(98.0 * GB, 2.0 * GB, KEEP_FREE_BYTES));
        assert!(fits(32.0 * GB, 2.0 * GB, KEEP_FREE_BYTES));
        assert!(!fits(32.0 * GB, 2.0 * GB, KEEP_FREE_FOR_BACKUPS_BYTES));
        assert!(!fits(31.0 * GB, 2.0 * GB, KEEP_FREE_BYTES));
        assert!(!fits(98.0 * GB, 80.0 * GB, KEEP_FREE_BYTES));
    }

    #[test]
    fn a_server_without_reading_counts_for_its_whole_disk() {
        assert_eq!(copy_size(2.0 * GB, 50.0), 2.0 * GB);
        assert_eq!(copy_size(0.0, 50.0), 50.0 * GB);
        assert_eq!(copy_size(f64::NAN, 50.0), 50.0 * GB);
    }

    #[test]
    fn df_answers_parse() {
        assert_eq!(parse_free("      Avail\n104857600000\n"), Some(104_857_600_000.0));
        assert_eq!(parse_free("df: no such file"), None);
    }
}
