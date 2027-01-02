//! Extra storage ordered with a server, through the whole router, a real PostgreSQL, a stand-in for
//! the central credit and a stand-in for `lxc` whose servers never start: what is charged, stored and
//! written, the disk size given before the first start, one full refund, and the same again after a
//! retry. An order without storage leaves exactly what it left before the option existed.
//! Makes its own database next to `TEST_DATABASE_URL`: `cargo test --test order_storage -- --ignored`.
//! Its own test binary, with one test, because it sets environment variables.

use std::os::unix::fs::PermissionsExt;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Body;
use axum::extract::State;
use axum::http::{Request, StatusCode, header};
use lxc_hosting::app::router;
use lxc_hosting::config::Config;
use lxc_hosting::http::read_json;
use lxc_hosting::jobs::process_provisioning_jobs;
use lxc_hosting::params;
use lxc_hosting::session::create_session_cookie;
use lxc_hosting::state::AppState;
use serde_json::{Value, json};
use tower::ServiceExt;

const USER: &str = "11111111-1111-4111-8111-111111111111";

const SCHEMA: &str = "
create table public.yts_users (id uuid primary key, email text not null, role text not null default 'customer', full_name text, country text,
  credit_balance numeric not null default 0, session_version int not null default 0, email_verified_at timestamptz default now(),
  created_at timestamptz not null default now(), updated_at timestamptz);
create table public.yts_user_id_aliases (legacy_user_id uuid, user_id uuid);
create function public.dashboard_account_is_active(uuid) returns boolean language sql as 'select true';
create table public.yts_billing_profiles (user_id uuid primary key, full_name text, address_line1 text, address_line2 text, city text,
  postal_code text, country text, updated_at timestamptz);
create table public.yts_billing_profile_history (user_id uuid, previous jsonb, current jsonb, source text);
create table public.yts_hosts (id text primary key, name text, public_ipv4 inet, public_ipv6 text, enabled boolean not null default true,
  sort_order int not null default 1, is_default boolean not null default false, status text not null default 'recommended',
  ssh_target text, free_domain text, nginx_sites_dir text, ipv4_prefix text, ipv4_host_start int, ipv4_host_end int,
  ssh_port_start int, ssh_port_end int, location text, max_vcpu int, max_ram_mb int, max_disk_gb int);
create table public.yts_plans (code text primary key, name text, price numeric, active boolean, vcpu int, ram_mb int, disk_gb int,
  lxd_profile text, snapshots int, traffic_quota_gb int, traffic_tb numeric);
create table public.reseller_pools (id uuid primary key, status text);
create table public.yts_allocations (id uuid primary key default gen_random_uuid(), host_id text, order_id uuid, instance_id uuid, plan_code text,
  ssh_port int, private_ipv4 inet, status text not null default 'reserved', reserved_at timestamptz, activated_at timestamptz,
  released_at timestamptz, updated_at timestamptz);
create table public.yts_storage_addon_changes (instance_id uuid, status text, gb_added int);
create table public.yts_billing_documents (id uuid primary key default gen_random_uuid(), user_id uuid, order_id uuid, payment_id uuid, kind text,
  number text, status text, amount numeric, description text, metadata jsonb, billing_snapshot jsonb, idempotency_key text);
create unique index yts_billing_documents_key on public.yts_billing_documents(kind,idempotency_key) where idempotency_key is not null;
create table public.yts_credit_ledger (id bigserial primary key, user_id uuid, order_id uuid, payment_id uuid, type text, description text,
  amount numeric, balance_after numeric, idempotency_key text unique);
create table public.yts_jobs (id uuid primary key default gen_random_uuid(), type text, order_id uuid, idempotency_key text unique,
  status text not null default 'pending', attempts int not null default 0, max_attempts int not null default 1, run_after timestamptz not null default now(),
  locked_at timestamptz, locked_by text, last_error text, completed_at timestamptz, created_at timestamptz not null default now(), updated_at timestamptz);
create table public.yts_orders (id uuid primary key default gen_random_uuid(), user_id uuid, plan_code text, status text, app_slug text, app_domain text,
  region text, distribution text, hostname text, ssh_public_key text, amount numeric, idempotency_key text, payment_mode text, billing_snapshot jsonb,
  host_id text, billing_months int, managed boolean, free_grant boolean, promo_code text, discount_amount numeric, vcpu int, ram_mb int, disk_gb int,
  pool_id uuid, paid_at timestamptz, updated_at timestamptz, created_at timestamptz not null default now(), provisioning_error text,
  compensated_at timestamptz, retry_count int not null default 0);
create table public.yts_instances (id uuid primary key default gen_random_uuid(), user_id uuid, order_id uuid, plan_code text, lxd_name text,
  hostname text, status text, ssh_host text, ssh_port int, region text, distribution text, root_password text, ipv4 text, ipv6 text,
  billing_months smallint, managed boolean, billing_cycle_started_at timestamptz, renews_at timestamptz, auto_renew boolean, pool_id uuid, host_id text,
  storage_addon_blocks int not null default 0, billing_status text not null default 'active', cancellation_requested_at timestamptz,
  cancel_at timestamptz, grace_ends_at timestamptz, suspended_at timestamptz, delete_at timestamptz, renewal_attempts int not null default 0,
  last_used_at timestamptz, traffic_status text, created_at timestamptz not null default now(), updated_at timestamptz);
create table public.yts_events (id bigserial primary key, user_id uuid, order_id uuid, instance_id uuid, level text not null, message text not null,
  metadata jsonb not null default '{}', event_key text unique, created_at timestamptz not null default now());
create table public.lxc_free_vps_requests (order_id uuid, status text);
create table public.redemptions (code text, amount_micros bigint, discount_micros bigint);
create function public.promo_discount_micros_for_order(text, text, bigint, uuid, integer) returns bigint language sql as 'select $3 / 2';
create function public.promo_record_redemption(text, uuid, text, text, bigint, bigint) returns void language sql
  as 'insert into public.redemptions values ($1,$5,$6)';
insert into public.yts_users (id,email) values ('11111111-1111-4111-8111-111111111111','ada@example.com');
insert into public.yts_plans (code,name,price,active,vcpu,ram_mb,disk_gb,lxd_profile) values ('t2g','Tiny 2G',2.99,true,1,2048,30,'LXC 2G');
insert into public.yts_hosts (id,name,public_ipv4,is_default,max_vcpu,max_ram_mb,max_disk_gb,ssh_port_start,ssh_port_end,ipv4_prefix,ipv4_host_start)
  values ('h1','Host 1','192.0.2.10',true,64,65536,200,2202,2210,'10.0.0.',2);
";

/// The migration of the option (kmerhosting-supabase).
const MIGRATION: &str = "alter table public.yts_orders add column if not exists storage_addon_blocks smallint
  check (storage_addon_blocks is null or storage_addon_blocks between 1 and 10)";

/// An `lxc` that remembers the servers it made and refuses to start them.
const LXC: &str = r#"#!/bin/sh
dir=$(dirname "$0")
echo "$*" >> "$dir/log"
case "$1" in
  query) name=${2#/1.0/instances/}; name=${name%%\?*}
    [ -e "$dir/server-$name" ] || { echo "Error: Instance not found" >&2; exit 1; }
    echo '{"status":"Stopped","devices":{},"expanded_devices":{"eth0":{"type":"nic","nictype":"bridged"}}}' ;;
  init) touch "$dir/server-$3" ;;
  delete) rm -f "$dir/server-$2" ;;
  start) echo "Error: no start here" >&2; exit 1 ;;
  list) echo '[]' ;;
esac
"#;

/// The central ledger: one line per key, never below zero.
#[derive(Default)]
struct Central(Mutex<Vec<(String, i64)>>);

impl Central {
    fn balance(&self) -> i64 {
        self.0.lock().unwrap().iter().map(|row| row.1).sum()
    }
    /// The amounts of one order, in the order they were written.
    fn of(&self, order: &str) -> Vec<i64> {
        self.0.lock().unwrap().iter().filter(|row| row.0.contains(order)).map(|row| row.1).collect()
    }
}

async fn central(State(ledger): State<Arc<Central>>, body: String) -> (StatusCode, axum::Json<Value>) {
    let body: Value = serde_json::from_str(&body).unwrap();
    if body["action"] == "balance" {
        return (StatusCode::OK, axum::Json(json!({ "balanceMicros": ledger.balance() })));
    }
    let (key, amount) = (body["idempotencyKey"].as_str().unwrap().to_string(), body["amountMicros"].as_i64().unwrap());
    let known = ledger.0.lock().unwrap().iter().find(|row| row.0 == key).map(|row| row.1);
    if known.is_none() {
        if ledger.balance() + amount < 0 {
            return (StatusCode::PAYMENT_REQUIRED, axum::Json(json!({ "error": { "code": "insufficient_central_credit" } })));
        }
        ledger.0.lock().unwrap().push((key, amount));
    }
    (StatusCode::OK, axum::Json(json!({ "balanceMicros": ledger.balance(), "applied": known.is_none(), "amountMicros": known.unwrap_or(amount) })))
}

struct World {
    state: AppState,
    app: Router,
    cookie: String,
}

impl World {
    async fn one(&self, sql: &str, id: &str) -> Value {
        self.state.db.query(sql, params![id]).await.unwrap().into_first().unwrap_or(Value::Null)
    }

    async fn post(&self, path: &str, body: Value) -> (u16, Value) {
        let request = Request::builder().method("POST").uri(path).header(header::COOKIE, &self.cookie).body(Body::from(body.to_string())).unwrap();
        read_json(self.app.clone().oneshot(request).await.unwrap()).await
    }

    async fn order(&self, hostname: &str, extra: Value) -> (u16, Value) {
        let mut body = json!({
            "plan": "t2g", "region": "FR", "distro": "Debian 12", "hostname": hostname, "billingMonths": 3, "confirmDuplicate": true,
            "idempotencyKey": uuid::Uuid::new_v4().to_string(),
            "billing": { "fullName": "Ada Lovelace", "addressLine1": "1 Road", "city": "Douala", "postalCode": "1", "country": "CM" }
        });
        body.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        self.post("/api/orders", body).await
    }

    async fn documents(&self, order: &str) -> Vec<Value> {
        let sql =
            "select kind,amount::float8 as amount,description,metadata from public.yts_billing_documents where order_id=$1 and kind<>'receipt' order by ctid";
        self.state.db.query(sql, params![order]).await.unwrap().rows
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs TEST_DATABASE_URL"]
async fn storage_is_charged_applied_refunded_and_retried_with_the_server() {
    let ledger = Arc::new(Central::default());
    ledger.0.lock().unwrap().push(("topup".into(), 100_000_000));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let central_url = format!("http://{}", listener.local_addr().unwrap());
    let service = Router::new().route("/", axum::routing::post(central)).with_state(ledger.clone());
    tokio::spawn(async move { axum::serve(listener, service).await.unwrap() });
    let bin = tempfile::tempdir().unwrap();
    std::fs::write(bin.path().join("lxc"), LXC).unwrap();
    std::fs::set_permissions(bin.path().join("lxc"), std::fs::Permissions::from_mode(0o755)).unwrap();
    // SAFETY: the only test of this binary; nothing else reads the environment at this point.
    unsafe {
        std::env::set_var("KH_CENTRAL_BILLING_URL", format!("{central_url}/"));
        std::env::set_var("KH_CENTRAL_BILLING_KEY", "test-key");
        std::env::set_var("PATH", format!("{}:{}", bin.path().display(), std::env::var("PATH").unwrap()));
    }
    let url = std::env::var("TEST_DATABASE_URL").expect("TEST_DATABASE_URL");
    let admin = AppState::new(Config { database_url: Some(url.clone()), ..Config::for_tests() });
    let name = format!("order_storage_{}", uuid::Uuid::new_v4().simple());
    admin.db.query(&format!("create database {name}"), params![]).await.unwrap();
    let state = AppState::new(Config { database_url: Some(format!("{}/{name}", url.rsplit_once('/').unwrap().0)), ..Config::for_tests() });
    let client = state.db.connect_client().await.unwrap();
    client.execute(SCHEMA).await.unwrap();
    drop(client);
    let session =
        create_session_cookie(state.config.session_secret.as_deref().unwrap(), &json!({ "id": USER, "email": "ada@example.com", "sessionVersion": 0 }));
    let w = World { app: router(state.clone()), state, cookie: session.split(';').next().unwrap().to_string() };

    // Without the choice, before the column exists and with the option off: the order of always.
    let (status, body) = w.order("abcde1", json!({})).await;
    assert_eq!(status, 202, "{body}");
    let plain = body["orderId"].as_str().unwrap().to_string();
    assert_eq!(ledger.of(&plain), [-8_970_000]);
    assert_eq!(
        w.documents(&plain).await,
        [json!({ "kind": "invoice", "amount": 8.97, "description": "Tiny 2G - abcde1 - 3 months", "metadata": {
            "plan": "t2g", "hostname": "abcde1", "paymentMode": "credit", "billingMonths": 3, "managed": false, "monthlyBasePrice": 2.99,
            "freeGrant": false, "promoCode": null, "discountAmount": 0 } })]
    );
    let line = w.one("select description from public.yts_credit_ledger where order_id=$1", &plain).await;
    assert_eq!(line["description"], "Tiny 2G 3-month server purchase");

    // The option is off: storage is refused before anything is charged.
    assert_eq!(w.order("abcde2", json!({ "storageBlocks": 2 })).await.0, 409);
    w.state.db.query(MIGRATION, params![]).await.unwrap();
    // SAFETY: no request is running.
    unsafe { std::env::set_var("YTS_CHECKOUT_STORAGE_ENABLED", "1") };
    for refused in [json!({ "storageBlocks": 11 }), json!({ "storageBlocks": 1, "freeGrant": true }), json!({ "storageBlocks": 1, "plan": "custom-0a1b2c3d" })]
    {
        assert_eq!(w.order("abcde2", refused.clone()).await.0, 400, "{refused}");
    }
    // The Free VPS is never ordered here, with or without storage.
    assert_eq!(w.order("abcde2", json!({ "storageBlocks": 1, "plan": "free" })).await.0, 409);
    assert_eq!(ledger.balance(), 91_030_000);

    // 60 GB, managed, with a code of 50%: 10.76 for the plan, half of it off, and 2 x $1 x 3 months.
    let (status, body) = w.order("abcde2", json!({ "storageBlocks": 2, "managed": true, "promoCode": "half" })).await;
    assert_eq!(status, 202, "{body}");
    let order = body["orderId"].as_str().unwrap().to_string();
    assert_eq!(ledger.of(&order), [-11_380_000]);
    let saved = w.one(
        "select amount::float8 as amount,discount_amount::float8 as discount,storage_addon_blocks as blocks,disk_gb from public.yts_orders where id=$1",
        &order,
    );
    assert_eq!(saved.await, json!({ "amount": 11.38, "discount": 5.38, "blocks": 2, "disk_gb": null }));
    // The use of the code is recorded on the price of the plan alone.
    let used = w.state.db.query("select * from public.redemptions", params![]).await.unwrap();
    assert_eq!(used.rows, [json!({ "code": "HALF", "amount_micros": "10760000", "discount_micros": "5380000" })]);
    let invoice = w.documents(&order).await.remove(0);
    assert_eq!(invoice["amount"], 11.38);
    assert_eq!(invoice["description"], "Tiny 2G - abcde2 - Managed LXC - 3 months + 60 GB storage - code HALF (-$5.38)");
    assert_eq!((&invoice["metadata"]["storageAddonBlocks"], &invoice["metadata"]["storageAddonGb"]), (&json!(2), &json!(60)));

    // 30 + 90 GB of 200 are taken: 90 more do not fit, and nothing is charged. 30 more would.
    let before = ledger.balance();
    let (status, body) = w.order("abcde3", json!({ "storageBlocks": 2 })).await;
    assert_eq!((status, &body["code"]), (409, &json!("host_full")), "{body}");
    assert_eq!(ledger.balance(), before);
    let fits = lxc_hosting::capacity::plans_fit_per_host(&w.state, &["t2g".to_string()]).await.unwrap();
    assert_eq!(fits["h1"]["t2g"], json!({ "fits": true }));

    // Both servers fail to start: each order is given back in full, once.
    let log = bin.path().join("log");
    assert_eq!(process_provisioning_jobs(&w.state, 5).await.unwrap(), 2);
    assert_eq!(process_provisioning_jobs(&w.state, 5).await.unwrap(), 0);
    assert_eq!(ledger.of(&plain), [-8_970_000, 8_970_000]);
    assert_eq!(ledger.of(&order), [-11_380_000, 11_380_000]);
    assert_eq!(ledger.balance(), 100_000_000);
    let sizes = |name: &str| -> Vec<String> {
        let text = std::fs::read_to_string(&log).unwrap();
        text.lines()
            .filter(|l| l.contains(name) && (l.contains(" root ") || l.starts_with("start")))
            .map(|l| l.split(" --project").next().unwrap().to_string())
            .collect()
    };
    assert_eq!(sizes("abcde1"), ["start abcde1"]);
    assert_eq!(sizes("abcde2"), ["config device override abcde2 root size=90GiB", "start abcde2"]);
    let server = "select id,status,storage_addon_blocks as blocks from public.yts_instances where order_id=$1";
    assert_eq!(w.one(server, &plain).await["blocks"], 0);
    let row = w.one(server, &order).await;
    assert_eq!((&row["status"], &row["blocks"]), (&json!("failed"), &json!(2)));

    // Retry: the same amount, the same storage, and one more full refund when it fails again.
    let (status, body) = w.post(&format!("/api/instances/{}/retry-provisioning", row["id"].as_str().unwrap()), json!({})).await;
    assert_eq!(status, 202, "{body}");
    assert_eq!(ledger.balance(), 88_620_000);
    assert_eq!(w.documents(&order).await.last().unwrap()["description"], "Tiny 2G provisioning retry - abcde2 + 60 GB storage");
    assert_eq!(process_provisioning_jobs(&w.state, 5).await.unwrap(), 1);
    assert_eq!(ledger.of(&order), [-11_380_000, 11_380_000, -11_380_000, 11_380_000]);
    assert_eq!(sizes("abcde2").len(), 4);
    assert_eq!(sizes("abcde2")[2], "config device override abcde2 root size=90GiB");
    assert_eq!(w.one(server, &order).await["blocks"], 2);
    let notes: Vec<Value> = w.documents(&order).await.into_iter().filter(|d| d["kind"] == "credit_note").map(|d| d["amount"].clone()).collect();
    assert_eq!(notes, [json!(11.38), json!(11.38)]);

    ordered_backups(&w, &ledger, bin.path()).await;
    added_places(&w, &plain, &order).await;
}

/// Backups ordered with a server: paid for the whole period without discount, on from its first
/// record, and given back with it when it cannot be made.
async fn ordered_backups(w: &World, ledger: &Central, bin: &std::path::Path) {
    for sql in [
        "alter table public.yts_orders add column backups boolean not null default false",
        "alter table public.yts_instances add column backup_renewal boolean not null default false",
        "create table public.yts_backup_services (instance_id uuid primary key, user_id uuid, lxd_name text, host_id text, status text, started_at timestamptz,
           ends_at timestamptz, purge_at timestamptz, purged_at timestamptz, next_attempt_at timestamptz, missing_reported_at timestamptz, updated_at timestamptz)",
    ] {
        w.state.db.query(sql, params![]).await.unwrap();
    }
    let free = |gb: u64| {
        let df = bin.join("df");
        std::fs::write(&df, format!("#!/bin/sh\necho Avail\necho {}\n", gb << 30)).unwrap();
        std::fs::set_permissions(&df, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    free(200);
    let before = ledger.balance();
    // Off: refused before anything is charged, and the order can be sent without them.
    let (status, body) = w.order("abcde4", json!({ "backups": true })).await;
    assert_eq!((status, &body["code"]), (409, &json!("backups_unavailable")), "{body}");
    // SAFETY: no request is running.
    unsafe { std::env::set_var("YTS_BACKUPS_ENABLED", "1") };
    for refused in [json!({ "backups": true, "freeGrant": true }), json!({ "backups": true, "plan": "custom-0a1b2c3d" }), json!({ "backups": 1 })] {
        assert_eq!(w.order("abcde4", refused.clone()).await.0, 400, "{refused}");
    }
    // The host would go below its reserve.
    free(49);
    assert_eq!(w.order("abcde4", json!({ "backups": true })).await.1["code"], "backups_unavailable");
    assert_eq!(ledger.balance(), before);
    free(200);

    // 8.97 for the plan with 4.48 off, 30 GB and backups at $1 x 3 months each.
    let (status, body) = w.order("abcde4", json!({ "backups": true, "storageBlocks": 1, "promoCode": "half" })).await;
    assert_eq!(status, 202, "{body}");
    let order = body["orderId"].as_str().unwrap().to_string();
    assert_eq!(ledger.of(&order), [-10_490_000]);
    let invoice = w.documents(&order).await.remove(0);
    assert_eq!(invoice["description"], "Tiny 2G - abcde4 - 3 months + 30 GB storage + backups - code HALF (-$4.48)");
    assert_eq!((&invoice["metadata"]["backups"], &invoice["metadata"]["backupMonthlyPrice"]), (&json!(true), &json!(1)));
    assert_eq!(process_provisioning_jobs(&w.state, 5).await.unwrap(), 1);
    assert_eq!(ledger.of(&order), [-10_490_000, 10_490_000]);
    let server = "select i.id,i.backup_renewal as renewal,s.status,s.host_id as host,s.lxd_name=i.lxd_name as named from public.yts_instances i
      join public.yts_backup_services s on s.instance_id=i.id where i.order_id=$1";
    let row = w.one(server, &order).await;
    assert_eq!((&row["renewal"], &row["status"], &row["host"], &row["named"]), (&json!(true), &json!("active"), &json!("h1"), &json!(true)));

    // A new attempt: the same amount, and the backups start again if they had ended meanwhile.
    w.state.db.query("update public.yts_backup_services set status='ended',ends_at=now(),purge_at=now()", params![]).await.unwrap();
    let (status, body) = w.post(&format!("/api/instances/{}/retry-provisioning", row["id"].as_str().unwrap()), json!({})).await;
    assert_eq!(status, 202, "{body}");
    assert_eq!(w.documents(&order).await.last().unwrap()["description"], "Tiny 2G provisioning retry - abcde4 + 30 GB storage + backups");
    assert_eq!(process_provisioning_jobs(&w.state, 5).await.unwrap(), 1);
    assert_eq!(w.one(server, &order).await["status"], "active");
    assert_eq!(ledger.balance(), before);

    // Without the choice nothing is added.
    let (_, body) = w.order("abcde5", json!({})).await;
    let plain = body["orderId"].as_str().unwrap().to_string();
    assert_eq!(process_provisioning_jobs(&w.state, 5).await.unwrap(), 1);
    assert_eq!(w.one("select backup_renewal as renewal from public.yts_instances where order_id=$1", &plain).await["renewal"], false);
    assert_eq!(w.one(server, &plain).await, Value::Null);
}

/// A host whose first places are all taken: the added ones go to paid servers, with the next ports
/// and the addresses from .2, and never to the Free VPS.
async fn added_places(w: &World, paid: &str, free: &str) {
    for sql in [
        "delete from public.yts_allocations",
        "alter table public.yts_hosts add column paid_slots int not null default 0",
        "update public.yts_hosts set ipv4_host_start=102",
        "insert into public.yts_plans (code,name,price,active,vcpu,ram_mb,disk_gb) values ('free','Free VPS',0,true,1,256,3)",
        "insert into public.yts_allocations (host_id,ssh_port,private_ipv4,status) select 'h1',p,('10.0.0.'||(p-2100))::inet,'active' from generate_series(2202,2210) p",
    ] {
        w.state.db.query(sql, params![]).await.unwrap();
    }
    let codes = ["t2g".to_string(), "free".to_string()];
    let fits = async || {
        let fits = lxc_hosting::capacity::plans_fit_per_host(&w.state, &codes).await.unwrap();
        (fits["h1"]["t2g"]["fits"].clone(), fits["h1"]["free"]["fits"].clone())
    };
    assert_eq!(fits().await, (json!(false), json!(false)));
    w.state.db.query("update public.yts_hosts set paid_slots=1", params![]).await.unwrap();
    assert_eq!(fits().await, (json!(true), json!(false)));
    let client = w.state.db.connect_client().await.unwrap();
    let refused = lxc_hosting::capacity::reserve_allocation(&client, free, "free", "h1").await.unwrap_err();
    assert!(refused.message.contains("No shared IPv4 port"), "{}", refused.message);
    let place = lxc_hosting::capacity::reserve_allocation(&client, paid, "t2g", "h1").await.unwrap();
    assert_eq!((&place["sshPort"], &place["privateIpv4"]), (&json!(2211), &json!("10.0.0.2")));
    assert_eq!(fits().await, (json!(false), json!(false)));
}
