//! Paid backups against a real PostgreSQL, with a stand-in for the central balance and for the
//! program of the host: what is charged now and at the renewals, the nightly work, restore, and
//! the end. Makes its own database next to `TEST_DATABASE_URL`:
//! `cargo test --test server_backups -- --ignored`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::{Json, Router, routing::post};
use lxc_hosting::config::Config;
use lxc_hosting::db::Database;
use lxc_hosting::hosts::Host;
use lxc_hosting::instance_access::{Owned, get_owned_instance};
use lxc_hosting::params;
use lxc_hosting::server_backups::{self as backups, Engine, Reply};
use lxc_hosting::state::AppState;
use lxc_hosting::subscriptions::process_billing_cycle;
use lxc_hosting::util::{now_ms, num_of, str_of};
use serde_json::{Value, json};

const USER: &str = "11111111-1111-4111-8111-111111111111";
const PLAIN: &str = "22222222-2222-4222-8222-222222222222";
const SERVER: &str = "33333333-3333-4333-8333-333333333333";
const FREE: &str = "44444444-4444-4444-8444-444444444444";
const GRANT: &str = "55555555-5555-4555-8555-555555555555";
const DAY: i64 = 86_400_000;
const ID: &str = "0123456789abcdef";

// The backup tables are those of kmerhosting-supabase (migration lxc_backups).
const SCHEMA: &str = "
create table public.yts_plans (code text primary key, name text, price numeric, vcpu int, ram_mb int, disk_gb int, snapshots int, traffic_tb numeric, traffic_quota_gb int);
create table public.yts_hosts (id text primary key, name text, public_ipv4 inet, enabled boolean default true, ssh_port_start int, public_ipv6 text, free_domain text, ssh_target text,
  nginx_sites_dir text, is_default boolean default true, status text default 'recommended', sort_order int default 1);
create table public.yts_users (id uuid primary key, email text, full_name text, country text, credit_balance numeric, updated_at timestamptz);
create table public.yts_billing_profiles (user_id uuid, full_name text, address_line1 text, address_line2 text, city text, postal_code text, country text);
create table public.yts_orders (id uuid primary key, host_id text, free_grant boolean, vcpu int, ram_mb int, disk_gb int, status text, provisioning_error text, compensated_at timestamptz);
create table public.reseller_pools (id uuid primary key, status text);
create table public.yts_allocations (instance_id uuid, order_id uuid, private_ipv4 inet, status text);
create table public.yts_instances (id uuid primary key, user_id uuid, order_id uuid, host_id text default 'h1', pool_id uuid, lxd_name text, hostname text, ssh_host text, ssh_port int,
  ipv4 text, ipv6 text, region text, distribution text, plan_code text, status text default 'running', billing_status text default 'active', auto_renew boolean default true, managed boolean default false,
  billing_months int default 1, storage_addon_blocks int default 0, billing_cycle_started_at timestamptz, renews_at timestamptz, cancel_at timestamptz, cancellation_requested_at timestamptz,
  grace_ends_at timestamptz, suspended_at timestamptz, delete_at timestamptz, renewal_attempts int default 0, last_renewal_attempt_at timestamptz, next_renewal_attempt_at timestamptz,
  traffic_status text, last_used_at timestamptz, created_at timestamptz default now(), updated_at timestamptz, backup_renewal boolean not null default false);
create table public.yts_events (id bigserial primary key, user_id uuid, order_id uuid, instance_id uuid, level text, message text, metadata jsonb, event_key text, created_at timestamptz default now());
create unique index on public.yts_events(event_key) where event_key is not null;
create table public.yts_email_outbox (user_id uuid, instance_id uuid, event_key text unique, template text, subject text, payload jsonb);
create table public.yts_credit_ledger (user_id uuid, order_id uuid, payment_id uuid, type text check (type in ('topup','server_purchase','renewal','upgrade','storage_addon','adjustment','refund')),
  description text, amount numeric, balance_after numeric, idempotency_key text unique);
create table public.yts_billing_documents (user_id uuid, order_id uuid, plan_change_id uuid, kind text, number text, status text, amount numeric, description text, metadata jsonb, billing_snapshot jsonb, idempotency_key text);
create unique index on public.yts_billing_documents(kind,idempotency_key) where idempotency_key is not null;
create table public.yts_plan_changes (id uuid, status text, paid_at timestamptz);
create table public.yts_storage_addon_changes (id uuid, status text, updated_at timestamptz, created_at timestamptz);
create table public.ops (key text, code text, status text);
create function public.ops_failure_record(text,text,text,uuid,text,text,text,integer,text) returns uuid language sql as
  'insert into public.ops values ($1,$6,$9); select gen_random_uuid()';
create table public.yts_backup_services (instance_id uuid primary key, user_id uuid not null, lxd_name text not null, host_id text not null, status text not null, started_at timestamptz not null,
  ends_at timestamptz, purge_at timestamptz, purged_at timestamptz, last_backup_at timestamptz, next_attempt_at timestamptz, missing_reported_at timestamptz,
  backups jsonb not null default '[]', updated_at timestamptz);
create table public.yts_backup_purchases (id uuid primary key default gen_random_uuid(), user_id uuid, instance_id uuid, monthly_price numeric, amount numeric, remaining_fraction numeric,
  period_ends_at timestamptz, idempotency_key text, unique (user_id,idempotency_key));
create table public.yts_backup_runs (id uuid primary key default gen_random_uuid(), instance_id uuid, user_id uuid, kind text, status text, backup_id text, bytes bigint, added_bytes bigint,
  error_code text, created_at timestamptz default now(), started_at timestamptz, finished_at timestamptz);
create unique index on public.yts_backup_runs (instance_id) where status in ('queued','running');
insert into public.yts_plans (code,name,price) values ('free','Free VPS',0),('t4g','Tiny 4G',5.99);
insert into public.yts_hosts (id,name) values ('h1','Host 1');
insert into public.yts_users (id,email,credit_balance) values ('11111111-1111-4111-8111-111111111111','a@example.com',100);
insert into public.yts_orders (id,free_grant) values ('66666666-6666-4666-8666-666666666666',true);
insert into public.yts_instances (id,user_id,lxd_name,hostname,plan_code,billing_cycle_started_at,renews_at,managed,storage_addon_blocks,order_id) values
  ('22222222-2222-4222-8222-222222222222','11111111-1111-4111-8111-111111111111','aaa111','plain','t4g',now()-interval '15 days',now()+interval '15 days',true,2,null),
  ('33333333-3333-4333-8333-333333333333','11111111-1111-4111-8111-111111111111','bbb222','web','t4g',now()-interval '15 days',now()+interval '15 days',true,2,null),
  ('44444444-4444-4444-8444-444444444444','11111111-1111-4111-8111-111111111111','ccc333','free','free',now()-interval '15 days',now()+interval '15 days',false,0,null),
  ('55555555-5555-4555-8555-555555555555','11111111-1111-4111-8111-111111111111','ddd444','grant','t4g',now()-interval '15 days',now()+interval '15 days',false,0,'66666666-6666-4666-8666-666666666666');
";

/// The central balance: one entry for each key, never below zero.
async fn central_billing(balance: f64) -> String {
    let ledger = Arc::new(Mutex::new((balance * 1e6, HashMap::<String, f64>::new())));
    let handler = move |Json(body): Json<Value>| {
        let ledger = ledger.clone();
        async move {
            let mut ledger = ledger.lock().unwrap();
            let mut applied = false;
            if let Some(amount) = body["amountMicros"].as_f64() {
                let key = body["idempotencyKey"].as_str().unwrap().to_string();
                if !ledger.1.contains_key(&key) {
                    if ledger.0 + amount < 0.0 {
                        return (axum::http::StatusCode::CONFLICT, Json(json!({ "error": { "code": "insufficient_central_credit" } })));
                    }
                    ledger.0 += amount;
                    ledger.1.insert(key, amount);
                    applied = true;
                }
            }
            (axum::http::StatusCode::OK, Json(json!({ "balanceMicros": ledger.0, "applied": applied, "ledgerId": "x" })))
        }
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, Router::new().route("/", post(handler))).await });
    url
}

/// The program of the host: remembers what it was asked and gives the next prepared refusals.
struct FakeHost {
    calls: Mutex<Vec<String>>,
    refusals: Mutex<Vec<&'static str>>,
    load: Mutex<Option<f64>>,
    room: bool,
    /// The program is missing or its store does not answer.
    silent: bool,
}

fn fake_host() -> FakeHost {
    FakeHost { calls: Mutex::default(), refusals: Mutex::default(), load: Mutex::new(Some(1.0)), room: true, silent: false }
}

impl Engine for FakeHost {
    fn call<'a>(&'a self, _: &'a Host, args: Vec<String>, _: u64) -> Reply<'a, Result<Value, String>> {
        Box::pin(async move {
            self.calls.lock().unwrap().push(args.join(" "));
            let entry = json!({ "id": ID, "time": "2027-01-10T01:00:00Z", "bytes": 1000 });
            match args[0].as_str() {
                _ if self.silent => Err("storage_unreachable".to_string()),
                "list" => Ok(json!({ "ok": true, "backups": [entry] })),
                _ if !self.refusals.lock().unwrap().is_empty() => Err(self.refusals.lock().unwrap().remove(0).to_string()),
                "run" => Ok(json!({ "ok": true, "id": ID, "time": "2027-01-10T01:00:00Z", "bytes": 1000, "added": 10 })),
                _ => Ok(json!({ "ok": true })),
            }
        })
    }
    fn load<'a>(&'a self, _: &'a Host) -> Reply<'a, Option<f64>> {
        Box::pin(async move { *self.load.lock().unwrap() })
    }
    fn has_room<'a>(&'a self, _: &'a Database, _: &'a Host, _: &'a Owned) -> Reply<'a, bool> {
        Box::pin(async { self.room })
    }
    fn status<'a>(&'a self, _: &'a Host, _: &'a str) -> Reply<'a, Option<String>> {
        Box::pin(async { Some("running".to_string()) })
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs TEST_DATABASE_URL"]
async fn backups_from_the_payment_to_their_deletion() {
    let url = std::env::var("TEST_DATABASE_URL").expect("TEST_DATABASE_URL");
    // Before anything else runs in this process.
    let billing = central_billing(21.0).await;
    unsafe {
        std::env::set_var("KH_CENTRAL_BILLING_URL", billing);
        std::env::set_var("KH_CENTRAL_BILLING_KEY", "test-key");
    }
    let admin = AppState::new(Config { database_url: Some(url.clone()), ..Config::for_tests() });
    admin.db.query("drop database if exists server_backups_test with (force)", params![]).await.unwrap();
    admin.db.query("create database server_backups_test", params![]).await.unwrap();
    let url = format!("{}/server_backups_test", url.rsplit_once('/').unwrap().0);
    let state = AppState::new(Config { database_url: Some(url), ..Config::for_tests() });
    state.db.connect_client().await.unwrap().execute(SCHEMA).await.unwrap();
    let one = async |sql: &str| state.db.query(sql, params![]).await.unwrap_or_else(|e| panic!("{sql}: {e}")).into_first().unwrap_or(Value::Null);
    let count = async |sql: &str| num_of(&one(&format!("select count(*)::int as n from {sql}")).await, "n");
    let server = async |id: &str| get_owned_instance(&state.db, USER, id).await.unwrap().unwrap();
    let key = |n: u8| json!({ "idempotencyKey": format!("key-{n}-0123456789") });

    let host = fake_host();
    let web = server(SERVER).await;

    // Never for a Free VPS or a server nothing was paid for.
    for id in [FREE, GRANT] {
        assert!(backups::overview(&state, &server(id).await).await.unwrap().is_none());
        let (status, body) = backups::turn_on_action(&state, &host, &server(id).await, &key(1)).await.unwrap();
        assert_eq!((status, str_of(&body, "error")), (409, "Backups are not available for this server."));
    }
    assert_eq!(count("public.yts_credit_ledger").await, 0.0);

    // No room on the host, or its program does not answer: nothing is paid.
    for broken in [FakeHost { room: false, ..fake_host() }, FakeHost { silent: true, ..fake_host() }] {
        for (status, body) in
            [backups::quote_action(&state, &broken, &web).await.unwrap(), backups::turn_on_action(&state, &broken, &web, &key(9)).await.unwrap()]
        {
            assert_eq!(
                (status, str_of(&body, "error")),
                (409, "Backups cannot be turned on right now. You were not charged. Please try again later, or contact support.")
            );
        }
    }
    assert_eq!(count("public.yts_credit_ledger").await + count("public.yts_backup_services").await, 0.0);

    // Half a month of $1.20, paid once whatever the number of clicks.
    let (_, quote) = backups::quote_action(&state, &host, &web).await.unwrap();
    assert_eq!((&quote["quote"]["amount"], &quote["quote"]["nextRenewalBackupAmount"]), (&json!(0.6), &json!(1.2)));
    let (first, second) = (key(1), key(1));
    let (a, b) = tokio::join!(backups::turn_on_action(&state, &host, &web, &first), backups::turn_on_action(&state, &host, &web, &second));
    assert_eq!((a.unwrap(), b.unwrap()), ((200, json!({ "ok": true, "amount": 0.6 })), (200, json!({ "ok": true, "amount": 0.6 }))));
    assert_eq!(backups::turn_on_action(&state, &host, &web, &key(2)).await.unwrap().0, 409);
    assert_eq!(count("public.yts_credit_ledger where amount=-0.6 and idempotency_key='server-backups:key-1-0123456789'").await, 1.0);
    assert_eq!((server(SERVER).await.n("backupMonthlyPrice"), server(PLAIN).await.n("backupMonthlyPrice")), (1.2, 0.0));
    assert_eq!(count("public.yts_billing_documents where amount=0.6").await, 2.0);
    assert_eq!(num_of(&one("select credit_balance from public.yts_users").await, "credit_balance"), 20.4);

    // Turned off: until the end of the period. Turned on again before it: nothing to pay.
    assert_eq!(backups::turn_off_action(&state, &server(SERVER).await).await.unwrap().0, 200);
    assert_eq!(backups::turn_off_action(&state, &server(SERVER).await).await.unwrap().0, 409);
    assert_eq!(one("select backup_renewal as b from public.yts_instances where hostname='web'").await["b"], false);
    assert_eq!(backups::turn_on_action(&state, &host, &web, &key(3)).await.unwrap(), (200, json!({ "ok": true, "amount": 0 })));
    assert_eq!(count("public.yts_credit_ledger").await, 1.0);

    // The renewal: the same servers, one with backups. Plan with management $7.19, storage $2.
    one("update public.yts_instances set billing_cycle_started_at=now()-interval '1 month', renews_at=now()-interval '1 minute' where plan_code='t4g' and order_id is null").await;
    process_billing_cycle(&state, Some(USER), false).await.unwrap();
    let paid = async |id: &str| {
        one(&format!("select amount,description,metadata from public.yts_billing_documents where kind='invoice' and idempotency_key like 'renewal:{id}:%'"))
            .await
    };
    let (plain, with) = (paid(PLAIN).await, paid(SERVER).await);
    assert_eq!((num_of(&plain, "amount"), str_of(&plain, "description")), (9.19, "Tiny 4G Managed LXC 1-month renewal + 60 GB storage"));
    assert!(plain["metadata"].get("backups").is_none());
    assert_eq!((num_of(&with, "amount"), str_of(&with, "description")), (10.39, "Tiny 4G Managed LXC 1-month renewal + 60 GB storage + backups"));
    // 0.82 left: the next renewals are refused, with the amount that includes the backups.
    one("update public.yts_instances set renews_at=now()-interval '1 minute' where hostname='web'").await;
    process_billing_cycle(&state, Some(USER), false).await.unwrap();
    assert_eq!(num_of(&one("select (metadata->>'amountDue')::float8 as due from public.yts_events where message like 'Renewal failed%'").await, "due"), 10.39);
    // And backups cannot be added without the money: nothing is turned on.
    one("update public.yts_instances set billing_cycle_started_at=now(), renews_at=now()+interval '1 month' where hostname='plain'").await;
    let (status, refused) = backups::turn_on_action(&state, &host, &server(PLAIN).await, &key(4)).await.unwrap();
    assert_eq!((status, &refused["needsTopup"], &refused["requiredUsd"]), (409, &json!(true), &json!(1.2)));
    assert_eq!(count("public.yts_backup_services").await, 1.0);
    nights(&state, &one, &count, &server).await;
}

/// The nightly work, "Back up now", restore and the end, on the server that has backups.
async fn nights<O, C, S>(state: &AppState, one: &O, count: &C, server: &S)
where
    O: AsyncFn(&str) -> Value,
    C: AsyncFn(&str) -> f64,
    S: AsyncFn(&str) -> Owned,
{
    let fake = Arc::new(fake_host());
    let engine: Arc<dyn Engine> = fake.clone();
    let pass = async |now: i64| {
        for task in backups::tick(state, &engine, now).await.unwrap() {
            task.await.unwrap();
        }
        std::mem::take(&mut *fake.calls.lock().unwrap())
    };
    // Tomorrow at 05:45 UTC, when every server had its turn.
    let night = now_ms() / DAY * DAY + DAY + DAY / 24 * 5 + DAY / 32;
    let evening = night - DAY / 2;
    assert!(pass(evening).await.is_empty(), "not outside the night");
    *fake.load.lock().unwrap() = Some(3.5);
    assert!(pass(night).await.is_empty(), "the host is busy");
    *fake.load.lock().unwrap() = Some(1.0);
    let guard = state.instance_operation(SERVER);
    assert!(pass(night).await.is_empty(), "something else runs on the server");
    drop(guard);
    fake.refusals.lock().unwrap().push("no_space");
    assert_eq!(pass(night).await, ["run bbb222"]);
    let page = backups::overview(state, &server(SERVER).await).await.unwrap().unwrap();
    assert!(str_of(&page, "problem").contains("low on space"));
    assert!(pass(night).await.is_empty(), "not again at once");
    let later = night + DAY;
    assert_eq!(pass(later).await, ["run bbb222", "list bbb222"]);
    assert!(pass(later).await.is_empty(), "once a night");
    assert_eq!(count("public.yts_backup_runs where kind='auto' and status='completed' and backup_id='0123456789abcdef'").await, 1.0);
    let page = backups::overview(state, &server(SERVER).await).await.unwrap().unwrap();
    assert_eq!((&page["status"], &page["backups"][0]["id"], &page["monthlyPrice"]), (&json!("active"), &json!(ID), &json!(1.2)));

    // Missing for 36 hours: one alert, and its end with the next backup.
    one("delete from public.ops").await;
    let missing = later + DAY * 3 / 2 + 3_600_000;
    pass(missing).await;
    pass(missing + 60_000).await;
    assert_eq!(count("public.ops where code='backup_missing' and status='failed'").await, 1.0);
    assert_eq!(pass(later + 2 * DAY).await.len(), 2);
    assert_eq!(count("public.ops where status='recovered'").await, 1.0);

    // By hand: at any hour, once in 24 hours; a busy store only makes it wait.
    assert_eq!(backups::request_backup(state, &server(SERVER).await).await.unwrap().0, 202);
    assert_eq!(backups::request_backup(state, &server(SERVER).await).await.unwrap().0, 409);
    fake.refusals.lock().unwrap().push("busy");
    assert_eq!(pass(evening).await, ["run bbb222"]);
    assert_eq!(count("public.yts_backup_runs where kind='manual' and status='queued'").await, 1.0);
    assert!(pass(evening + 60_000).await.is_empty());
    assert_eq!(pass(evening + 660_000).await.len(), 2);

    // Restore: the hostname, a known backup, then the server runs again.
    let restore = async |id: &str, hostname: &str| {
        let body = json!({ "id": id, "hostname": hostname });
        backups::start_restore(state, engine.clone(), server(SERVER).await, &body).await.unwrap().0
    };
    assert_eq!(restore(ID, "other").await, 400);
    assert_eq!(restore("ffffffffffffffff", "web").await, 404);
    assert_eq!(restore(ID, "web").await, 202);
    for _ in 0..100 {
        if count("public.yts_events where message='Backup restored'").await == 1.0 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(std::mem::take(&mut *fake.calls.lock().unwrap()), ["restore bbb222 0123456789abcdef"]);
    assert_eq!(one("select status from public.yts_instances where hostname='web'").await["status"], "running");

    // Deleted 7 days after the end of the option, not before.
    backups::turn_off_action(state, &server(SERVER).await).await.unwrap();
    let end = evening - DAY;
    state.db.query("update public.yts_backup_services set ends_at=to_timestamp($1::float8/1000)", params![end]).await.unwrap();
    assert!(pass(evening).await.is_empty());
    assert!(pass(end + 7 * DAY - 1000).await.is_empty());
    assert_eq!(pass(end + 7 * DAY + 1000).await, ["purge bbb222"]);
    assert!(pass(end + 8 * DAY).await.is_empty());
    let page = backups::overview(state, &server(SERVER).await).await.unwrap().unwrap();
    assert_eq!((&page["status"], &page["backups"]), (&json!("off"), &json!([])));

    // A deleted server: the same 7 days, without the option being turned off.
    one("update public.yts_backup_services set status='active',ends_at=null,purge_at=null,purged_at=null,next_attempt_at=null").await;
    one("update public.yts_instances set status='deleted' where hostname='web'").await;
    assert!(pass(evening).await.is_empty());
    assert!(pass(evening + 7 * DAY - 1000).await.is_empty());
    assert_eq!(pass(evening + 7 * DAY + 1000).await, ["purge bbb222"]);
}
