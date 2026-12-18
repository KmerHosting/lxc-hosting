//! Quota accounting: the free plan has 3 GB per user for all projects (their run container's disk)
//! and attached databases together. Unlimited projects and deploys within that space.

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
    /// After a build: the new size of a project replaces its old size.
    pub fn check_replacement(&self, old_bytes: u64, new_bytes: u64) -> Result<(), InstantError> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instant::{GB, MB};

    #[test]
    fn three_gigabytes_free() {
        let q = Quota { used: 2 * GB, limit: plan_limit("free") };
        assert_eq!(q.limit, 3 * GB);
        assert!(q.check(GB).is_ok());
        let e = q.check(GB + 1).unwrap_err();
        assert_eq!(e.code, "QUOTA_EXCEEDED");
        assert_eq!(e.status, 402);
        assert_eq!(q.remaining(), GB);
    }

    #[test]
    fn redeploys_count_the_new_size_instead_of_the_old_one() {
        let q = Quota { used: 2900 * MB, limit: 3 * GB };
        assert!(q.check_replacement(800 * MB, 900 * MB).is_ok());
        assert!(q.check_replacement(100 * MB, 400 * MB).is_err());
    }

    #[test]
    fn sizes_read_well() {
        assert_eq!(human(3 * GB), "3 GB");
        assert_eq!(human(1536 * MB), "1.5 GB");
        assert_eq!(human(200 * MB), "200 MB");
    }
}
