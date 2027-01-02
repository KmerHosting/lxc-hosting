//! Paid backups of a server: 20% of its plan, one automatic backup a night, made and
//! kept on the host of the server by its `kh-backup` program. Everything here waits for
//! YTS_BACKUPS_ENABLED=1.
//!
//! - The option is one row of `yts_backup_services`; `yts_instances.backup_renewal` says that the
//!   next renewals include it. That column alone decides what a renewal costs, whatever the
//!   setting: the dash shows the same amount from the same column.
//! - Turned off, it runs until the end of the paid period; the backups are deleted 7 days later, or
//!   7 days after the server is deleted.
//! - One backup at a time on a host, from 00:00 to 06:00 UTC, never while something else runs on
//!   the server (`AppState::instance_operation`).

use std::collections::{BTreeMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::billing::{LedgerInput, add_ledger_entry};
use crate::billing_actions::{ActionResult, purchase_refusal};
use crate::billing_events::{Event, PaidDocuments, create_paid_documents, insert_event, iso_ms, ms_of, round_money};
use crate::central_credit::with_shortfall;
use crate::customer_text as text;
use crate::db::{Database, Db, P};
use crate::error::{Error, Result};
use crate::hosts::{self, Host, HostRef};
use crate::instance_access::{Owned, free_server_sql, get_owned_instance, record_instance_event};
use crate::reconcile::{INSTANCE_HOST_SQL, ops_alert};
use crate::state::AppState;
use crate::util::{now_ms, num, num_of, str_of, truthy};
use crate::{args, params};

const MINUTE_MS: i64 = 60_000;
const HOUR_MS: i64 = 60 * MINUTE_MS;
const DAY_MS: i64 = 24 * HOUR_MS;

/// `YTS_BACKUPS_ENABLED=1`. Off: no screen, 404 on every address below, no background work.
pub fn enabled() -> bool {
    crate::config::env("YTS_BACKUPS_ENABLED").as_deref() == Some("1")
}

// ---------------------------------------------------------------------------------------------
// Price

const SHARE_OF_PLAN: f64 = 0.20;
const MINIMUM_MONTHLY: f64 = 1.0;
/// What the customer reads on the invoice and in the credit history.
const PURCHASE_TEXT: &str = "LXC server backups";

/// The price of a month: the plan only, without management or extra storage. Same formula in the
/// database (dashboard_sync_lxc_storage_pricing_to_canonical) and in web/src/lib/backup-price.ts.
pub fn monthly_price(plan_price: f64) -> f64 {
    round_money(plan_price * SHARE_OF_PLAN).max(MINIMUM_MONTHLY)
}

/// What backups add to a renewal of `months`: nothing when they are off.
pub fn renewal_price(on: bool, plan_price: f64, months: i64) -> f64 {
    if on { round_money(monthly_price(plan_price) * months as f64) } else { 0.0 }
}

/// The backups in the texts of an order; empty without them.
pub fn order_suffix(on: bool) -> &'static str {
    if on { " + backups" } else { "" }
}

/// Turns on the backups paid with the order of a server, in the transaction that makes its record.
/// Safe to repeat: a new attempt after a failed creation finds them, or starts them again.
pub async fn start_with_server(client: &Db, instance_id: &str) -> Result<()> {
    client
        .query(
            &format!(
                "insert into public.yts_backup_services as s (instance_id,user_id,lxd_name,host_id,status,started_at)
       select i.id,i.user_id,i.lxd_name,{INSTANCE_HOST_SQL},'active',now()
         from public.yts_instances i left join public.yts_orders o on o.id=i.order_id where i.id=$1
       on conflict (instance_id) do update set status='active',started_at=excluded.started_at,ends_at=null,purge_at=null,purged_at=null,
         next_attempt_at=null,missing_reported_at=null,updated_at=now() where s.status='ended'"
            ),
            params![instance_id],
        )
        .await?;
    client
        .query(
            "update public.yts_instances i set backup_renewal=true,updated_at=now()
         where i.id=$1 and exists (select 1 from public.yts_backup_services s where s.instance_id=i.id and s.status='active')",
            params![instance_id],
        )
        .await?;
    Ok(())
}

/// The months the current period was paid for. Not `billing_months`: the customer may already have
/// chosen another length for the next renewals.
fn months_of_period(start: i64, end: i64) -> i64 {
    let months = (end - start) as f64 / (DAY_MS as f64 * 30.4375);
    *[1i64, 3, 6, 12].iter().min_by(|a, b| (**a as f64 - months).abs().total_cmp(&(**b as f64 - months).abs())).expect("periods")
}

/// The price of the rest of the period (at least a cent) and the part of it that is left.
pub fn prorated_price(plan_price: f64, start: i64, end: i64, now: i64) -> (f64, f64) {
    let fraction = ((end - now) as f64 / (end - start).max(1) as f64).clamp(0.0, 1.0);
    (round_money(renewal_price(true, plan_price, months_of_period(start, end)) * fraction).max(0.01), fraction)
}

// ---------------------------------------------------------------------------------------------
// The program on the host

/// How long a backup or a restore may take.
const LONG_MS: u64 = 4 * 60 * 60_000;
const SHORT_MS: u64 = 10 * 60_000;
/// The customer waits for this answer.
const CHECK_MS: u64 = 30_000;

pub type Reply<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// The host side, replaced by a stand-in in the tests.
pub trait Engine: Send + Sync {
    /// Runs `kh-backup` with these words. The error is one of its codes.
    fn call<'a>(&'a self, host: &'a Host, args: Vec<String>, timeout_ms: u64) -> Reply<'a, Result<Value, String>>;
    /// Load average for each processor core; None when the host does not answer.
    fn load<'a>(&'a self, host: &'a Host) -> Reply<'a, Option<f64>>;
    /// Whether the host has room for the first backup of this server.
    fn has_room<'a>(&'a self, db: &'a Database, host: &'a Host, instance: &'a Owned) -> Reply<'a, bool>;
    /// The state of the server; None when it cannot be read.
    fn status<'a>(&'a self, host: &'a Host, lxd_name: &'a str) -> Reply<'a, Option<String>>;
}

pub struct HostEngine;

impl Engine for HostEngine {
    fn call<'a>(&'a self, host: &'a Host, args: Vec<String>, timeout_ms: u64) -> Reply<'a, Result<Value, String>> {
        Box::pin(async move {
            let (stdout, problem) = match host.exec("kh-backup", &args, timeout_ms).await {
                Ok(out) => (out.stdout, String::new()),
                Err(e) => (e.stdout, e.message),
            };
            let answer = parse_answer(&stdout);
            if let Err(code) = &answer {
                tracing::warn!("kh-backup {} on {}: {code} {problem}", args.join(" "), host.id);
            }
            answer
        })
    }

    fn load<'a>(&'a self, host: &'a Host) -> Reply<'a, Option<f64>> {
        Box::pin(async move { parse_load(&host.exec("bash", &args!["-c", "cat /proc/loadavg; nproc"], 20_000).await.ok()?.stdout) })
    }

    fn has_room<'a>(&'a self, db: &'a Database, host: &'a Host, instance: &'a Owned) -> Reply<'a, bool> {
        Box::pin(async move { crate::snapshot_space::has_room_for_backups(db, host, instance).await.unwrap_or(false) })
    }

    fn status<'a>(&'a self, host: &'a Host, lxd_name: &'a str) -> Reply<'a, Option<String>> {
        Box::pin(async move { crate::lxd::reachable_instance(host, lxd_name).await.map(|i| crate::lxd::status_of(&i).to_string()) })
    }
}

/// The last line is the answer. No answer (lost connection, time limit) is a failure.
fn parse_answer(stdout: &str) -> Result<Value, String> {
    let line = stdout.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("");
    let answer: Value = serde_json::from_str(line).unwrap_or(Value::Null);
    if answer.get("ok") == Some(&Value::Bool(true)) {
        return Ok(answer);
    }
    let code = str_of(&answer, "error");
    Err(if matches!(code, "busy" | "not_found" | "no_space" | "storage_unreachable") { code } else { "failed" }.to_string())
}

/// `1.23 0.98 1.01 2/345 6789` then the number of cores.
fn parse_load(output: &str) -> Option<f64> {
    let mut lines = output.lines();
    let load: f64 = lines.next()?.split_whitespace().next()?.parse().ok()?;
    let cores: f64 = lines.next()?.trim().parse().ok()?;
    (cores > 0.0).then_some(load / cores)
}

/// The program names its backups with 16 hexadecimal characters.
fn is_backup_id(id: &str) -> bool {
    id.len() == 16 && id.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

fn listed(answer: &Value) -> Vec<Value> {
    let items = answer.get("backups").and_then(Value::as_array).cloned().unwrap_or_default();
    items
        .iter()
        .filter(|b| is_backup_id(str_of(b, "id")) && ms_of(str_of(b, "time")).is_some())
        .map(|b| json!({ "id": str_of(b, "id"), "time": str_of(b, "time"), "bytes": b.get("bytes") }))
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Turning the option on and off

/// SQL: the option is part of the next renewal. Reads the row, so that it also answers before the
/// column exists.
pub fn renewal_sql(i: &str) -> String {
    format!("coalesce((to_jsonb({i})->>'backup_renewal')::boolean,false)")
}

/// SQL: what backups add to each month of the next renewals, 0 when they are off.
pub fn monthly_sql(i: &str, p: &str) -> String {
    format!("(case when {} then greatest({MINIMUM_MONTHLY}, round({p}.price*{SHARE_OF_PLAN},2)) else 0 end)::float8", renewal_sql(i))
}

/// Why a server cannot get backups; `Never` when the option does not exist for it.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Refusal {
    Never,
    Now(&'static str),
}

impl Refusal {
    fn text(self) -> &'static str {
        match self {
            Refusal::Never => text::BACKUPS_NOT_AVAILABLE,
            Refusal::Now(text) => text,
        }
    }
}

/// `row`: planCode, poolId, freeServer, billingStatus, autoRenew, renewsAt.
fn refusal_of(row: &Value, now: i64) -> Option<Refusal> {
    let plan = str_of(row, "planCode");
    if plan == "free" || plan.starts_with("db-") || row.get("poolId").is_some_and(truthy) || row.get("freeServer").is_some_and(truthy) {
        return Some(Refusal::Never);
    }
    let renews = ms_of(str_of(row, "renewsAt")).unwrap_or(0);
    if str_of(row, "billingStatus") != "active" || !row.get("autoRenew").is_some_and(truthy) || renews <= now {
        return Some(Refusal::Now(text::BACKUPS_NEED_RENEWAL));
    }
    None
}

struct Offer {
    row: Value,
    status: String,
    /// Nothing to pay: turned off earlier, and paid until the end of this period.
    paid: bool,
    monthly: f64,
    amount: f64,
    fraction: f64,
}

async fn load_offer(client: &Db, user_id: &str, instance_id: &str, lock: bool, now: i64) -> Result<Offer> {
    let row = client
        .query(
            &format!(
                r#"select i.id,i.user_id as "userId",i.order_id as "orderId",i.lxd_name as "lxdName",i.hostname,
              i.plan_code as "planCode",i.pool_id as "poolId",{} as "freeServer",p.name as "planName",p.price,
              i.billing_status as "billingStatus",i.auto_renew as "autoRenew",i.billing_months as "billingMonths",
              i.billing_cycle_started_at as "periodStartedAt",i.renews_at as "renewsAt",{INSTANCE_HOST_SQL} as "hostId"
         from public.yts_instances i
         join public.yts_plans p on p.code=i.plan_code
         left join public.yts_orders o on o.id=i.order_id
         where i.id=$1 and i.user_id=$2 and i.status <> 'deleted'
         {}"#,
                free_server_sql("i"),
                if lock { "for update of i" } else { "" }
            ),
            params![instance_id, user_id],
        )
        .await?
        .into_first()
        .ok_or_else(|| Error::msg("Instance not found"))?;
    if let Some(refusal) = refusal_of(&row, now) {
        return Err(Error::msg(refusal.text()));
    }
    let service = client.query(r#"select status,ends_at as "endsAt" from public.yts_backup_services where instance_id=$1"#, params![instance_id]).await?;
    let service = service.into_first().unwrap_or(Value::Null);
    let paid = str_of(&service, "status") == "ending" && ms_of(str_of(&service, "endsAt")).is_some_and(|end| end > now);
    let (start, end) = (ms_of(str_of(&row, "periodStartedAt")).unwrap_or(now), ms_of(str_of(&row, "renewsAt")).unwrap_or(now));
    let (amount, fraction) = if paid { (0.0, 0.0) } else { prorated_price(num_of(&row, "price"), start, end, now) };
    Ok(Offer { status: str_of(&service, "status").to_string(), paid, monthly: monthly_price(num_of(&row, "price")), amount, fraction, row })
}

/// Whether a new payment must be refused: the program of the host does not answer, or the host has
/// no room for the first backup. Backups that run already, or are paid until later, are not asked.
async fn cannot_start(state: &AppState, engine: &dyn Engine, instance: &Owned) -> Result<bool> {
    let sql = "select 1 as running from public.yts_backup_services where instance_id=$1 and (status='active' or (status='ending' and ends_at > now()))";
    if state.db.query(sql, params![instance.id()]).await?.first().is_some() {
        return Ok(false);
    }
    let host = instance.host(&state.db).await?;
    Ok(engine.call(&host, args!["list", instance.lxd_name()], CHECK_MS).await.is_err() || !engine.has_room(&state.db, &host, instance).await)
}

pub async fn quote_action(state: &AppState, engine: &dyn Engine, instance: &Owned) -> Result<ActionResult> {
    // The connection goes back before the host is asked.
    let offer = {
        let client = state.db.connect_client().await?;
        load_offer(&client, instance.user_id(), instance.id(), false, now_ms()).await
    };
    Ok(match offer {
        Ok(_) if cannot_start(state, engine, instance).await? => answer(409, text::BACKUPS_NO_ROOM),
        Ok(offer) => {
            let months = num_of(&offer.row, "billingMonths") as i64;
            (
                200,
                json!({ "quote": {
                    "monthlyPrice": num(offer.monthly),
                    "amount": num(offer.amount),
                    "remainingFraction": num(offer.fraction),
                    "billingMonths": months,
                    "renewsAt": offer.row.get("renewsAt"),
                    "nextRenewalBackupAmount": num(renewal_price(true, num_of(&offer.row, "price"), months)),
                } }),
            )
        }
        Err(e) => (409, json!({ "error": public_refusal(&e.message) })),
    })
}

/// The texts of this page; anything else stays in the logs.
fn public_refusal(message: &str) -> &str {
    const ALLOWED: [&str; 5] =
        ["Instance not found", "Insufficient credit balance", text::BACKUPS_NOT_AVAILABLE, text::BACKUPS_NEED_RENEWAL, text::BACKUPS_ALREADY_ON];
    if ALLOWED.contains(&message) {
        return message;
    }
    tracing::error!("Backup option refused: {message}");
    text::BACKUPS_NOT_CHANGED
}

/// `{ idempotencyKey }`: pays for the rest of the period and turns backups on.
pub async fn turn_on_action(state: &AppState, engine: &dyn Engine, instance: &Owned, raw: &Value) -> Result<ActionResult> {
    let (user_id, instance_id) = (instance.user_id(), instance.id());
    let key = str_of(raw, "idempotencyKey");
    if !(16..=200).contains(&crate::zod::len16(key)) {
        return Ok(answer(400, text::BACKUPS_NOT_CHANGED));
    }
    // Nothing is paid for backups that could not be made.
    if cannot_start(state, engine, instance).await? {
        return Ok(answer(409, text::BACKUPS_NO_ROOM));
    }
    match turn_on(state, user_id, instance_id, key).await {
        Ok(amount) => Ok((200, json!({ "ok": true, "amount": num(amount) }))),
        Err(e) => {
            let body = purchase_refusal(public_refusal(&e.message), "https://dash.kmerhosting.com/?view=credit");
            Ok((409, with_shortfall(state, user_id, &e, body).await))
        }
    }
}

/// Returns what was paid. Payment, documents and option are saved together or not at all, so there
/// is never anything to give back.
async fn turn_on(state: &AppState, user_id: &str, instance_id: &str, key: &str) -> Result<f64> {
    let client = state.db.connect_client().await?;
    client.begin().await?;
    match turn_on_step(state, &client, user_id, instance_id, key).await {
        Ok(amount) => {
            client.commit().await?;
            Ok(amount)
        }
        Err(e) => {
            client.rollback().await;
            if e.message == "INSUFFICIENT_CREDIT" {
                return Err(Error { message: "Insufficient credit balance".into(), ..e });
            }
            Err(e)
        }
    }
}

async fn turn_on_step(state: &AppState, client: &Db, user_id: &str, instance_id: &str, key: &str) -> Result<f64> {
    let now = now_ms();
    // The lock on the server comes first: a second request waits here, then finds the payment.
    let offer = load_offer(client, user_id, instance_id, true, now).await;
    let replay = client.query("select amount from public.yts_backup_purchases where user_id=$1 and idempotency_key=$2", params![user_id, key]).await?;
    if let Some(paid) = replay.first() {
        return Ok(num_of(paid, "amount"));
    }
    let offer = offer?;
    if offer.status == "active" {
        return Err(Error::msg(text::BACKUPS_ALREADY_ON));
    }
    let row = &offer.row;
    let order_id = row.get("orderId").and_then(Value::as_str);
    client
        .query(
            "insert into public.yts_backup_services as s (instance_id,user_id,lxd_name,host_id,status,started_at)
       values ($1,$2,$3,$4,'active',$5)
       on conflict (instance_id) do update set status='active',lxd_name=excluded.lxd_name,host_id=excluded.host_id,
         started_at=case when s.status='ending' then s.started_at else excluded.started_at end,
         ends_at=null,purge_at=null,purged_at=null,next_attempt_at=null,missing_reported_at=null,updated_at=now()",
            params![instance_id, user_id, str_of(row, "lxdName"), str_of(row, "hostId"), iso_ms(now)],
        )
        .await?;
    client.query("update public.yts_instances set backup_renewal=true,updated_at=now() where id=$1", params![instance_id]).await?;
    if !offer.paid {
        let purchase = client
            .query(
                "insert into public.yts_backup_purchases
          (user_id,instance_id,monthly_price,amount,remaining_fraction,period_ends_at,idempotency_key)
         values ($1,$2,$3,$4,$5,$6,$7) returning id",
                params![user_id, instance_id, offer.monthly, offer.amount, offer.fraction, str_of(row, "renewsAt"), key],
            )
            .await?;
        let purchase_id = purchase.first().map(|r| str_of(r, "id").to_string()).unwrap_or_default();
        add_ledger_entry(
            state,
            Some(client),
            &LedgerInput {
                user_id: user_id.into(),
                order_id: order_id.map(str::to_string),
                // The kinds of the ledger are a fixed list in the database; the text says what it is.
                kind: "adjustment".into(),
                description: PURCHASE_TEXT.into(),
                amount: -offer.amount,
                idempotency_key: Some(format!("server-backups:{key}")),
                ..Default::default()
            },
        )
        .await?;
        create_paid_documents(
            client,
            PaidDocuments {
                user_id,
                order_id,
                plan_change_id: None,
                amount: offer.amount,
                description: format!("{PURCHASE_TEXT} - {}", str_of(row, "planName")),
                key: format!("server-backups:{purchase_id}"),
                metadata: json!({ "instanceId": instance_id, "backups": true, "backupMonthlyPrice": num(offer.monthly), "periodEndsAt": row.get("renewsAt") }),
            },
        )
        .await?;
    }
    insert_event(
        client,
        Event {
            user_id,
            order_id,
            instance_id,
            level: "info",
            message: "Backups turned on".into(),
            key: None,
            metadata: json!({ "amount": num(offer.amount) }),
            email: None,
        },
    )
    .await?;
    Ok(offer.amount)
}

/// Turns backups off at the end of the paid period. Allowed whatever the state of the billing.
pub async fn turn_off_action(state: &AppState, instance: &Owned) -> Result<ActionResult> {
    let client = state.db.connect_client().await?;
    client.begin().await?;
    match turn_off_step(&client, instance).await {
        Ok(ends_at) => {
            client.commit().await?;
            Ok(ends_at.map_or_else(|| answer(409, text::BACKUPS_OFF), |at| (200, json!({ "ok": true, "endsAt": at }))))
        }
        Err(e) => {
            client.rollback().await;
            Err(e)
        }
    }
}

async fn turn_off_step(client: &Db, instance: &Owned) -> Result<Option<Value>> {
    // The renewal of this server locks the same row: it is charged before or after, never between.
    client.query("select id from public.yts_instances where id=$1 for update", params![instance.id()]).await?;
    let ending = client
        .query(
            r#"update public.yts_backup_services s set status='ending',ends_at=i.renews_at,updated_at=now()
         from public.yts_instances i where s.instance_id=$1 and i.id=s.instance_id and s.status='active' returning s.ends_at as "endsAt""#,
            params![instance.id()],
        )
        .await?;
    let Some(ends_at) = ending.first().and_then(|r| r.get("endsAt")).cloned() else { return Ok(None) };
    client.query("update public.yts_instances set backup_renewal=false,updated_at=now() where id=$1", params![instance.id()]).await?;
    insert_event(
        client,
        Event {
            user_id: instance.user_id(),
            order_id: instance.order_id(),
            instance_id: instance.id(),
            level: "info",
            message: "Backups turned off".into(),
            key: None,
            metadata: json!({ "endsAt": ends_at }),
            email: None,
        },
    )
    .await?;
    Ok(Some(ends_at))
}

// ---------------------------------------------------------------------------------------------
// What the page shows, "Back up now" and restore

fn answer(status: u16, error: &str) -> ActionResult {
    (status, json!({ "error": error }))
}

fn billing_blocked(instance: &Owned) -> bool {
    matches!(instance.billing_status(), "suspended" | "cancelled")
}

async fn service_of(db: &Database, instance_id: &str) -> Result<Option<Value>> {
    let sql = r#"select status,ends_at as "endsAt",purge_at as "purgeAt",last_backup_at as "lastBackupAt",
       case when purged_at is null then backups else '[]'::jsonb end as backups
     from public.yts_backup_services where instance_id=$1"#;
    Ok(db.query(sql, params![instance_id]).await?.into_first())
}

/// When a new manual backup may start: 24 hours after the last one that did not fail.
async fn next_manual_at(db: &Database, instance_id: &str, now: i64) -> Result<Option<i64>> {
    let sql = "select max(created_at) as at from public.yts_backup_runs where instance_id=$1 and kind='manual' and status<>'failed'";
    let last = db.query(sql, params![instance_id]).await?;
    let next = last.first().and_then(|r| ms_of(str_of(r, "at"))).map(|at| at + DAY_MS);
    Ok(next.filter(|at| *at > now))
}

/// None when the option does not exist for this server and it never had backups.
pub async fn overview(state: &AppState, instance: &Owned) -> Result<Option<Value>> {
    let now = now_ms();
    let service = service_of(&state.db, instance.id()).await?;
    let refusal = refusal_of(&crate::routes::spread(instance.0.clone(), json!({ "freeServer": instance.v("freeUpgrade") })), now);
    if service.is_none() && refusal == Some(Refusal::Never) {
        return Ok(None);
    }
    let service = service.unwrap_or_else(|| json!({ "status": "off", "backups": [] }));
    let last = state
        .db
        .query(
            r#"select kind,status,error_code as "errorCode" from public.yts_backup_runs
           where instance_id=$1 order by created_at desc limit 1"#,
            params![instance.id()],
        )
        .await?
        .into_first()
        .unwrap_or(Value::Null);
    let problem = (str_of(&last, "status") == "failed").then(|| match (str_of(&last, "kind"), str_of(&last, "errorCode")) {
        ("restore", code) => restore_problem(code),
        (_, "no_space") => text::BACKUP_NO_SPACE,
        _ => text::BACKUP_FAILED,
    });
    let current = matches!(str_of(&last, "status"), "queued" | "running").then(|| json!({ "kind": last.get("kind"), "status": last.get("status") }));
    let status = str_of(&service, "status");
    Ok(Some(json!({
        "status": if status == "ended" { "off" } else { status },
        "blocked": refusal.map(Refusal::text),
        "monthlyPrice": num(monthly_price(instance.n("planPrice"))),
        "endsAt": service.get("endsAt"),
        "purgeAt": service.get("purgeAt"),
        "lastBackupAt": service.get("lastBackupAt"),
        "nextManualAt": next_manual_at(&state.db, instance.id(), now).await?.map(iso_ms),
        "backups": service.get("backups"),
        "current": current,
        "problem": problem,
    })))
}

/// "Back up now": the background work starts it within a minute, or as soon as the host is free.
pub async fn request_backup(state: &AppState, instance: &Owned) -> Result<ActionResult> {
    let now = now_ms();
    if billing_blocked(instance) {
        return Ok(answer(409, text::BACKUPS_NEED_RENEWAL));
    }
    let service = service_of(&state.db, instance.id()).await?.unwrap_or(Value::Null);
    if !matches!(str_of(&service, "status"), "active" | "ending") {
        return Ok(answer(409, text::BACKUPS_OFF));
    }
    if next_manual_at(&state.db, instance.id(), now).await?.is_some() {
        return Ok(answer(409, text::BACKUP_DAILY_LIMIT));
    }
    Ok(match open_run(&state.db, instance.id(), instance.user_id(), "manual", "queued", None, now).await? {
        Some(_) => (202, json!({ "ok": true, "status": "queued" })),
        None => answer(409, text::BACKUP_IN_PROGRESS),
    })
}

/// Writes the start of a backup or a restore; None when another one is open on this server.
async fn open_run(db: &Database, instance_id: &str, user_id: &str, kind: &str, status: &str, backup_id: Option<&str>, now: i64) -> Result<Option<String>> {
    let started = (status == "running").then(|| iso_ms(now));
    let row = db
        .query(
            "insert into public.yts_backup_runs (instance_id,user_id,kind,status,backup_id,created_at,started_at)
       values ($1,$2,$3,$4,$5,$6,$7)
       on conflict (instance_id) where status in ('queued','running') do nothing returning id",
            params![instance_id, user_id, kind, status, backup_id, iso_ms(now), started],
        )
        .await?;
    Ok(row.first().map(|r| str_of(r, "id").to_string()))
}

async fn close_run(db: &Database, id: &str, error: Option<&str>) -> Result<()> {
    db.query(
        "update public.yts_backup_runs set status=$2,error_code=$3,finished_at=now() where id=$1",
        params![id, if error.is_some() { "failed" } else { "completed" }, error],
    )
    .await?;
    Ok(())
}

/// `{ id, hostname }`: puts the files of a backup back in place of the files of the server.
pub async fn start_restore(state: &AppState, engine: Arc<dyn Engine>, instance: Owned, raw: &Value) -> Result<ActionResult> {
    let id = str_of(raw, "id").to_string();
    if str_of(raw, "hostname").trim() != instance.s("hostname") || instance.s("hostname").is_empty() {
        return Ok(answer(400, text::BACKUP_WRONG_HOSTNAME));
    }
    if billing_blocked(&instance) {
        return Ok(answer(409, text::BACKUPS_NEED_RENEWAL));
    }
    let Some(guard) = state.instance_operation(instance.id()) else {
        return Ok(answer(409, "Another action is already in progress"));
    };
    let service = service_of(&state.db, instance.id()).await?.unwrap_or(Value::Null);
    let known = service.get("backups").and_then(Value::as_array).is_some_and(|list| list.iter().any(|b| str_of(b, "id") == id));
    if !is_backup_id(&id) || !known {
        return Ok(answer(404, text::BACKUP_NOT_FOUND));
    }
    let host = instance.host(&state.db).await?;
    let Some(run) = open_run(&state.db, instance.id(), instance.user_id(), "restore", "running", Some(&id), now_ms()).await? else {
        return Ok(answer(409, text::BACKUP_IN_PROGRESS));
    };
    state.db.query("update public.yts_instances set status='deploying',updated_at=now() where id=$1", params![instance.id()]).await?;
    record_instance_event(&state.db, &instance, "warning", "Backup restore started", json!({ "backup": id })).await?;
    let state = state.clone();
    tokio::spawn(async move {
        let _guard = guard;
        let result = engine.call(&host, args!["restore", instance.lxd_name(), &id], LONG_MS).await;
        finish_restore(&state, &*engine, &host, &instance, &run, result.err().as_deref()).await;
    });
    Ok((202, json!({ "ok": true, "status": "deploying" })))
}

/// With these two codes the program refuses before it stops the server: nothing was changed.
fn restore_problem(code: &str) -> &'static str {
    if matches!(code, "busy" | "not_found") { text::RESTORE_NOT_STARTED } else { text::RESTORE_FAILED }
}

async fn finish_restore(state: &AppState, engine: &dyn Engine, host: &Host, instance: &Owned, run: &str, error: Option<&str>) {
    // The program always starts the server again; what the host says now is what is shown.
    let status = engine.status(host, instance.lxd_name()).await.unwrap_or_else(|| instance.status().to_string());
    let saved: Result<()> = async {
        let sql = "update public.yts_instances set status=$1,updated_at=now() where id=$2 and status='deploying'";
        state.db.query(sql, params![&status, instance.id()]).await?;
        close_run(&state.db, run, error).await?;
        match error {
            None => record_instance_event(&state.db, instance, "warning", "Backup restored", json!({ "status": status })).await,
            Some(code) => record_instance_event(&state.db, instance, "error", "Backup restore failed", json!({ "error": code })).await,
        }
    }
    .await;
    if let Err(e) = saved {
        tracing::error!("Restore of {} not recorded: {e}", instance.lxd_name());
    }
    if let Some(code) = error.filter(|code| !matches!(*code, "busy" | "not_found")) {
        let text = format!("The restore of {} did not finish ({code}): check the server", instance.lxd_name());
        ops_alert(state, &format!("backup-restore:{run}"), "Restore a backup", Some(instance.user_id()), code, &text, 1, "failed").await;
    }
}

// ---------------------------------------------------------------------------------------------
// The background work

const EVERY: Duration = Duration::from_secs(30);
/// Backups start from 00:00 to 05:30 UTC, and are tried again until 06:00.
const WINDOW_MS: i64 = 6 * HOUR_MS;
const LAST_START_MS: i64 = WINDOW_MS - 30 * MINUTE_MS;
const MAX_LOAD_PER_CORE: f64 = 3.0;
const RETRY_BUSY_MS: i64 = 10 * MINUTE_MS;
const RETRY_FAILED_MS: i64 = 30 * MINUTE_MS;
const MISSING_AFTER_MS: i64 = 36 * HOUR_MS;
/// After the option or the server ends.
const KEPT_AFTER_END_MS: i64 = 7 * DAY_MS;
const ALERT_ACTION: &str = "Back up a server";
/// The servers whose backups run: not while they are suspended or being changed.
const ELIGIBLE: &str = "i.status in ('running','stopped','frozen') and i.billing_status in ('active','past_due','cancellation_scheduled')";
const RETRY_SQL: &str = "update public.yts_backup_services set next_attempt_at=$2,updated_at=now() where instance_id=$1";

/// When the backup of a server starts, in milliseconds after 00:00 UTC: always the same, spread
/// over the night (FNV-1a of its id).
fn slot_ms(instance_id: &str) -> i64 {
    let hash = instance_id.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    (hash % (LAST_START_MS / 1000) as u64) as i64 * 1000
}

fn auto_due(instance_id: &str, last_auto: Option<i64>, next_attempt: Option<i64>, now: i64) -> bool {
    let time = now.rem_euclid(DAY_MS);
    let today = now - time;
    time >= slot_ms(instance_id) && time < WINDOW_MS && last_auto.is_none_or(|last| last < today) && next_attempt.is_none_or(|at| at <= now)
}

pub fn start_backup_worker(state: &AppState) {
    if !enabled() || crate::config::test_mode() || !state.start_once("server-backups") {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        let engine: Arc<dyn Engine> = Arc::new(HostEngine);
        if let Err(e) = close_interrupted(&state, &engine).await {
            tracing::error!("Interrupted backups not closed: {e}");
        }
        let mut interval = tokio::time::interval(EVERY);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            interval.tick().await;
            if let Err(e) = tick(&state, &engine, now_ms()).await {
                tracing::error!("Backup work failed: {e}");
            }
        }
    });
}

/// The portal was restarted in the middle of a backup or a restore.
pub async fn close_interrupted(state: &AppState, engine: &Arc<dyn Engine>) -> Result<()> {
    let sql = "update public.yts_backup_runs set status='failed',error_code='interrupted',finished_at=now() where status='running' and kind<>'restore'";
    state.db.query(sql, params![]).await?;
    let sql = r#"select id,instance_id as "instanceId",user_id as "userId" from public.yts_backup_runs where status='running' and kind='restore'"#;
    for row in state.db.query(sql, params![]).await?.rows {
        let Some(instance) = get_owned_instance(&state.db, str_of(&row, "userId"), str_of(&row, "instanceId")).await? else {
            close_run(&state.db, str_of(&row, "id"), Some("interrupted")).await?;
            continue;
        };
        let host = instance.host(&state.db).await?;
        let (state, engine) = (state.clone(), engine.clone());
        tokio::spawn(async move {
            let _guard = loop {
                match state.instance_operation(instance.id()) {
                    Some(guard) => break guard,
                    None => tokio::time::sleep(EVERY).await,
                }
            };
            // The host may still be working on it: the server is running again at its end.
            for _ in 0..120 {
                if engine.status(&host, instance.lxd_name()).await.as_deref() == Some("running") {
                    break;
                }
                tokio::time::sleep(EVERY).await;
            }
            finish_restore(&state, &*engine, &host, &instance, str_of(&row, "id"), Some("interrupted")).await;
        });
    }
    Ok(())
}

/// Hosts with a backup under way.
static BUSY_HOSTS: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);

struct HostTurn(String);

impl HostTurn {
    fn take(host_id: &str) -> Option<HostTurn> {
        BUSY_HOSTS.lock().unwrap_or_else(|p| p.into_inner()).insert(host_id.to_string()).then(|| HostTurn(host_id.to_string()))
    }
}

impl Drop for HostTurn {
    fn drop(&mut self) {
        BUSY_HOSTS.lock().unwrap_or_else(|p| p.into_inner()).remove(&self.0);
    }
}

/// One thing to do on a host.
enum Work {
    Purge(Value),
    /// A queued "Back up now", with the id of its run.
    Manual(Value, String),
    Auto(Value),
}

/// Ends what is over, reports what is missing, then gives each free host its next work. Returns the
/// running tasks.
pub async fn tick(state: &AppState, engine: &Arc<dyn Engine>, now: i64) -> Result<Vec<tokio::task::JoinHandle<()>>> {
    end_options(&state.db, now).await?;
    report_missing(state, now).await?;
    let mut tasks = Vec::new();
    for (host_id, work) in next_work(&state.db, now).await? {
        let Some(turn) = HostTurn::take(&host_id) else { continue };
        let host = match hosts::get(&state.db, &host_id).await {
            Ok(host) => host,
            Err(e) => {
                tracing::error!("Backups: {e}");
                continue;
            }
        };
        let (state, engine) = (state.clone(), engine.clone());
        tasks.push(tokio::spawn(async move {
            let _turn = turn;
            if let Err(e) = work_on(&state, &*engine, &host, work, now).await {
                tracing::error!("Backup on {} failed: {e}", host.id);
            }
        }));
    }
    Ok(tasks)
}

async fn end_options(db: &Database, now: i64) -> Result<()> {
    let (now, kept) = (iso_ms(now), iso_ms(now + KEPT_AFTER_END_MS));
    db.query(
        "update public.yts_backup_services set status='ended',purge_at=ends_at + interval '7 days',next_attempt_at=null,updated_at=now()
     where status='ending' and ends_at <= $1::timestamptz",
        params![&now],
    )
    .await?;
    // The server is gone: its backups stay 7 days more.
    db.query(
        "update public.yts_backup_services s set status='ended',ends_at=$1::timestamptz,purge_at=$2::timestamptz,next_attempt_at=null,updated_at=now()
     where s.status<>'ended' and not exists (select 1 from public.yts_instances i where i.id=s.instance_id and i.status<>'deleted')",
        params![&now, &kept],
    )
    .await?;
    db.query(
        "update public.yts_backup_runs r set status='failed',error_code='ended',finished_at=now()
     from public.yts_backup_services s where s.instance_id=r.instance_id and s.status='ended' and r.status='queued'",
        params![],
    )
    .await?;
    Ok(())
}

async fn report_missing(state: &AppState, now: i64) -> Result<()> {
    let late = state
        .db
        .query(
            &format!(
                r#"update public.yts_backup_services s set missing_reported_at=$1::timestamptz from public.yts_instances i
         where i.id=s.instance_id and s.status in ('active','ending') and s.missing_reported_at is null and {ELIGIBLE}
           and greatest(s.started_at,s.last_backup_at) < $2::timestamptz
         returning s.lxd_name as "lxdName",s.user_id as "userId",s.last_backup_at as "lastBackupAt",
           (select r.error_code from public.yts_backup_runs r where r.instance_id=s.instance_id and r.status='failed' order by r.created_at desc limit 1) as "errorCode""#
            ),
            params![iso_ms(now), iso_ms(now - MISSING_AFTER_MS)],
        )
        .await?;
    for row in &late.rows {
        let name = str_of(row, "lxdName");
        let last = row.get("lastBackupAt").and_then(Value::as_str).unwrap_or("never");
        let code = row.get("errorCode").and_then(Value::as_str).unwrap_or("none");
        let text = format!("No backup of {name} for more than 36 hours. Last backup: {last}. Last problem: {code}");
        ops_alert(state, &format!("backup:{name}"), ALERT_ACTION, Some(str_of(row, "userId")), "backup_missing", &text, 1, "failed").await;
    }
    Ok(())
}

/// The next work of each host: deletions that are due, then "Back up now", then tonight's backups.
async fn next_work(db: &Database, now: i64) -> Result<BTreeMap<String, Vec<Work>>> {
    let mut all: BTreeMap<String, Vec<Work>> = BTreeMap::new();
    let purges = db
        .query(
            r#"select instance_id as "instanceId",lxd_name as "lxdName",host_id as "hostId" from public.yts_backup_services
         where status='ended' and purged_at is null and purge_at <= $1::timestamptz and (next_attempt_at is null or next_attempt_at <= $1::timestamptz)
         order by purge_at limit 50"#,
            params![iso_ms(now)],
        )
        .await?;
    for row in purges.rows {
        all.entry(str_of(&row, "hostId").to_string()).or_default().push(Work::Purge(row));
    }
    let services = db
        .query(
            &format!(
                r#"select s.instance_id as "instanceId",s.user_id as "userId",s.lxd_name as "lxdName",{INSTANCE_HOST_SQL} as "hostId",
              s.next_attempt_at as "nextAttemptAt",s.missing_reported_at as "missingReportedAt",r.id as "runId",r.started_at as "triedAt",
              (select max(a.created_at) from public.yts_backup_runs a where a.instance_id=s.instance_id and a.kind='auto' and a.status='completed') as "lastAutoAt"
         from public.yts_backup_services s
         join public.yts_instances i on i.id=s.instance_id
         left join public.yts_orders o on o.id=i.order_id
         left join public.yts_backup_runs r on r.instance_id=s.instance_id and r.status='queued'
         where s.status in ('active','ending') and {ELIGIBLE}"#
            ),
            params![],
        )
        .await?;
    let at = |row: &Value, key: &str| ms_of(str_of(row, key));
    let mut autos = Vec::new();
    for row in services.rows {
        let host = str_of(&row, "hostId").to_string();
        if let Some(run) = row.get("runId").and_then(Value::as_str).map(str::to_string) {
            if at(&row, "triedAt").is_none_or(|tried| tried + RETRY_BUSY_MS <= now) {
                all.entry(host).or_default().push(Work::Manual(row, run));
            }
        } else if auto_due(str_of(&row, "instanceId"), at(&row, "lastAutoAt"), at(&row, "nextAttemptAt"), now) {
            autos.push((slot_ms(str_of(&row, "instanceId")), host, row));
        }
    }
    autos.sort_by_key(|(slot, ..)| *slot);
    for (_, host, row) in autos {
        all.entry(host).or_default().push(Work::Auto(row));
    }
    Ok(all)
}

/// Does the first work of the list that can be done now; the next pass does the following one.
async fn work_on(state: &AppState, engine: &dyn Engine, host: &HostRef, work: Vec<Work>, now: i64) -> Result<()> {
    if engine.load(host).await.is_none_or(|load| load > MAX_LOAD_PER_CORE) {
        tracing::info!("Backups wait: {} is busy or does not answer", host.id);
        return Ok(());
    }
    for item in work {
        match item {
            Work::Purge(row) => return purge(state, engine, host, &row, now).await,
            Work::Manual(row, run) => {
                let Some(_guard) = state.instance_operation(str_of(&row, "instanceId")) else { continue };
                let sql = "update public.yts_backup_runs set status='running',started_at=$2 where id=$1 and status='queued' returning id";
                if state.db.query(sql, params![&run, iso_ms(now)]).await?.first().is_some() {
                    return back_up(state, engine, host, &row, &run, true, now).await;
                }
            }
            Work::Auto(row) => {
                let id = str_of(&row, "instanceId");
                let Some(_guard) = state.instance_operation(id) else { continue };
                if let Some(run) = open_run(&state.db, id, str_of(&row, "userId"), "auto", "running", None, now).await? {
                    return back_up(state, engine, host, &row, &run, false, now).await;
                }
            }
        }
    }
    Ok(())
}

async fn back_up(state: &AppState, engine: &dyn Engine, host: &Host, row: &Value, run: &str, manual: bool, now: i64) -> Result<()> {
    let (db, id, name) = (&state.db, str_of(row, "instanceId"), str_of(row, "lxdName"));
    let started = Instant::now();
    let result = engine.call(host, args!["run", name], LONG_MS).await;
    let finished = now + started.elapsed().as_millis() as i64;
    let made = match result {
        Ok(made) => made,
        // Something else uses the store: not a failure, the same backup is tried again a bit later.
        Err(code) if code == "busy" => {
            if manual {
                db.query("update public.yts_backup_runs set status='queued' where id=$1", params![run]).await?;
            } else {
                db.query("delete from public.yts_backup_runs where id=$1", params![run]).await?;
                db.query(RETRY_SQL, params![id, iso_ms(finished + RETRY_BUSY_MS)]).await?;
            }
            return Ok(());
        }
        Err(code) => {
            close_run(db, run, Some(&code)).await?;
            db.query(RETRY_SQL, params![id, iso_ms(finished + RETRY_FAILED_MS)]).await?;
            return Ok(());
        }
    };
    let list = engine.call(host, args!["list", name], SHORT_MS).await.ok().map(|answer| P::json(&Value::Array(listed(&answer))));
    let size = |key: &str| made.get(key).and_then(Value::as_i64).unwrap_or(0);
    db.query(
        "update public.yts_backup_runs set status='completed',backup_id=$2,bytes=$3,added_bytes=$4,finished_at=$5 where id=$1",
        params![run, str_of(&made, "id"), size("bytes"), size("added"), iso_ms(finished)],
    )
    .await?;
    // Without the list (the host stopped answering) the new backup is added to the known ones.
    let added = P::json(&json!([{ "id": made.get("id"), "time": made.get("time"), "bytes": made.get("bytes") }]));
    db.query(
        "update public.yts_backup_services set last_backup_at=$2,next_attempt_at=null,missing_reported_at=null,
       backups=coalesce($3::jsonb,$4::jsonb || backups),updated_at=now() where instance_id=$1",
        params![id, iso_ms(finished), list.unwrap_or(P::Null), added],
    )
    .await?;
    if row.get("missingReportedAt").is_some_and(truthy) {
        let text = format!("{name} has a new backup");
        ops_alert(state, &format!("backup:{name}"), ALERT_ACTION, Some(str_of(row, "userId")), "backup_missing", &text, 1, "recovered").await;
    }
    Ok(())
}

async fn purge(state: &AppState, engine: &dyn Engine, host: &Host, row: &Value, now: i64) -> Result<()> {
    let (id, name) = (str_of(row, "instanceId"), str_of(row, "lxdName"));
    // Turned on again a moment ago: its backups stay. A failed deletion is tried again in an hour.
    let sql = "update public.yts_backup_services set next_attempt_at=$2 where instance_id=$1 and status='ended' and purged_at is null returning instance_id";
    if state.db.query(sql, params![id, iso_ms(now + HOUR_MS)]).await?.first().is_none() {
        return Ok(());
    }
    if let Err(code) = engine.call(host, args!["purge", name], SHORT_MS).await {
        tracing::error!("The backups of {name} could not be deleted: {code}");
        return Ok(());
    }
    let sql = "update public.yts_backup_services set backups='[]'::jsonb,updated_at=now(),
       purged_at=case when status='ended' then $2::timestamptz end where instance_id=$1";
    state.db.query(sql, params![id, iso_ms(now)]).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::billing_total;
    use crate::storage_addons::storage_addon_period_price;

    fn at(iso: &str) -> i64 {
        ms_of(iso).unwrap()
    }

    #[test]
    fn a_fifth_of_the_plan_and_at_least_a_dollar() {
        // The same cases as web/tests/backup-price.test.ts and the tests of the database.
        for (plan, price) in [(0.99, 1.0), (1.99, 1.0), (5.0, 1.0), (5.01, 1.0), (5.99, 1.2), (6.49, 1.3), (12.99, 2.6), (39.99, 8.0)] {
            assert_eq!(monthly_price(plan), price, "{plan}");
        }
        assert_eq!(renewal_price(true, 12.99, 12), 31.2);
        assert_eq!(renewal_price(true, 1.99, 3), 3.0);
        assert_eq!(renewal_price(false, 12.99, 12), 0.0);
    }

    #[test]
    fn a_renewal_without_the_option_costs_what_it_did() {
        for months in [1, 3, 6, 12] {
            for managed in [false, true] {
                for blocks in [0, 3] {
                    let base = billing_total(5.99, months, managed) + storage_addon_period_price(blocks, months).unwrap();
                    assert_eq!(round_money(base + renewal_price(false, 5.99, months)), round_money(base));
                    // The plan only: the same supplement with management and extra storage.
                    assert_eq!(round_money(base + renewal_price(true, 5.99, months)), round_money(base + 1.2 * months as f64));
                }
            }
        }
    }

    #[test]
    fn the_rest_of_the_period() {
        let (start, end) = (at("2027-01-01T00:00:00Z"), at("2027-02-01T00:00:00Z"));
        assert_eq!(prorated_price(12.99, start, end, start), (2.6, 1.0));
        assert_eq!(prorated_price(12.99, start, end, (start + end) / 2), (1.3, 0.5));
        assert_eq!(prorated_price(1.99, start, end, end - 1000).0, 0.01);
        // A year paid, then monthly chosen for the next renewals: still a part of a year.
        assert_eq!(prorated_price(12.99, start, at("2028-01-01T00:00:00Z"), start).0, 31.2);
        for (to, months) in [("2027-01-29", 1), ("2027-04-01", 3), ("2027-07-01", 6), ("2028-01-01", 12)] {
            assert_eq!(months_of_period(start, at(&format!("{to}T00:00:00Z"))), months, "{to}");
        }
    }

    #[test]
    fn who_can_have_backups() {
        let now = at("2027-01-10T00:00:00Z");
        let with = |key: &str, value: Value| {
            let mut row = json!({ "planCode": "t2g", "poolId": null, "freeServer": false, "billingStatus": "active", "autoRenew": true, "renewsAt": "2027-02-01T00:00:00.000Z" });
            row[key] = value;
            refusal_of(&row, now)
        };
        assert_eq!(with("planCode", json!("t1g")), None);
        for (key, value) in [("planCode", "free"), ("planCode", "db-1"), ("poolId", "x"), ("freeServer", "true")] {
            assert_eq!(with(key, json!(value)), Some(Refusal::Never), "{key}");
        }
        for (key, value) in
            [("billingStatus", "past_due"), ("billingStatus", "cancellation_scheduled"), ("autoRenew", ""), ("renewsAt", "2027-01-09T00:00:00.000Z")]
        {
            assert_eq!(with(key, json!(value)), Some(Refusal::Now(text::BACKUPS_NEED_RENEWAL)), "{key}");
        }
    }

    #[test]
    fn once_a_night_at_its_own_time() {
        let day = at("2027-01-10T00:00:00Z");
        let id = "33333333-3333-4333-8333-333333333333";
        let slot = slot_ms(id);
        assert!(!auto_due(id, None, None, day + slot - 1));
        assert!(auto_due(id, None, None, day + slot));
        assert!(auto_due(id, Some(day - HOUR_MS), None, day + slot), "last night");
        assert!(!auto_due(id, Some(day + slot), None, day + slot + MINUTE_MS), "already done");
        assert!(!auto_due(id, None, Some(day + slot + 1), day + slot), "tried a moment ago");
        assert!(auto_due(id, None, None, day + WINDOW_MS - 1));
        assert!(!auto_due(id, None, None, day + WINDOW_MS), "the night is over");
        // Spread over the whole night.
        let slots: Vec<i64> = (0..600).map(|n| slot_ms(&format!("33333333-3333-4333-8333-{n:012}"))).collect();
        assert!(slots.iter().all(|s| (0..LAST_START_MS).contains(s)));
        for hour in 0..5 {
            let count = slots.iter().filter(|s| **s / HOUR_MS == hour).count();
            assert!((50..180).contains(&count), "hour {hour}: {count}");
        }
    }

    #[test]
    fn answers_of_the_program() {
        assert_eq!(parse_answer("{\"ok\":true,\"id\":\"ab\"}\n").unwrap()["id"], "ab");
        assert_eq!(parse_answer("note\n{\"ok\":false,\"error\":\"busy\"}\n\n"), Err("busy".into()));
        for text in ["", "{\"ok\":false,\"error\":\"/var/x: denied\"}", "{\"ok\":false}", "Killed", "{\"id\":\"ab\"}"] {
            assert_eq!(parse_answer(text), Err("failed".into()), "{text}");
        }
        assert_eq!(parse_load("6.00 1.0 1.0 2/345 6789\n4\n"), Some(1.5));
        assert_eq!(parse_load("x\n"), None);
    }

    #[test]
    fn a_host_does_one_backup_at_a_time() {
        let turn = HostTurn::take("test-host");
        assert!(turn.is_some() && HostTurn::take("test-host").is_none() && HostTurn::take("other-host").is_some());
        drop(turn);
        assert!(HostTurn::take("test-host").is_some());
    }

    #[test]
    fn off_without_the_setting() {
        assert!(!enabled());
    }
}
