//! A Free VPS nobody uses against a real PostgreSQL: who is warned, who is stopped, from when the 30
//! days count, and what a new start gives back. Makes its own database next to `TEST_DATABASE_URL`:
//! `cargo test --test free_vps_unused -- --ignored`.

use lxc_hosting::config::Config;
use lxc_hosting::free_usage::{due_stops, due_warnings, mark_stopped, renew_use, save_sign_in, warn};
use lxc_hosting::params;
use lxc_hosting::state::AppState;
use lxc_hosting::util::{now_ms, str_of};
use serde_json::Value;

const SCHEMA: &str = "
create table public.yts_plans (code text primary key, name text);
create table public.yts_orders (id uuid primary key, host_id text);
create table public.yts_instances (id uuid primary key default gen_random_uuid(), user_id uuid default gen_random_uuid(), order_id uuid, host_id text,
  pool_id uuid, lxd_name text, hostname text unique, plan_code text not null default 'free', status text not null, billing_status text not null default 'active',
  last_used_at timestamptz not null, suspended_at timestamptz, delete_at timestamptz, grace_ends_at timestamptz, next_renewal_attempt_at timestamptz,
  billing_cycle_started_at timestamptz default now(), renews_at timestamptz default now() + interval '10 days', updated_at timestamptz);
create table public.yts_events (id bigserial primary key, user_id uuid, order_id uuid, instance_id uuid, level text, message text, metadata jsonb,
  event_key text, created_at timestamptz not null default now());
create unique index yts_events_key on public.yts_events(event_key) where event_key is not null;
create table public.yts_email_outbox (user_id uuid, instance_id uuid, event_key text unique, template text, subject text, payload jsonb);
insert into public.yts_plans values ('free','Free VPS'),('t1g','Tiny 1G');
insert into public.yts_instances (hostname,status,last_used_at) values
  ('used','running',now() - interval '4 days'),
  ('day5','running',now() - interval '5 days 1 hour'),
  ('day20','running',now() - interval '20 days'),
  ('off20','stopped',now() - interval '19 days'),
  ('off40','stopped',now() - interval '40 days'),
  ('off6','stopped',now() - interval '6 days');
insert into public.yts_instances (hostname,status,last_used_at,plan_code) values ('paid','running',now() - interval '90 days','t1g');
";

fn names(rows: &[Value]) -> Vec<&str> {
    rows.iter().map(|row| str_of(row, "hostname")).collect()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs TEST_DATABASE_URL"]
async fn unused_servers_are_warned_stopped_and_started_again() {
    let url = std::env::var("TEST_DATABASE_URL").expect("TEST_DATABASE_URL");
    let admin = AppState::new(Config { database_url: Some(url.clone()), ..Config::for_tests() });
    admin.db.query("drop database if exists free_unused_test with (force)", params![]).await.unwrap();
    admin.db.query("create database free_unused_test", params![]).await.unwrap();
    let url = format!("{}/free_unused_test", url.rsplit_once('/').unwrap().0);
    let state = AppState::new(Config { database_url: Some(url), ..Config::for_tests() });
    state.db.connect_client().await.unwrap().execute(SCHEMA).await.unwrap();
    let db = &state.db;
    let one = async |sql: &str| db.query(sql, params![]).await.unwrap().into_first().unwrap_or(Value::Null);

    // The longest unused first, and never more than asked. A running server is not stopped before its warning.
    assert_eq!(names(&due_stops(db, &[], 5).await.unwrap()), ["off40", "off20"]);
    assert_eq!(names(&due_stops(db, &[], 1).await.unwrap()), ["off40"]);
    let warnings = due_warnings(db, &[], 5).await.unwrap();
    assert_eq!(names(&warnings), ["day20", "day5"]);
    let skip = [str_of(&warnings[0], "id").to_string()];
    assert_eq!(names(&due_warnings(db, &skip, 5).await.unwrap()), ["day5"]);

    // One email each, with 2 days of notice for both.
    for server in warnings.iter().chain(&warnings) {
        warn(&state, server, now_ms()).await.unwrap();
    }
    let mails = "select count(*)::int as n, bool_and((payload->>'inactiveAt')::timestamptz between now() + interval '46 hours' and now() + interval '49 hours') as notice
                   from public.yts_email_outbox where template='free-unused'";
    let sent = one(mails).await;
    assert_eq!((&sent["n"], &sent["notice"]), (&Value::from(2), &Value::from(true)));
    assert!(due_warnings(db, &[], 5).await.unwrap().is_empty());
    assert_eq!(names(&due_stops(db, &[], 5).await.unwrap()), ["off40", "off20"], "the date of the email has not passed");

    // Two days later.
    one("update public.yts_events set metadata=metadata || jsonb_build_object('inactiveAt', now() - interval '1 minute')").await;
    assert_eq!(names(&due_stops(db, &[], 5).await.unwrap()), ["off40", "day20", "off20"], "day5 is not at day 7");

    // An older sign-in changes nothing; a newer one starts the count again, with a new warning later.
    let day20 = str_of(&warnings[0], "id");
    let now = now_ms() / 1000;
    assert!(!save_sign_in(db, day20, now - 30 * 86_400).await.unwrap());
    assert!(save_sign_in(db, day20, now - 6 * 86_400).await.unwrap());
    assert_eq!(names(&due_stops(db, &[], 5).await.unwrap()), ["off40", "off20"]);
    assert_eq!(names(&due_warnings(db, &[], 5).await.unwrap()), ["day20"]);

    // The stop: 30 full days from now, whatever the last use, and one email.
    let off40 = str_of(&one("select id from public.yts_instances where hostname='off40'").await, "id").to_string();
    assert!(mark_stopped(&state, &off40).await.unwrap());
    assert!(!mark_stopped(&state, &off40).await.unwrap(), "once");
    assert!(!mark_stopped(&state, day20).await.unwrap(), "used in the meantime");
    let row = one("select billing_status, delete_at between now() + interval '719 hours' and now() + interval '721 hours' as full_days from public.yts_instances where hostname='off40'").await;
    assert_eq!((&row["billing_status"], &row["full_days"]), (&"suspended".into(), &Value::from(true)));
    assert_eq!(one("select count(*)::int as n from public.yts_email_outbox where template='free-inactive'").await["n"], 1);
    assert_eq!(names(&due_stops(db, &[], 5).await.unwrap()), ["off20"]);

    // A new start: active, used now, no deletion date. Not once the deletion is due, nor for a paid server.
    assert!(renew_use(db, &off40).await.unwrap().is_some_and(|end| end.is_string()));
    let row = one(
        "select billing_status, delete_at, suspended_at, last_used_at > now() - interval '1 minute' as fresh from public.yts_instances where hostname='off40'",
    )
    .await;
    assert_eq!(
        (&row["billing_status"], &row["delete_at"], &row["suspended_at"], &row["fresh"]),
        (&"active".into(), &Value::Null, &Value::Null, &Value::from(true))
    );
    one("update public.yts_instances set billing_status='suspended', delete_at=now() where hostname='off40'").await;
    assert_eq!(renew_use(db, &off40).await.unwrap(), None);
    let paid = one("select id from public.yts_instances where hostname='paid'").await;
    assert_eq!(renew_use(db, str_of(&paid, "id")).await.unwrap(), None);
}
