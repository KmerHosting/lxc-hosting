//! Free VPS: free indefinitely while its owner uses it.
//!
//! "Used" means the owner came back: opened the server page or the terminal, acted on the server,
//! or signed in over SSH. A bot running alone does not count, nor does an administrator viewing the
//! account, nor a call through the KmerHosting API or MCP server, which can only read a Free VPS
//! (crate::routes::internal).
//!
//! After `WARN_AFTER_DAYS` without use the owner gets one email with the date of the stop. After
//! `STOP_AFTER_DAYS`, and never before that date, the server is stopped with its data; the owner
//! starts it again with one click. `DELETE_AFTER_DAYS` after the stop it is deleted
//! (crate::subscriptions). A server that is already stopped has nothing to be warned about: its
//! `DELETE_AFTER_DAYS` start with the email that says it is stopped.
//!
//! Before the email and before the stop, the last SSH sign-in is read again inside the server. When
//! it cannot be read, that proves nothing: the server is left alone and tried again later, for
//! `UNREAD_LIMIT_DAYS` at most.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{Value, json};

use crate::billing_events::{Email, Event, insert_event, ms_of};
use crate::db::{Database, P};
use crate::error::{Error, Result};
use crate::hosts::HostRef;
use crate::instance_access::Owned;
use crate::params;
use crate::session::SessionUser;
use crate::state::AppState;
use crate::util::{now_ms, str_of, truthy};

pub const WARN_AFTER_DAYS: i64 = 5;
pub const STOP_AFTER_DAYS: i64 = 7;
pub const DELETE_AFTER_DAYS: i64 = 30;
pub const DAY_MS: i64 = 86_400_000;

/// How long an unreadable sign-in puts a stop off.
const UNREAD_LIMIT_DAYS: i64 = 7;
/// Servers handled per cycle, stops and warnings together: many at once would load the hosts and
/// send a burst of emails.
const PER_CYCLE: usize = 5;
const CYCLE_EVERY: Duration = Duration::from_secs(5 * 60);
/// A server that could not be handled leaves its place to the next ones for this long.
const RETRY_AFTER: Duration = Duration::from_secs(3600);

/// One write an hour per server is enough.
const RECORD_EVERY_MS: i64 = 3_600_000;
const SSH_CHECK_EVERY: Duration = Duration::from_secs(6 * 3600);
const SSH_FIRST_CHECK: Duration = Duration::from_secs(5 * 60);

/// The answer to a start that comes after the end of the `DELETE_AFTER_DAYS`.
pub const TOO_LATE: &str = "This Free VPS can no longer be started: it is being deleted. You can request a new one.";

/// Whether this visit must be written: an active Free VPS, seen by its owner, not recorded this hour.
fn must_record(plan: &str, billing_status: &str, admin_view: bool, last_used: Option<i64>, now: i64) -> bool {
    plan == "free" && billing_status == "active" && !admin_view && last_used.is_none_or(|at| now - at > RECORD_EVERY_MS)
}

/// The owner used this server. Never fails the request it belongs to.
pub async fn record_owner_use(state: &AppState, user: &SessionUser, instance: &Owned) {
    record(state, user.impersonation.is_some(), instance).await;
}

async fn record(state: &AppState, admin_view: bool, instance: &Owned) {
    let last_used = instance.opt("lastUsedAt").and_then(ms_of);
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

/// What the server says about SSH sign-ins.
#[derive(Debug, Default, PartialEq)]
struct SignIns {
    /// The newest one found (seconds).
    last: Option<i64>,
    /// Everything was read, so nothing newer was missed.
    complete: bool,
}

/// The sessions with a terminal, in the only file every version of glibc shares.
const READ_WTMP: &str = r#"for f in /var/log/wtmp /var/log/wtmp.1; do [ -s $f ] && echo "wtmp $(tail -c 38400 $f | base64 | tr -d '\n')"; done; echo end"#;

/// The same, then what wtmp does not know: sessions still open, and sign-ins without a terminal
/// (sftp, editors) or on a system without wtmp, from the journal or the log files.
const READ_ALL: &str = r#"for f in /var/log/wtmp /var/log/wtmp.1; do [ -s $f ] && echo "wtmp $(tail -c 38400 $f | base64 | tr -d '\n')"; done
grep -qE 'sshd[a-z-]*: [^ ]+@' /proc/[0-9]*/cmdline 2>/dev/null && echo open
if command -v journalctl >/dev/null 2>&1; then
  l=$(timeout 20 journalctl -q --no-pager -r -n 1 -o short-unix --since -8days -t sshd -t sshd-session -g '^Accepted ' 2>/dev/null)
  [ $? = 124 ] && echo busy
  [ -n "$l" ] && echo "journal $l"
fi
for f in /var/log/auth.log /var/log/auth.log.1 /var/log/secure /var/log/messages /var/log/messages.0; do
  [ -s $f ] || continue
  l=$(tail -c 3000000 $f | grep -aE 'sshd[a-z-]*\[[0-9]+\]: Accepted ' | tail -n 1)
  [ -n "$l" ] && echo "syslog $(date +%z) $l"
done
echo end"#;

/// The time (seconds) of a log line: `2026-12-31T10:00:00+01:00 ...`, or `Dec 31 10:00:00 ...` with
/// the time zone of the server (`+0100`) and no year.
fn syslog_time(offset: &str, line: &str, now_secs: i64) -> Option<i64> {
    use chrono::{DateTime, Datelike, NaiveDateTime};
    if let Some(at) = line.split(' ').next().and_then(|first| DateTime::parse_from_rfc3339(first).ok()) {
        return Some(at.timestamp());
    }
    let zone: i64 = offset.parse().ok()?;
    let shift = (zone / 100) * 3600 + (zone % 100) * 60;
    let year = DateTime::from_timestamp(now_secs + shift, 0)?.year();
    let stamp = line.get(..15)?;
    // Without a year, a date in the future is one of last year.
    [year, year - 1]
        .iter()
        .filter_map(|year| NaiveDateTime::parse_from_str(&format!("{year} {stamp}"), "%Y %b %e %H:%M:%S").ok())
        .map(|at| at.and_utc().timestamp() - shift)
        .find(|at| *at <= now_secs)
}

/// Reads the output of `READ_WTMP` or `READ_ALL`. The owner controls it: at worst they keep their
/// own server running.
fn parse_sign_ins(out: &str, now_secs: i64) -> SignIns {
    let mut found = SignIns::default();
    let mut busy = false;
    for line in out.lines() {
        let (kind, rest) = line.split_once(' ').unwrap_or((line, ""));
        let at = match kind {
            "wtmp" => base64::engine::general_purpose::STANDARD.decode(rest.trim()).ok().and_then(|bytes| last_login(&bytes, now_secs)),
            "open" => Some(now_secs),
            "journal" => rest.split(['.', ' ']).next().and_then(|secs| secs.parse().ok()),
            "syslog" => rest.split_once(' ').and_then(|(offset, line)| syslog_time(offset, line, now_secs)),
            "busy" => {
                busy = true;
                None
            }
            "end" => {
                found.complete = !busy;
                None
            }
            _ => None,
        };
        found.last = found.last.max(at.filter(|at| *at > 0 && *at <= now_secs));
    }
    found
}

/// The file is read inside the server, never from the host: its owner controls that file system.
async fn read_sign_ins(host: &HostRef, name: &str, script: &str, timeout_ms: u64) -> SignIns {
    let read = crate::args!["exec", name, "--project", crate::lxd::LXD_PROJECT, "--", "sh", "-c", script];
    match crate::lxd::run_lxc(host, &read, timeout_ms).await {
        Ok(out) => parse_sign_ins(&out.stdout, now_ms() / 1000),
        // The host or the server is busy, or there is no such command.
        Err(_) => SignIns::default(),
    }
}

/// Writes a sign-in newer than the last known use. False when it is not newer.
pub async fn save_sign_in(db: &Database, id: &str, at_secs: i64) -> Result<bool> {
    let changed = db
        .query(
            "update public.yts_instances set last_used_at=$1::timestamptz
              where id=$2 and plan_code='free' and billing_status='active' and last_used_at < $1::timestamptz returning id",
            params![crate::db::iso_from_ms(at_secs * 1000), id],
        )
        .await?;
    Ok(!changed.rows.is_empty())
}

/// Reads the last SSH sign-in of every running Free VPS not seen today.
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
        let Ok(host) = crate::hosts::get(&state.db, str_of(server, "hostId")).await else { continue };
        let Some(at) = read_sign_ins(&host, str_of(server, "lxdName"), READ_WTMP, 15_000).await.last else { continue };
        updated += usize::from(save_sign_in(&state.db, str_of(server, "id"), at).await?);
    }
    Ok(updated)
}

/// The owner starts the server: active, a full `STOP_AFTER_DAYS` from now, and no deletion date. The
/// traffic month goes on when it is not over; otherwise a new one starts now. Returns its end, or
/// None when the deletion is already due.
pub async fn renew_use(db: &Database, id: &str) -> Result<Option<Value>> {
    let renewed = db
        .query(
            r#"update public.yts_instances
               set billing_status='active', suspended_at=null, delete_at=null, grace_ends_at=null, last_used_at=now(),
                   billing_cycle_started_at=case when renews_at <= now() then now() else billing_cycle_started_at end,
                   renews_at=case when renews_at <= now() then now() + interval '1 month' else renews_at end, updated_at=now()
               where id=$1 and plan_code='free' and status <> 'deleted'
                 and (billing_status='active' or (billing_status='suspended' and (delete_at is null or delete_at > now())))
               returning renews_at as "renewsAt""#,
            params![id],
        )
        .await?;
    Ok(renewed.into_first().map(|row| row.get("renewsAt").cloned().unwrap_or(Value::Null)))
}

/// Starts the server unless it already runs. The caller holds its operation lock.
pub async fn start_if_stopped(state: &AppState, instance: &Owned) -> Result<()> {
    let host = instance.host(&state.db).await?;
    let runtime = crate::lxd::get_lxd_instance(&host, instance.lxd_name()).await?;
    if runtime.as_ref().map(crate::lxd::status_of) != Some("running") {
        crate::lxd::perform_instance_action(&host, instance.lxd_name(), "start").await?;
    }
    set_status(state, instance.id(), "running").await
}

async fn set_status(state: &AppState, id: &str, status: &str) -> Result<()> {
    state.db.query("update public.yts_instances set status=$1, updated_at=now() where id=$2 and status <> $1", params![status, id]).await?;
    Ok(())
}

/// The event of the warning for this period without use. It names the date of the stop, so a new
/// use starts a new one.
const WARNING_KEY_SQL: &str = "'free-unused:' || i.id || ':' || i.last_used_at::text";

fn due_sql(condition: &str) -> String {
    format!(
        r#"select i.id, i.user_id as "userId", i.order_id as "orderId", i.lxd_name as "lxdName", i.hostname, i.status,
              i.last_used_at as "lastUsedAt", {WARNING_KEY_SQL} as "warningKey", {} as "hostId",
              (select e.metadata->>'inactiveAt' from public.yts_events e where e.event_key={WARNING_KEY_SQL}) as "stopAt"
         from public.yts_instances i left join public.yts_orders o on o.id=i.order_id
        where i.plan_code='free' and i.billing_status='active' and i.pool_id is null and i.status not in ('deleted','deploying')
          and i.last_used_at <= now() - make_interval(days => $1::integer) and i.id <> all($2::uuid[]) and {condition}
        order by i.last_used_at, i.id limit $3"#,
        crate::reconcile::INSTANCE_HOST_SQL
    )
}

/// Servers to stop, the longest unused first: warned with a date that has passed, or already stopped.
pub async fn due_stops(db: &Database, skip: &[String], limit: usize) -> Result<Vec<Value>> {
    let warned = format!(
        "(i.status not in ('running','frozen') or exists (select 1 from public.yts_events e
            where e.event_key={WARNING_KEY_SQL} and (e.metadata->>'inactiveAt')::timestamptz <= now()))"
    );
    Ok(db.query(&due_sql(&warned), params![STOP_AFTER_DAYS, P::array(skip), limit]).await?.rows)
}

/// Running servers whose owner must be warned, the longest unused first.
pub async fn due_warnings(db: &Database, skip: &[String], limit: usize) -> Result<Vec<Value>> {
    let not_warned = format!("i.status in ('running','frozen') and not exists (select 1 from public.yts_events e where e.event_key={WARNING_KEY_SQL})");
    Ok(db.query(&due_sql(&not_warned), params![WARN_AFTER_DAYS, P::array(skip), limit]).await?.rows)
}

/// The one warning, with the date of the stop: `STOP_AFTER_DAYS` after the last use, and always the
/// full notice for a server that was unused for longer.
pub async fn warn(state: &AppState, server: &Value, now: i64) -> Result<()> {
    let last_used = ms_of(str_of(server, "lastUsedAt")).unwrap_or(now);
    let stop_at = crate::db::iso_from_ms((last_used + STOP_AFTER_DAYS * DAY_MS).max(now + (STOP_AFTER_DAYS - WARN_AFTER_DAYS) * DAY_MS));
    let hostname = str_of(server, "hostname");
    let facts = json!({ "hostname": hostname, "inactiveAt": stop_at });
    let client = state.db.connect_client().await?;
    insert_event(
        &client,
        Event {
            user_id: str_of(server, "userId"),
            order_id: server.get("orderId").and_then(Value::as_str),
            instance_id: str_of(server, "id"),
            level: "info",
            message: "Free VPS not used: it will be stopped in 2 days".into(),
            key: Some(str_of(server, "warningKey").to_string()),
            metadata: facts.clone(),
            email: Some(Email { template: "free-unused", subject: format!("Your Free VPS will be stopped in 2 days - {hostname}"), payload: facts }),
        },
    )
    .await
}

/// Writes the stop and its email; the `DELETE_AFTER_DAYS` count from now. False when the owner used
/// the server in the meantime.
pub async fn mark_stopped(state: &AppState, id: &str) -> Result<bool> {
    let client = state.db.connect_client().await?;
    client.begin().await?;
    let done: Result<bool> = async {
        let stopped = client
            .query(
                r#"update public.yts_instances i
                      set billing_status='suspended', suspended_at=now(), delete_at=now() + make_interval(days => $2::integer),
                          next_renewal_attempt_at=null, updated_at=now()
                    where i.id=$1 and i.plan_code='free' and i.billing_status='active' and i.status <> 'deleted'
                      and i.last_used_at <= now() - make_interval(days => $3::integer)
                returning i.user_id as "userId", i.order_id as "orderId", i.hostname, i.delete_at as "deleteAt", i.last_used_at as "lastUsedAt",
                          (select p.name from public.yts_plans p where p.code=i.plan_code) as "planName""#,
                params![id, DELETE_AFTER_DAYS, STOP_AFTER_DAYS],
            )
            .await?;
        let Some(row) = stopped.first() else { return Ok(false) };
        let hostname = str_of(row, "hostname");
        insert_event(
            &client,
            Event {
                user_id: str_of(row, "userId"),
                order_id: row.get("orderId").and_then(Value::as_str),
                instance_id: id,
                level: "warning",
                message: "Free VPS stopped: not used for 7 days".into(),
                key: Some(format!("free-inactive:{id}:{}", str_of(row, "lastUsedAt"))),
                metadata: json!({ "deleteAt": row.get("deleteAt") }),
                email: Some(Email {
                    template: "free-inactive",
                    subject: format!("Free VPS stopped - {hostname}"),
                    payload: json!({ "hostname": hostname, "planName": row.get("planName"), "deleteAt": row.get("deleteAt") }),
                }),
            },
        )
        .await?;
        Ok(true)
    }
    .await;
    match done {
        Ok(marked) => {
            client.commit().await?;
            Ok(marked)
        }
        Err(e) => {
            client.rollback().await;
            Err(e)
        }
    }
}

/// Whether an unreadable sign-in still puts the next step off, `due` being its date.
fn wait_for_sign_ins(due: i64, now: i64) -> bool {
    now < due + UNREAD_LIMIT_DAYS * DAY_MS
}

#[derive(Debug, PartialEq)]
enum Outcome {
    Done,
    /// Nothing was decided: try again later.
    Later,
}

/// The state of the server on its host, written down when the stored one was out of date.
async fn live_status(state: &AppState, host: &HostRef, server: &Value) -> Result<&'static str> {
    let runtime = crate::lxd::get_lxd_instance(host, str_of(server, "lxdName")).await?;
    let status = runtime.as_ref().map(crate::lxd::status_of).ok_or_else(|| Error::msg("the server is not on its host"))?;
    if status != str_of(server, "status") && !state.is_instance_operation_active(str_of(server, "id")) {
        set_status(state, str_of(server, "id"), status).await?;
    }
    Ok(status)
}

async fn warn_unused(state: &AppState, server: &Value) -> Result<Outcome> {
    let id = str_of(server, "id");
    let host = crate::hosts::get(&state.db, str_of(server, "hostId")).await?;
    match live_status(state, &host, server).await? {
        "running" => {
            let found = read_sign_ins(&host, str_of(server, "lxdName"), READ_ALL, 45_000).await;
            if let Some(at) = found.last
                && save_sign_in(&state.db, id, at).await?
            {
                return Ok(Outcome::Done);
            }
            let due = ms_of(str_of(server, "lastUsedAt")).unwrap_or(i64::MAX / 2) + WARN_AFTER_DAYS * DAY_MS;
            if !found.complete && wait_for_sign_ins(due, now_ms()) {
                return Ok(Outcome::Later);
            }
        }
        "frozen" => {}
        // Stopped in the meantime: nothing to warn about.
        "stopped" => return Ok(Outcome::Done),
        _ => return Ok(Outcome::Later),
    }
    warn(state, server, now_ms()).await?;
    Ok(Outcome::Done)
}

async fn stop_unused(state: &AppState, server: &Value) -> Result<Outcome> {
    let (id, name) = (str_of(server, "id"), str_of(server, "lxdName"));
    let host = crate::hosts::get(&state.db, str_of(server, "hostId")).await?;
    let status = live_status(state, &host, server).await?;
    if !matches!(status, "running" | "frozen" | "stopped") {
        return Ok(Outcome::Later);
    }
    if status != "stopped" {
        // The stored state said stopped, but it runs: the owner is warned first.
        let Some(stop_at) = ms_of(str_of(server, "stopAt")).filter(|at| *at <= now_ms()) else { return Ok(Outcome::Done) };
        if status == "running" {
            let found = read_sign_ins(&host, name, READ_ALL, 45_000).await;
            if let Some(at) = found.last
                && save_sign_in(&state.db, id, at).await?
            {
                return Ok(Outcome::Done);
            }
            if !found.complete && wait_for_sign_ins(stop_at, now_ms()) {
                return Ok(Outcome::Later);
            }
        }
    }
    let Some(_guard) = state.instance_operation(id) else { return Ok(Outcome::Later) };
    let unused =
        "select 1 as due from public.yts_instances where id=$1 and billing_status='active' and last_used_at <= now() - make_interval(days => $2::integer)";
    if state.db.query(unused, params![id, STOP_AFTER_DAYS]).await?.rows.is_empty() {
        return Ok(Outcome::Done);
    }
    // Stopped first: the days before the deletion only start once it really is.
    if status != "stopped" {
        crate::lxd::perform_instance_action(&host, name, "stop").await?;
        set_status(state, id, "stopped").await?;
    }
    if !mark_stopped(state, id).await? && status != "stopped" {
        // The owner opened the page while it was stopping.
        crate::lxd::perform_instance_action(&host, name, "start").await?;
        set_status(state, id, "running").await?;
    }
    Ok(Outcome::Done)
}

/// Stops and warns `PER_CYCLE` servers at most. `later` holds those that are not tried again yet.
async fn unused_cycle(state: &AppState, later: &mut HashMap<String, Instant>) -> Result<()> {
    later.retain(|_, until| *until > Instant::now());
    let skip: Vec<String> = later.keys().cloned().collect();
    let stops = due_stops(&state.db, &skip, PER_CYCLE).await?;
    let warnings = if stops.len() < PER_CYCLE { due_warnings(&state.db, &skip, PER_CYCLE - stops.len()).await? } else { vec![] };
    for (server, stop) in stops.iter().map(|s| (s, true)).chain(warnings.iter().map(|s| (s, false))) {
        let outcome = if stop { stop_unused(state, server).await } else { warn_unused(state, server).await };
        let outcome = outcome.unwrap_or_else(|e| {
            tracing::warn!("Unused Free VPS {} not handled: {}", str_of(server, "id"), e.message);
            Outcome::Later
        });
        if outcome == Outcome::Later {
            later.insert(str_of(server, "id").to_string(), Instant::now() + RETRY_AFTER);
        }
    }
    Ok(())
}

/// One portal at a time, also while a new version replaces the old one.
async fn locked_cycle(state: &AppState, later: &mut HashMap<String, Instant>) -> Result<()> {
    let control = state.db.connect_client().await?;
    let locked = control.query("select pg_try_advisory_lock(hashtext('yts_free_unused_cycle')) as locked", params![]).await?;
    if !locked.first().and_then(|r| r.get("locked")).is_some_and(truthy) {
        return Ok(());
    }
    let result = unused_cycle(state, later).await;
    let _ = control.query("select pg_advisory_unlock(hashtext('yts_free_unused_cycle'))", params![]).await;
    result
}

pub fn start_free_usage_worker(state: &AppState) {
    if !state.start_once("free-usage") {
        return;
    }
    let sign_ins = state.clone();
    tokio::spawn(async move {
        tokio::time::sleep(SSH_FIRST_CHECK).await;
        loop {
            match record_ssh_logins(&sign_ins).await {
                Ok(count) => tracing::info!(count, "Free VPS sign-ins recorded"),
                Err(e) => tracing::error!("Free VPS sign-in check failed: {e}"),
            }
            tokio::time::sleep(SSH_CHECK_EVERY).await;
        }
    });
    // A test copy (DEPLOY-TEST.md) can neither read sign-ins nor stop a server.
    if crate::config::test_mode() {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        let mut later = HashMap::new();
        loop {
            tokio::time::sleep(CYCLE_EVERY).await;
            if let Err(e) = locked_cycle(&state, &mut later).await {
                tracing::error!("Unused Free VPS cycle failed: {e}");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_798_000_000_000;

    #[test]
    fn only_the_owner_of_an_active_free_server_counts_once_a_day() {
        let old = Some(NOW - 2 * DAY_MS);
        assert!(must_record("free", "active", false, old, NOW));
        assert!(must_record("free", "active", false, None, NOW));
        assert!(!must_record("free", "active", true, old, NOW), "administrator view");
        assert!(!must_record("free", "suspended", false, old, NOW), "a stopped server needs the click");
        assert!(!must_record("t512", "active", false, old, NOW), "paid server");
        assert!(!must_record("free", "active", false, Some(NOW - 3_600_000), NOW), "already recorded this hour");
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

    #[test]
    fn five_seven_and_thirty_more_days() {
        assert_eq!((WARN_AFTER_DAYS, STOP_AFTER_DAYS, DELETE_AFTER_DAYS), (5, 7, 30));
        // The texts of the emails and of the page say the same numbers.
        for (template, days) in [("free-unused", "at least 5 days"), ("free-inactive", "at least 7 days"), ("free-inactive", "30 more days")] {
            assert!(crate::mail::render_text(template, &Default::default(), crate::mail_texts::Lang::En).contains(days), "{template}");
        }
    }

    #[test]
    fn an_unreadable_sign_in_is_not_a_proof_of_non_use() {
        // The host was busy, the answer was cut, or the journal took too long.
        assert_eq!(parse_sign_ins("", 1000), SignIns { last: None, complete: false });
        assert_eq!(parse_sign_ins("journal 900.5 host sshd[1]: Accepted", 1000), SignIns { last: Some(900), complete: false });
        assert_eq!(parse_sign_ins("busy\nend\n", 1000), SignIns { last: None, complete: false });
        assert_eq!(parse_sign_ins("end\n", 1000), SignIns { last: None, complete: true });
        assert!(wait_for_sign_ins(NOW, NOW + 6 * DAY_MS));
        assert!(!wait_for_sign_ins(NOW, NOW + 7 * DAY_MS), "not for ever");
    }

    #[test]
    fn the_newest_sign_in_of_every_source_counts() {
        let wtmp = base64::engine::general_purpose::STANDARD.encode(record(7, 300));
        let out = format!("wtmp {wtmp}\njournal 700.123456 web sshd-session[12]: Accepted publickey for root\nend\n");
        assert_eq!(parse_sign_ins(&out, 1000), SignIns { last: Some(700), complete: true });
        assert_eq!(parse_sign_ins(&format!("wtmp {wtmp}\nopen\nend\n"), 1000).last, Some(1000), "still connected");
        assert_eq!(parse_sign_ins("journal 5000.1 x\nwtmp ???\nend\n", 1000), SignIns { last: None, complete: true });
        let at = |text: &str| chrono::DateTime::parse_from_rfc3339(text).unwrap().timestamp();
        let now = at("2027-01-02T00:00:00Z");
        for (line, expected) in [
            ("syslog +0000 2026-12-31T10:00:00.123456+01:00 web sshd[1]: Accepted password", "2026-12-31T09:00:00Z"),
            ("syslog +0100 Dec 31 10:00:00 web sshd[1]: Accepted password", "2026-12-31T09:00:00Z"),
            ("syslog -0530 Jan  1 10:00:00 web sshd[1]: Accepted password", "2027-01-01T15:30:00Z"),
        ] {
            assert_eq!(parse_sign_ins(line, now).last, Some(at(expected)), "{line}");
        }
        assert_eq!(parse_sign_ins("syslog +0000 nonsense", now).last, None);
    }
}
