//! Rescue mode: for a server that does not start or cannot be reached. The server is stopped and a
//! small temporary system starts with the disk of the server at /mnt/server, opened through the web
//! terminal only. It has no network card: no address, no port, no traffic. Leaving removes it and
//! starts the server again; it also ends by itself after four hours.
//!
//! Everything is off unless YTS_RESCUE_ENABLED=1: no page element, routes answer 404, no worker.
//!
//! public.yts_rescue_sessions is the record, so a restart of the portal continues where it was. The
//! registry below is its copy in memory: `AppState::instance_operation` refuses a listed server, so
//! every action that touches the disk or the power of a server is refused without knowing why.

use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::{Value, json};

use crate::args;
use crate::customer_text;
use crate::error::{Error, Result};
use crate::hosts::Host;
use crate::instance_access::{Owned, get_owned_instance, record_instance_event};
use crate::lxd::{self, LXD_PROJECT, lxc_t};
use crate::params;
use crate::reconcile::{FailureCount, ops_alert};
use crate::state::{AppState, OperationGuard};
use crate::util::{str_of, truthy};

pub const MAX_HOURS: i64 = 4;
const TICK: Duration = Duration::from_secs(60);
const LOAD_RETRY: Duration = Duration::from_secs(5);
/// Failed passes in a row before the Admin Console is told.
const ALERT_AFTER: u32 = 5;
/// Small (3 MB to download, 12 MB on the disk, 1 MB of memory), so it also starts on a busy host.
/// What it does not have is on the disk of the server: `chroot /mnt/server`.
const DEFAULT_IMAGE: &str = "images:alpine/3.24";
/// Set on the temporary system, with the name of its server. Nothing without it is ever removed.
const MARK: &str = "user.kh.rescue";
const POOL: &str = "default";
const POOL_PATH: &str = "/var/snap/lxd/common/lxd/storage-pools/default";

/// A refusal: HTTP status and public text.
pub type Refused = (u16, &'static str);

// ---------------------------------------------------------------------------------------------
// Servers in rescue mode

#[derive(Default)]
pub struct Registry {
    enabled: bool,
    loaded: AtomicBool,
    servers: Mutex<HashSet<String>>,
}

impl Registry {
    pub fn from_env() -> Registry {
        Registry { enabled: crate::config::env("YTS_RESCUE_ENABLED").as_deref() == Some("1"), ..Default::default() }
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// Until the list is read after a start of the portal, every server counts as in rescue: no
    /// action may start a server whose disk is in use.
    pub fn contains(&self, instance_id: &str) -> bool {
        self.enabled && (!self.loaded.load(Ordering::Acquire) || self.known(instance_id))
    }

    pub fn known(&self, instance_id: &str) -> bool {
        self.servers.lock().unwrap_or_else(|p| p.into_inner()).contains(instance_id)
    }

    fn add(&self, instance_id: &str) {
        self.servers.lock().unwrap_or_else(|p| p.into_inner()).insert(instance_id.to_string());
    }

    fn remove(&self, instance_id: &str) {
        self.servers.lock().unwrap_or_else(|p| p.into_inner()).remove(instance_id);
    }

    fn load(&self, ids: impl IntoIterator<Item = String>) {
        self.servers.lock().unwrap_or_else(|p| p.into_inner()).extend(ids);
        self.loaded.store(true, Ordering::Release);
    }
}

/// The refusal of a change on a server in rescue mode, for the actions that do not take the
/// operation lock (web domains, apps, purchases).
pub fn refusal(state: &AppState, instance_id: &str) -> Option<&'static str> {
    state.rescue.contains(instance_id).then(|| state.busy_text(instance_id))
}

/// Rescue mode comes with the paid plans, never with the Free VPS. Databases have no terminal.
pub fn plan_has_rescue(plan: &str) -> bool {
    plan != "free" && !plan.starts_with("db-")
}

fn billing_blocked(instance: &Owned) -> bool {
    matches!(instance.billing_status(), "suspended" | "cancelled")
}

// ---------------------------------------------------------------------------------------------
// The temporary system

pub fn system_name(server: &str) -> String {
    format!("rescue-{server}")
}

/// Whether the owners of the files must be translated for the temporary system to see them as the
/// server does. None: the disk was written with other ids than the ones of the temporary system.
///
/// LXD keeps in `volatile.last_state.idmap` how the disk is written: `[]` (or nothing, for a server
/// that never started) is untranslated, a map is the ids the files carry. Never read from the files:
/// the customer can change their owners.
fn needs_translation(on_disk: Option<&str>, rescue_map: Option<&str>) -> Option<bool> {
    let parse = |text: Option<&str>| match text {
        None | Some("") => Some(json!([])),
        Some(text) => serde_json::from_str::<Value>(text).ok(),
    };
    let on_disk = parse(on_disk)?;
    if on_disk.as_array().is_some_and(Vec::is_empty) {
        return Some(true);
    }
    (on_disk == parse(rescue_map)?).then_some(false)
}

fn create_args(image: &str, server: &str) -> Vec<String> {
    let mark = format!("{MARK}={server}");
    // No profile: the system then has no network card at all.
    let mut all = args!["init", image, system_name(server), "--project", LXD_PROJECT, "--no-profiles", "--storage", POOL, "--device", "root,size=2GiB"];
    for key in [
        mark.as_str(),
        "limits.cpu=1",
        "limits.memory=512MiB",
        "limits.memory.swap=false",
        "limits.processes=512",
        "security.privileged=false",
        "security.nesting=false",
        "boot.autostart=false",
    ] {
        all.extend(args!["--config", key]);
    }
    all
}

fn disk_args(server: &str, translate: bool) -> Vec<String> {
    let source = format!("source={POOL_PATH}/containers/{LXD_PROJECT}_{server}/rootfs");
    let mut all = args!["config", "device", "add", system_name(server), "server", "disk", source, "path=/mnt/server"];
    all.extend(args![format!("shift={translate}"), "--project", LXD_PROJECT]);
    all
}

/// Checks that the disk is there and can be written, then makes `chroot /mnt/server` useful. The
/// mounts exist inside the temporary system only: nothing of them is left on the disk.
const PREPARE: &str = r#"grep -q ' /mnt/server ' /proc/mounts && test -w /mnt/server || exit 20
mount --bind /dev /mnt/server/dev 2>/dev/null
mount -t proc proc /mnt/server/proc 2>/dev/null
mount --rbind /sys /mnt/server/sys 2>/dev/null
cat > /etc/profile.d/kh-rescue.sh <<'KHRESCUE'
echo "Rescue mode. The disk of your server is in /mnt/server."
echo "To use the commands of your server: chroot /mnt/server"
echo "There is no internet connection here. Leave rescue mode from the page of your server."
echo
KHRESCUE
exit 0"#;

async fn create_system(host: &Host, server: &str) -> Result<()> {
    remove_system(host, server).await?;
    let Some(container) = lxd::get_lxd_instance(host, server).await? else { return Err(Error::msg("the server does not exist")) };
    if lxd::status_of(&container) != "stopped" {
        return Err(Error::msg("the server is not stopped"));
    }
    if container.pointer("/expanded_devices/root/pool").and_then(Value::as_str) != Some(POOL) {
        return Err(Error::msg("the disk of the server is in another storage pool"));
    }
    let image = crate::config::env("YTS_RESCUE_IMAGE").unwrap_or_else(|| DEFAULT_IMAGE.into());
    lxc_t(host, create_args(&image, server), 300_000).await?;
    let Some(system) = lxd::get_lxd_instance(host, &system_name(server)).await? else {
        return Err(Error::msg("the temporary system was not created"));
    };
    let config = |container: &Value, key: &str| container.get("config").and_then(|c| c.get(key)).and_then(Value::as_str).map(str::to_string);
    let on_disk = config(&container, "volatile.last_state.idmap");
    let rescue_map = config(&system, "volatile.idmap.next");
    let Some(translate) = needs_translation(on_disk.as_deref(), rescue_map.as_deref()) else {
        return Err(Error::msg("the disk of the server uses another user id map"));
    };
    lxc_t(host, disk_args(server, translate), 60_000).await?;
    start_system(host, server).await
}

async fn start_system(host: &Host, server: &str) -> Result<()> {
    let name = system_name(server);
    lxc_t(host, args!["start", &name, "--project", LXD_PROJECT], 60_000).await?;
    lxc_t(host, args!["exec", &name, "--project", LXD_PROJECT, "--", "sh", "-c", PREPARE], 60_000).await.map(|_| ())
}

/// Removes the temporary system. The disk of the server is only mounted in it, never part of it.
async fn remove_system(host: &Host, server: &str) -> Result<()> {
    let name = system_name(server);
    let Some(system) = lxd::get_lxd_instance(host, &name).await? else { return Ok(()) };
    if system.get("config").and_then(|c| c.get(MARK)).and_then(Value::as_str) != Some(server) {
        return Err(Error::msg(format!("{name} is not a temporary system")));
    }
    lxc_t(host, args!["delete", &name, "--project", LXD_PROJECT, "--force"], 120_000).await.map(|_| ())
}

async fn start_server(state: &AppState, host: &Host, instance: &Owned) -> Result<()> {
    let Some(container) = lxd::get_lxd_instance(host, instance.lxd_name()).await? else { return Err(Error::msg("the server does not exist")) };
    if lxd::status_of(&container) == "stopped" {
        lxd::perform_instance_action(host, instance.lxd_name(), "start").await?;
    }
    save_status(state, instance.id(), "running").await
}

async fn save_status(state: &AppState, instance_id: &str, status: &str) -> Result<()> {
    state
        .db
        .query("update public.yts_instances set status=$1, updated_at=now() where id=$2 and status <> 'deleted'", params![status, instance_id])
        .await?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Sessions

/// Why a rescue ended, as stored in `end_reason`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    Customer,
    Time,
    Billing,
    Deletion,
    Administrator,
}

impl End {
    fn code(self) -> &'static str {
        match self {
            End::Customer => "customer",
            End::Time => "time",
            End::Billing => "billing",
            End::Deletion => "deletion",
            End::Administrator => "administrator",
        }
    }
}

const OPEN_SQL: &str = r#"select s.id::text as id, s.instance_id::text as "instanceId", s.user_id::text as "userId", s.state,
            s.was_running as "wasRunning", s.started_at as "startedAt", s.ends_at as "endsAt", s.ends_at <= now() as due,
            i.lxd_name as "lxdName"
       from public.yts_rescue_sessions s join public.yts_instances i on i.id=s.instance_id
      where s.state in ('starting','active','ending')"#;

async fn open_session(state: &AppState, instance_id: &str) -> Result<Option<Value>> {
    Ok(state.db.query(&format!("{OPEN_SQL} and s.instance_id=$1 limit 1"), params![instance_id]).await?.into_first())
}

/// What the server page shows. None while the option is off.
pub async fn page_info(state: &AppState, instance: &Owned) -> Option<Value> {
    if !state.rescue.enabled() {
        return None;
    }
    let session = if state.rescue.known(instance.id()) { open_session(state, instance.id()).await.ok().flatten() } else { None };
    let field = |key: &str| session.as_ref().and_then(|s| s.get(key)).cloned().unwrap_or(Value::Null);
    Some(json!({ "available": plan_has_rescue(instance.plan_code()), "state": field("state"), "endsAt": field("endsAt") }))
}

/// The container the web terminal opens: the temporary system when the server is in rescue mode.
/// Err: what to answer when nothing can be opened.
pub async fn terminal_target(state: &AppState, instance: &Owned) -> Result<std::result::Result<String, &'static str>> {
    if state.rescue.enabled() && state.rescue.known(instance.id()) {
        let ready = open_session(state, instance.id()).await?.is_some_and(|s| str_of(&s, "state") == "active");
        return Ok(if ready { Ok(system_name(instance.lxd_name())) } else { Err(customer_text::RESCUE_NOT_READY) });
    }
    Ok(if instance.status() == "running" { Ok(instance.lxd_name().to_string()) } else { Err("The instance must be running to open a terminal") })
}

/// Starts rescue mode. Answers once it is recorded; the rest takes up to a minute and continues in
/// the background with the lock.
pub async fn start(state: &AppState, instance: Owned) -> Result<std::result::Result<Value, Refused>> {
    if !plan_has_rescue(instance.plan_code()) {
        return Ok(Err((409, customer_text::RESCUE_PAID_PLANS)));
    }
    if billing_blocked(&instance) {
        return Ok(Err((409, "Renew or reactivate billing before controlling this instance")));
    }
    let Some(guard) = state.instance_operation(instance.id()) else { return Ok(Err((409, state.busy_text(instance.id())))) };
    let host = instance.host(&state.db).await?;
    let Some(container) = lxd::reachable_instance(&host, instance.lxd_name()).await else {
        return Ok(Err((503, customer_text::NOT_RESPONDING)));
    };
    let was_running = matches!(lxd::status_of(&container), "running" | "frozen");
    let created = state
        .db
        .query(
            r#"insert into public.yts_rescue_sessions (instance_id, user_id, state, was_running, ends_at)
               values ($1, $2, 'starting', $3, now() + make_interval(hours => $4::int))
               returning id::text as id, ends_at as "endsAt""#,
            params![instance.id(), instance.user_id(), was_running, MAX_HOURS],
        )
        .await?;
    let Some(session) = created.into_first() else { return Err(Error::msg("The rescue was not recorded")) };
    state.rescue.add(instance.id());
    let _ = record_instance_event(&state.db, &instance, "warning", customer_text::RESCUE_STARTED, json!({})).await;
    let answer = json!({ "available": true, "state": "starting", "endsAt": session.get("endsAt") });
    let task = state.clone();
    tokio::spawn(async move {
        let _guard = guard;
        begin(&task, &instance, str_of(&session, "id"), was_running).await;
    });
    Ok(Ok(answer))
}

async fn begin(state: &AppState, instance: &Owned, session: &str, was_running: bool) {
    let started: Result<()> = async {
        let host = instance.host(&state.db).await?;
        if was_running {
            lxd::perform_instance_action(&host, instance.lxd_name(), "stop").await?;
        }
        save_status(state, instance.id(), "stopped").await?;
        create_system(&host, instance.lxd_name()).await?;
        state.db.query("update public.yts_rescue_sessions set state='active', updated_at=now() where id=$1 and state='starting'", params![session]).await?;
        Ok(())
    }
    .await;
    if let Err(e) = started {
        tracing::error!("Rescue of {} did not start: {e}", instance.lxd_name());
        // When this fails too, the worker tries again.
        if let Err(e) = undo(state, instance, session, was_running, &e.message).await {
            tracing::error!("Rescue of {} could not be undone yet: {e}", instance.lxd_name());
        }
    }
}

/// A rescue that did not start: the server is put back as it was.
async fn undo(state: &AppState, instance: &Owned, session: &str, was_running: bool, cause: &str) -> Result<()> {
    let host = instance.host(&state.db).await?;
    remove_system(&host, instance.lxd_name()).await?;
    let restarted = if was_running && !billing_blocked(instance) { start_server(state, &host, instance).await } else { Ok(()) };
    close(state, instance.id(), session, "failed", None, Some(cause)).await?;
    let error = match restarted {
        Ok(()) => cause.to_string(),
        Err(e) => format!("{cause}; the server did not start: {e}"),
    };
    let _ = record_instance_event(&state.db, instance, "error", customer_text::RESCUE_FAILED, json!({ "error": error })).await;
    Ok(())
}

async fn close(state: &AppState, instance_id: &str, session: &str, to: &str, reason: Option<End>, error: Option<&str>) -> Result<()> {
    state
        .db
        .query(
            "update public.yts_rescue_sessions
                set state=$1, end_reason=coalesce($2, end_reason), last_error=$3, ended_at=now(), updated_at=now()
              where id=$4",
            params![to, reason.map(End::code), error, session],
        )
        .await?;
    state.rescue.remove(instance_id);
    Ok(())
}

async fn mark_ending(state: &AppState, session: &str, reason: End) -> Result<()> {
    state
        .db
        .query(
            "update public.yts_rescue_sessions set state='ending', end_reason=coalesce(end_reason,$1), updated_at=now() where id=$2",
            params![reason.code(), session],
        )
        .await?;
    Ok(())
}

/// Removes the temporary system, then starts the server again or not. The caller holds `_lock`.
async fn finish(state: &AppState, instance: &Owned, session: &str, reason: End, start_again: bool, _lock: &OperationGuard) -> Result<()> {
    mark_ending(state, session, reason).await?;
    let host = instance.host(&state.db).await?;
    remove_system(&host, instance.lxd_name()).await?;
    let started = if start_again { start_server(state, &host, instance).await } else { Ok(()) };
    close(state, instance.id(), session, "ended", None, started.as_ref().err().map(|e| e.message.as_str())).await?;
    let _ = match started {
        Ok(()) => record_instance_event(&state.db, instance, "info", customer_text::RESCUE_ENDED, json!({})).await,
        Err(e) => record_instance_event(&state.db, instance, "error", customer_text::RESCUE_ENDED_NO_START, json!({ "error": e.message })).await,
    };
    Ok(())
}

/// Leaves rescue mode. Answers at once, as `start` does.
pub async fn leave(state: &AppState, instance: Owned) -> Result<std::result::Result<Value, Refused>> {
    let Some(guard) = state.instance_operation_in_rescue(instance.id()) else {
        return Ok(Err((409, "Another action is already in progress")));
    };
    let Some(session) = open_session(state, instance.id()).await? else {
        return Ok(Err((409, customer_text::RESCUE_NOT_ACTIVE)));
    };
    mark_ending(state, str_of(&session, "id"), End::Customer).await?;
    let answer = json!({ "available": true, "state": "ending", "endsAt": session.get("endsAt") });
    let task = state.clone();
    tokio::spawn(async move {
        let start_again = !billing_blocked(&instance);
        if let Err(e) = finish(&task, &instance, str_of(&session, "id"), End::Customer, start_again, &guard).await {
            tracing::error!("Rescue of {} could not end yet: {e}", instance.lxd_name());
        }
    });
    Ok(Ok(answer))
}

/// For the end of a service, a suspension and a deletion: removes the temporary system and leaves
/// the server stopped. Nothing to do when the server is not in rescue mode. An error means that the
/// temporary system may still use the disk: the caller must stop there and try again later.
/// The caller holds the lock of the server (`instance_operation_in_rescue`).
pub async fn end_before(state: &AppState, instance_id: &str, reason: End) -> Result<()> {
    if !state.rescue.enabled() {
        return Ok(());
    }
    let Some(session) = open_session(state, instance_id).await? else { return Ok(()) };
    let host = crate::hosts::for_instance_id(&state.db, instance_id).await?;
    remove_system(&host, str_of(&session, "lxdName")).await?;
    save_status(state, instance_id, "stopped").await?;
    close(state, instance_id, str_of(&session, "id"), "ended", Some(reason), None).await
}

// ---------------------------------------------------------------------------------------------
// Automatic end, and what a restart of the portal left unfinished

#[derive(Debug, PartialEq)]
enum Step {
    /// The start was interrupted: put the server back.
    Undo,
    /// Remove the temporary system, and start the server again or not.
    Finish(End, bool),
    /// The server is gone.
    Forget,
    /// In use: only check that the temporary system runs.
    Check,
}

/// What a session nobody works on needs. `blocked`: suspended or cancelled; None when deleted.
fn next_step(state: &str, due: bool, blocked: Option<bool>) -> Step {
    let Some(blocked) = blocked else { return Step::Forget };
    match state {
        "starting" => Step::Undo,
        _ if blocked => Step::Finish(End::Billing, false),
        "ending" => Step::Finish(End::Customer, true),
        _ if due => Step::Finish(End::Time, true),
        _ => Step::Check,
    }
}

pub fn start_worker(state: &AppState) {
    if !state.rescue.enabled() || !state.start_once("rescue") {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        loop {
            match state.db.query(OPEN_SQL, params![]).await {
                Ok(open) => {
                    state.rescue.load(open.rows.iter().map(|s| str_of(s, "instanceId").to_string()));
                    break;
                }
                Err(e) => tracing::error!("Servers in rescue mode not read yet, actions on servers wait: {e}"),
            }
            tokio::time::sleep(LOAD_RETRY).await;
        }
        let mut failures = FailureCount::default();
        let mut interval = tokio::time::interval(TICK);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            interval.tick().await;
            if let Err(e) = pass(&state, &mut failures).await {
                tracing::error!("Rescue check failed: {e}");
            }
        }
    });
}

async fn pass(state: &AppState, failures: &mut FailureCount) -> Result<()> {
    for session in state.db.query(OPEN_SQL, params![]).await?.rows {
        // Held: the rescue starts or ends right now.
        let Some(guard) = state.instance_operation_in_rescue(str_of(&session, "instanceId")) else { continue };
        let name = str_of(&session, "lxdName").to_string();
        let key = format!("rescue:{name}");
        let user_id = Some(str_of(&session, "userId"));
        match settle(state, &session, &guard).await {
            Ok(()) if failures.succeeded(&key, ALERT_AFTER) => {
                ops_alert(state, &key, "End a rescue", user_id, "rescue_stuck", &format!("The rescue of {name} is settled"), ALERT_AFTER, "recovered").await;
            }
            Ok(()) => {}
            Err(e) => {
                tracing::error!("Rescue of {name}: {e}");
                if failures.failed(&key, ALERT_AFTER) {
                    let text = format!("The rescue of {name} needs a check by hand, its server stays stopped");
                    ops_alert(state, &key, "End a rescue", user_id, "rescue_stuck", &text, ALERT_AFTER, "failed").await;
                }
            }
        }
    }
    Ok(())
}

async fn settle(state: &AppState, listed: &Value, guard: &OperationGuard) -> Result<()> {
    // Read again with the lock: the rescue may have ended since the list was read.
    let Some(session) = open_session(state, str_of(listed, "instanceId")).await? else { return Ok(()) };
    let id = str_of(&session, "id");
    let instance = get_owned_instance(&state.db, str_of(&session, "userId"), str_of(&session, "instanceId")).await?;
    let was_running = session.get("wasRunning").is_some_and(truthy);
    let due = session.get("due").is_some_and(truthy);
    match (next_step(str_of(&session, "state"), due, instance.as_ref().map(billing_blocked)), &instance) {
        (Step::Undo, Some(instance)) => undo(state, instance, id, was_running, "the portal was restarted").await,
        (Step::Finish(reason, start_again), Some(instance)) => finish(state, instance, id, reason, start_again, guard).await,
        (Step::Check, Some(instance)) => {
            // Stopped from inside, or by a restart of the host.
            let host = instance.host(&state.db).await?;
            match lxd::get_lxd_instance(&host, &system_name(instance.lxd_name())).await? {
                None => finish(state, instance, id, End::Administrator, true, guard).await,
                Some(system) if lxd::status_of(&system) == "stopped" => start_system(&host, instance.lxd_name()).await,
                Some(_) => Ok(()),
            }
        }
        _ => end_before(state, str_of(&session, "instanceId"), End::Deletion).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn state(enabled: bool) -> AppState {
        let mut state = AppState::new(Config::for_tests());
        std::sync::Arc::get_mut(&mut state.0).expect("only owner").rescue = Registry { enabled, ..Default::default() };
        state
    }

    #[tokio::test]
    async fn nothing_changes_while_the_option_is_off() {
        let state = state(false);
        state.rescue.add("a");
        assert!(!state.rescue.enabled() && !state.rescue.contains("a"));
        assert!(!state.is_instance_operation_active("a"));
        assert!(state.instance_operation("a").is_some());
        assert!(refusal(&state, "a").is_none());
        // There is no database here: none is asked.
        assert!(end_before(&state, "a", End::Billing).await.is_ok());
    }

    #[tokio::test]
    async fn a_server_in_rescue_refuses_every_action_but_the_end() {
        let state = state(true);
        state.rescue.load(["a".to_string()]);
        assert!(state.instance_operation("a").is_none());
        // The refused attempt did not keep the lock.
        let guard = state.instance_operation_in_rescue("a").expect("billing and the end of the rescue");
        assert!(state.instance_operation_in_rescue("a").is_none());
        drop(guard);
        assert!(state.is_instance_operation_active("a"));
        assert_eq!(state.busy_text("a"), customer_text::RESCUE_ACTIVE);
        assert_eq!(refusal(&state, "a"), Some(customer_text::RESCUE_ACTIVE));
        // Other servers are not concerned.
        assert!(state.instance_operation("b").is_some());
        assert!(refusal(&state, "b").is_none());
        state.rescue.remove("a");
        assert!(state.instance_operation("a").is_some());
    }

    #[tokio::test]
    async fn actions_wait_until_the_list_is_read() {
        let state = state(true);
        assert!(state.instance_operation("a").is_none());
        assert!(state.instance_operation_in_rescue("a").is_some());
        assert_eq!(state.busy_text("a"), "Another action is already in progress");
        state.rescue.load([]);
        assert!(state.instance_operation("a").is_some());
    }

    #[test]
    fn paid_servers_only() {
        for plan in ["t512", "t16g", "custom-0a1b2c3d"] {
            assert!(plan_has_rescue(plan), "{plan}");
        }
        assert!(!plan_has_rescue("free"));
        assert!(!plan_has_rescue("db-1g"));
    }

    #[test]
    fn owners_are_read_from_lxd() {
        let map = r#"[{"Isuid":true,"Isgid":false,"Hostid":1000000,"Nsid":0,"Maprange":1000000000}]"#;
        let other = r#"[{"Isuid":true,"Isgid":false,"Hostid":2000000,"Nsid":0,"Maprange":1000000000}]"#;
        assert_eq!(needs_translation(Some("[]"), Some(map)), Some(true));
        assert_eq!(needs_translation(None, Some(map)), Some(true));
        assert_eq!(needs_translation(Some(map), Some(map)), Some(false));
        assert_eq!(needs_translation(Some(other), Some(map)), None);
        assert_eq!(needs_translation(Some(map), None), None);
        assert_eq!(needs_translation(Some("not json"), Some(map)), None);
    }

    #[test]
    fn the_temporary_system_is_limited_and_has_no_network() {
        let args = create_args(DEFAULT_IMAGE, "a1b2c3");
        for wanted in ["--no-profiles", "limits.memory=512MiB", "limits.cpu=1", "user.kh.rescue=a1b2c3", "security.privileged=false", "rescue-a1b2c3"] {
            assert!(args.iter().any(|a| a == wanted), "{wanted}");
        }
        assert!(!args.iter().any(|a| a.contains("nic") || a.contains("proxy") || a.contains("eth0")));
        let disk = disk_args("a1b2c3", true).join(" ");
        assert!(disk.contains("/containers/lxc-vps-hosting_a1b2c3/rootfs path=/mnt/server shift=true"), "{disk}");
        assert!(crate::terminal_ticket::create_terminal_ticket(Some(&"s".repeat(64)), "u", "i", &system_name("a1b2c3"), None).is_ok());
    }

    #[test]
    fn an_interrupted_rescue_is_settled() {
        // A restart of the portal during the start or the end.
        assert_eq!(next_step("starting", false, Some(false)), Step::Undo);
        assert_eq!(next_step("starting", true, Some(true)), Step::Undo);
        assert_eq!(next_step("ending", false, Some(false)), Step::Finish(End::Customer, true));
        // Four hours.
        assert_eq!(next_step("active", false, Some(false)), Step::Check);
        assert_eq!(next_step("active", true, Some(false)), Step::Finish(End::Time, true));
        // A suspended server does not start again.
        assert_eq!(next_step("active", false, Some(true)), Step::Finish(End::Billing, false));
        assert_eq!(next_step("ending", true, Some(true)), Step::Finish(End::Billing, false));
        assert_eq!(next_step("active", false, None), Step::Forget);
    }
}
