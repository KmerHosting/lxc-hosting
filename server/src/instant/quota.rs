//! Quota accounting: the free plan has 1 GB per user for all projects (their run container's disk)
//! and attached databases together, for at most `PROJECTS_PER_USER` projects.

use crate::db::Database;
use crate::error::Result;
use crate::params;
use crate::util::num_of;

use super::{InstantError, codes, limits};

pub fn human(bytes: u64) -> String {
    let gb = bytes as f64 / super::GB as f64;
    if gb >= 1.0 { format!("{:.1} GB", gb).replace(".0 ", " ") } else { format!("{} MB", bytes / super::MB) }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Quota {
    pub used: u64,
    pub limit: u64,
}

impl Quota {
    pub fn remaining(&self) -> u64 {
        self.limit.saturating_sub(self.used)
    }
    /// Whether `extra` more bytes fit.
    pub fn check(&self, extra: u64) -> Result<(), InstantError> {
        if self.used.saturating_add(extra) > self.limit {
            return Err(codes::quota(self.used, self.limit));
        }
        Ok(())
    }
    /// What a project of `old_bytes` may grow to. Never less than its size of today: a project that
    /// was over the limit before the limit went down can still be updated, as long as it does not grow.
    pub fn room_for(&self, old_bytes: u64) -> u64 {
        self.limit.saturating_sub(self.used.saturating_sub(old_bytes)).max(old_bytes)
    }
    /// After a build: the new size of a project replaces its old size.
    pub fn check_replacement(&self, old_bytes: u64, new_bytes: u64) -> Result<(), InstantError> {
        if old_bytes > 0 && new_bytes <= old_bytes {
            return Ok(());
        }
        Quota { used: self.used.saturating_sub(old_bytes), limit: self.limit }.check(new_bytes)
    }
}

/// Every user is on the free plan for now (Pro is "coming soon").
pub fn plan_limit(_plan: &str) -> u64 {
    limits::FREE_QUOTA_BYTES
}

pub async fn usage(db: &Database, user_id: &str) -> Result<Quota> {
    let row = db
        .query(
            "select (select coalesce(sum(disk_bytes),0) from public.instant_projects where user_id=$1 and deleted_at is null)::text as projects,
                    (select coalesce(sum(d.size_bytes),0) from public.instant_databases d join public.instant_projects p on p.id=d.project_id
                      where p.user_id=$1 and p.deleted_at is null)::text as databases",
            params![user_id],
        )
        .await?;
    let r = row.first().cloned().unwrap_or_default();
    Ok(Quota { used: (num_of(&r, "projects") + num_of(&r, "databases")) as u64, limit: plan_limit("free") })
}

/// Counts the projects that hold a place: all but the deleted ones.
pub const PROJECTS_SQL: &str =
    "select count(*)::text as projects from public.instant_projects where user_id=$1 and deleted_at is null and status<>'deleting'";

pub async fn projects(db: &Database, user_id: &str) -> Result<i64> {
    let row = db.query(PROJECTS_SQL, params![user_id]).await?.into_first().unwrap_or_default();
    Ok(num_of(&row, "projects") as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instant::{GB, MB};

    #[test]
    fn one_gigabyte_free() {
        let q = Quota { used: 600 * MB, limit: plan_limit("free") };
        assert_eq!(q.limit, GB);
        assert!(q.check(424 * MB).is_ok());
        let e = q.check(425 * MB).unwrap_err();
        assert_eq!(e.code, "QUOTA_EXCEEDED");
        assert_eq!(e.status, 402);
        assert!(e.message.contains("1 GB"), "{}", e.message);
        assert_eq!(q.remaining(), 424 * MB);
    }

    #[test]
    fn redeploys_count_the_new_size_instead_of_the_old_one() {
        let q = Quota { used: 900 * MB, limit: GB };
        assert!(q.check_replacement(300 * MB, 400 * MB).is_ok());
        assert!(q.check_replacement(100 * MB, 400 * MB).is_err());
        assert_eq!(q.room_for(300 * MB), 424 * MB);
    }

    #[test]
    fn a_project_from_the_old_limit_can_be_updated_without_growing() {
        let q = Quota { used: 2400 * MB, limit: GB };
        assert!(q.check_replacement(2400 * MB, 2400 * MB).is_ok());
        assert!(q.check_replacement(2400 * MB, 900 * MB).is_ok());
        assert_eq!(q.check_replacement(2400 * MB, 2401 * MB).unwrap_err().code, "QUOTA_EXCEEDED");
        assert_eq!(q.room_for(2400 * MB), 2400 * MB);
        // A new project has no such exception.
        assert!(q.check_replacement(0, MB).is_err());
        assert_eq!(q.room_for(0), 0);
    }

    #[test]
    fn sizes_read_well() {
        assert_eq!(human(GB), "1 GB");
        assert_eq!(human(1536 * MB), "1.5 GB");
        assert_eq!(human(200 * MB), "200 MB");
    }
}
