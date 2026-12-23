//! Free VPS: free indefinitely while its owner uses it.
//!
//! "Used" means the owner came back: opened the server page or the terminal, acted on the server,
//! or signed in over SSH. A bot running alone does not count, nor does an administrator viewing the
//! account. After `INACTIVE_AFTER_DAYS` without use the server is stopped (crate::subscriptions);
//! the owner reactivates it with one click, or it is deleted `DELETE_AFTER_DAYS` later.

use std::time::Duration;

use base64::Engine as _;

use crate::error::Result;
use crate::instance_access::Owned;
use crate::params;
use crate::session::SessionUser;
use crate::state::AppState;
use crate::util::{now_ms, str_of};

pub const INACTIVE_AFTER_DAYS: i64 = 30;
pub const WARN_AFTER_DAYS: i64 = 27;
pub const DELETE_AFTER_DAYS: i64 = 30;
pub const DAY_MS: i64 = 86_400_000;

/// One write a day per server is enough.
const RECORD_EVERY_MS: i64 = 20 * 3_600_000;
const SSH_CHECK_EVERY: Duration = Duration::from_secs(6 * 3600);
const SSH_FIRST_CHECK: Duration = Duration::from_secs(5 * 60);

/// Whether a server last used at `last_used` is inactive now.
pub fn inactive(last_used: Option<i64>, now: i64) -> bool {
    last_used.is_some_and(|at| now - at >= INACTIVE_AFTER_DAYS * DAY_MS)
}

/// Whether this visit must be written: an active Free VPS, seen by its owner, not recorded today.
fn must_record(plan: &str, billing_status: &str, admin_view: bool, last_used: Option<i64>, now: i64) -> bool {
    plan == "free" && billing_status == "active" && !admin_view && last_used.is_none_or(|at| now - at > RECORD_EVERY_MS)
}

/// The owner used this server. Never fails the request it belongs to.
pub async fn record_owner_use(state: &AppState, user: &SessionUser, instance: &Owned) {
    record(state, user.impersonation.is_some(), instance).await;
}

/// The same for a call of the owner through the KmerHosting API, the Dashboard or the MCP server.
pub async fn record_api_use(state: &AppState, instance: &Owned) {
    record(state, false, instance).await;
}

async fn record(state: &AppState, admin_view: bool, instance: &Owned) {
    let last_used = instance.opt("lastUsedAt").and_then(crate::billing_events::ms_of);
    if !must_record(instance.plan_code(), instance.billing_status(), admin_view, last_used, now_ms()) {
        return;
    }
    let saved = state
        .db
        .query("update public.yts_instances set last_used_at=now() where id=$1 and plan_code='free' and billing_status='active'", params![instance.id()])
        .await;
    if let Err(e) = saved {
        tracing::error!("Free VPS use not recorded for {}: {e}", instance.id());
    }
}

/// The newest sign-in (seconds) in the last records of a `/var/log/wtmp` (glibc `struct utmp` of
/// 384 bytes: the type at 0, 7 for a user session; the time at 340). Dates in the future are ignored.
fn last_login(wtmp: &[u8], now_secs: i64) -> Option<i64> {
    const RECORD: usize = 384;
    const USER_PROCESS: i16 = 7;
    let (records, rest) = wtmp.as_chunks::<RECORD>();
    if !rest.is_empty() {
        return None;
    }
    records
        .iter()
        .filter(|r| i16::from_le_bytes([r[0], r[1]]) == USER_PROCESS)
        .map(|r| i64::from(i32::from_le_bytes([r[340], r[341], r[342], r[343]])))
        .filter(|at| *at > 0 && *at <= now_secs)
        .max()
}

/// Reads the last SSH sign-in of every running Free VPS not seen today. The file is read inside the
/// server, never from the host: its owner controls that file system.
pub async fn record_ssh_logins(state: &AppState) -> Result<usize> {
    let servers = state
        .db
        .query(
            &format!(
                r#"select i.id, i.lxd_name as "lxdName", {} as "hostId"
                     from public.yts_instances i left join public.yts_orders o on o.id=i.order_id
                    where i.plan_code='free' and i.status='running' and i.billing_status='active'
                      and i.last_used_at < now() - interval '20 hours'"#,
                crate::reconcile::INSTANCE_HOST_SQL
            ),
            params![],
        )
        .await?;
    let mut updated = 0;
    for server in &servers.rows {
        let name = str_of(server, "lxdName");
        let Ok(host) = crate::hosts::get(&state.db, str_of(server, "hostId")).await else { continue };
        let read = crate::args![
            "exec",
            name,
            "--project",
            crate::lxd::LXD_PROJECT,
            "--",
            "sh",
            "-c",
            "[ -s /var/log/wtmp ] && tail -c 38400 /var/log/wtmp | base64 | tr -d '\\n'"
        ];
        // No file, no such command, or the server is busy: opening the server page counts too.
        let Ok(out) = crate::lxd::run_lxc(&host, &read, 15_000).await else { continue };
        let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(out.stdout.trim()) else { continue };
        let Some(at) = last_login(&bytes, now_ms() / 1000) else { continue };
        let changed = state
            .db
            .query(
                "update public.yts_instances set last_used_at=$1::timestamptz
                  where id=$2 and plan_code='free' and billing_status='active' and last_used_at < $1::timestamptz returning id",
                params![crate::db::iso_from_ms(at * 1000), str_of(server, "id")],
            )
            .await?;
        updated += changed.rows.len();
    }
    Ok(updated)
}

pub fn start_free_usage_worker(state: &AppState) {
    if !state.start_once("free-usage") {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        tokio::time::sleep(SSH_FIRST_CHECK).await;
        loop {
            match record_ssh_logins(&state).await {
                Ok(count) => tracing::info!(count, "Free VPS sign-ins recorded"),
                Err(e) => tracing::error!("Free VPS sign-in check failed: {e}"),
            }
            tokio::time::sleep(SSH_CHECK_EVERY).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_798_000_000_000;

    #[test]
    fn inactive_after_thirty_days_without_use() {
        for (days, expected) in [(0, false), (26, false), (27, false), (29, false), (30, true), (60, true)] {
            assert_eq!(inactive(Some(NOW - days * DAY_MS), NOW), expected, "day {days}");
        }
        assert!(!inactive(None, NOW));
    }

    #[test]
    fn only_the_owner_of_an_active_free_server_counts_once_a_day() {
        let old = Some(NOW - 2 * DAY_MS);
        assert!(must_record("free", "active", false, old, NOW));
        assert!(must_record("free", "active", false, None, NOW));
        assert!(!must_record("free", "active", true, old, NOW), "administrator view");
        assert!(!must_record("free", "suspended", false, old, NOW), "an inactive server needs the click");
        assert!(!must_record("t512", "active", false, old, NOW), "paid server");
        assert!(!must_record("free", "active", false, Some(NOW - 3_600_000), NOW), "already recorded today");
    }

    fn record(kind: i16, at: i32) -> Vec<u8> {
        let mut r = vec![0u8; 384];
        r[..2].copy_from_slice(&kind.to_le_bytes());
        r[340..344].copy_from_slice(&at.to_le_bytes());
        r
    }

    #[test]
    fn the_last_ssh_session_is_read_from_wtmp() {
        // boot (2), session (7), logout (8), an older session, a date in the future.
        let data = [record(2, 500), record(7, 300), record(8, 600), record(7, 200), record(7, 5000)].concat();
        assert_eq!(last_login(&data, 1000), Some(300));
        assert_eq!(last_login(&record(2, 500), 1000), None, "a restart is not a use");
        assert_eq!(last_login(&data[1..], 1000), None);
        assert_eq!(last_login(&[], 1000), None);
    }
}
