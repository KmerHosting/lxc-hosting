//! Free VPS requests against a real PostgreSQL and a stand-in for Supabase Storage: the invitation,
//! two requests at the same moment, and what is left after a failure. Needs an empty, throwaway
//! database: `TEST_DATABASE_URL=postgres://... cargo test --test free_vps_requests -- --ignored`.
//! Its own test binary, with one test, because it sets environment variables.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use axum::extract::{Path, State};
use axum::http::StatusCode;
use lxc_hosting::config::Config;
use lxc_hosting::free_vps::{self, Part, Requester};
use lxc_hosting::params;
use lxc_hosting::state::AppState;
use serde_json::Value;

const SCHEMA: &str = "
create table public.yts_users (id uuid primary key, email text not null);
create table public.yts_hosts (id text primary key, name text, public_ipv4 inet, public_ipv6 text, enabled boolean not null default true,
  sort_order int not null default 1, is_default boolean not null default false, status text not null default 'recommended',
  ssh_target text, free_domain text, nginx_sites_dir text, ipv4_prefix text, ipv4_host_start int, ipv4_host_end int,
  ssh_port_start int, ssh_port_end int, location text, max_vcpu int, max_ram_mb int, max_disk_gb int);
create table public.yts_plans (code text primary key, name text, price numeric, active boolean, vcpu int, ram_mb int, disk_gb int);
create table public.yts_allocations (id uuid primary key default gen_random_uuid(), host_id text, order_id uuid, instance_id uuid, plan_code text,
  ssh_port int, private_ipv4 inet, status text not null default 'reserved');
create table public.yts_storage_addon_changes (instance_id uuid, status text, gb_added int);
create table public.yts_billing_documents (id uuid primary key default gen_random_uuid(), user_id uuid, order_id uuid, payment_id uuid, kind text,
  number text, status text, amount numeric, description text, metadata jsonb, billing_snapshot jsonb, idempotency_key text);
create unique index yts_billing_documents_key on public.yts_billing_documents(kind,idempotency_key) where idempotency_key is not null;
create table public.yts_jobs (id uuid primary key default gen_random_uuid(), type text, order_id uuid, idempotency_key text unique,
  updated_at timestamptz);
create table public.yts_orders (id uuid primary key default gen_random_uuid(), user_id uuid, plan_code text, status text, app_slug text, app_domain text,
  region text, distribution text, hostname text, ssh_public_key text, amount numeric, idempotency_key text, payment_mode text, billing_snapshot jsonb,
  host_id text, billing_months int, managed boolean, free_grant boolean, promo_code text, discount_amount numeric, vcpu int, ram_mb int, disk_gb int,
  pool_id uuid, paid_at timestamptz, updated_at timestamptz);
create table public.yts_instances (id uuid primary key default gen_random_uuid(), order_id uuid, plan_code text, status text, billing_status text,
  hostname text, lxd_name text, storage_addon_blocks int, delete_at timestamptz, created_at timestamptz not null default now());
create table public.yts_email_outbox (user_id uuid, instance_id uuid, event_key text unique, template text, subject text, payload jsonb);
create table public.product_waitlist (id uuid primary key default gen_random_uuid(), email text not null, product text not null, locale text,
  notified_at timestamptz, created_at timestamptz not null default now(), invited_at timestamptz, invite_expires_at timestamptz,
  invited_by uuid, invite_used_at timestamptz, invite_email_status text check (invite_email_status in ('sent','failed')), invite_email_at timestamptz);
create table public.lxc_free_vps_requests (id uuid primary key, user_id uuid not null, order_id uuid, host_id text not null references public.yts_hosts(id),
  distribution text not null, hostname text not null, ssh_public_key text, share_url text not null, share_note text, screenshot_path text,
  screenshot_path_2 text, screenshot_path_3 text, screenshot_path_4 text, screenshot_path_5 text, app_slug text, app_domain text, share_count smallint, status text not null default 'pending', reject_reason text, cancel_reason text,
  heard_from text, reviewed_by uuid, reviewed_at timestamptz, request_ip text, request_country text, provision_error text,
  created_at timestamptz not null default now(), updated_at timestamptz not null default now());
create unique index lxc_free_vps_requests_one_pending on public.lxc_free_vps_requests(user_id) where status = 'pending';
insert into public.yts_hosts (id,name,public_ipv4,is_default,max_vcpu,max_ram_mb,max_disk_gb,ssh_port_start,ssh_port_end,ipv4_prefix,ipv4_host_start)
  values ('h1','Host 1','192.0.2.10',true,8,128,100,2202,2202,'10.0.0.',2);
-- One Free VPS exists: with YTS_FREE_VPS_MAX=1 the total limit is reached.
insert into public.yts_instances (plan_code,status) values ('free','running');
";

/// The files of the bucket: the screenshots of older requests. New requests upload none.
#[derive(Default)]
struct Bucket {
    files: Mutex<BTreeSet<String>>,
    uploads: AtomicU32,
}

async fn put(State(b): State<Arc<Bucket>>, Path(path): Path<String>) -> StatusCode {
    b.uploads.fetch_add(1, Ordering::SeqCst);
    b.files.lock().unwrap().insert(path);
    StatusCode::OK
}

async fn remove(State(b): State<Arc<Bucket>>, Path(path): Path<String>) -> StatusCode {
    if b.files.lock().unwrap().remove(&path) { StatusCode::OK } else { StatusCode::NOT_FOUND }
}

fn parts(extra: &[(&str, &str)], images: u8) -> Vec<Part> {
    let field = |name: &str, value: &str| Part { name: name.into(), filename: None, content_type: None, data: value.as_bytes().to_vec() };
    let mut out: Vec<Part> =
        [("hostId", "h1"), ("distribution", "Debian 12"), ("hostname", "my-free"), ("acceptUse", "yes")].iter().map(|(k, v)| field(k, v)).collect();
    out.extend(extra.iter().map(|(k, v)| field(k, v)));
    out.extend((1..=images).map(|i| Part {
        name: if i == 1 { "screenshot".into() } else { format!("screenshot{i}") },
        filename: Some("a.png".into()),
        content_type: None,
        data: vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, i],
    }));
    out
}

struct World {
    state: AppState,
    bucket: Arc<Bucket>,
}

impl World {
    /// An account on the waitlist, and its invitation (SQL values of invited_at, invite_expires_at, invite_used_at).
    async fn account(&self, invitation: &str) -> Requester {
        let user_id = uuid::Uuid::new_v4().to_string();
        let email = format!("{user_id}@example.com");
        self.state.db.query("insert into public.yts_users (id,email) values ($1,$2)", params![&user_id, &email]).await.unwrap();
        let sql =
            format!("insert into public.product_waitlist (email,product,invited_at,invite_expires_at,invite_used_at) values ($1,'free-vps',{invitation})");
        self.state.db.query(&sql, params![&email]).await.unwrap();
        // The account's email can differ in case from the list.
        Requester { ip: None, email: email.to_uppercase(), user_id, country: None }
    }

    async fn send(&self, who: &Requester, parts: Vec<Part>) -> Result<Value, &'static str> {
        // A new address each time: the limit per network is not what is tested here.
        let who = Requester { ip: Some(uuid::Uuid::new_v4().to_string()), ..who.clone() };
        free_vps::create_request(&self.state, &who, parts).await.unwrap().map_err(|r| r.1)
    }

    fn files(&self) -> usize {
        self.bucket.files.lock().unwrap().len()
    }

    async fn row(&self, who: &Requester) -> Value {
        let sql = "select * from public.lxc_free_vps_requests where user_id=$1 order by created_at desc limit 1";
        self.state.db.query(sql, params![&who.user_id]).await.unwrap().into_first().unwrap_or(Value::Null)
    }
}

const OPEN: &str = "now(),now()+interval '7 days',null";

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs TEST_DATABASE_URL, an empty throwaway database"]
async fn invited_accounts_send_one_request() {
    let bucket = Arc::new(Bucket::default());
    let app = axum::Router::new().route("/storage/v1/object/free-vps-proofs/{*path}", axum::routing::post(put).delete(remove)).with_state(bucket.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let storage = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    // SAFETY: the only test of this binary; nothing else reads the environment at this point.
    unsafe {
        std::env::set_var("YTS_SUPABASE_URL", storage);
        std::env::set_var("YTS_SUPABASE_SERVICE_KEY", "test-key");
        std::env::set_var("YTS_FREE_VPS_CLOSED", "1");
        std::env::set_var("YTS_FREE_VPS_MAX", "1");
    }
    let url = std::env::var("TEST_DATABASE_URL").expect("TEST_DATABASE_URL");
    let state = AppState::new(Config { database_url: Some(url), ..Config::for_tests() });
    let db = state.db.connect_client().await.unwrap();
    db.execute(SCHEMA).await.unwrap();
    drop(db);
    let w = World { state, bucket };

    // The load of the hosts: missing columns stop nothing, an unreachable host does not hold back the other.
    w.state.db.query("insert into public.yts_hosts (id,name,ssh_target,sort_order) values ('h2','Host 2','root@127.0.0.1:1',2)", params![]).await.unwrap();
    lxc_hosting::host_load::collect_host_load(&w.state.db).await;
    let columns = "alter table public.yts_hosts add load_cpu_percent numeric, add load_ram_percent numeric, add load_swap_percent numeric,
      add load_disk_percent numeric, add load_sampled_at timestamptz";
    w.state.db.query(columns, params![]).await.unwrap();
    lxc_hosting::host_load::collect_host_load(&w.state.db).await;
    let sampled = "select id from public.yts_hosts where load_cpu_percent between 0 and 100 and load_ram_percent between 0 and 100
      and load_swap_percent between 0 and 100 and load_disk_percent between 0 and 100 and load_sampled_at > now() - interval '1 minute'";
    let sampled = w.state.db.query(sampled, params![]).await.unwrap();
    assert_eq!(sampled.rows, vec![serde_json::json!({ "id": "h1" })]);

    // Refused without an open invitation.
    let nobody = w.account("null,null,null").await;
    assert_eq!(w.send(&nobody, parts(&[], 5)).await.unwrap_err(), "free_vps_closed");
    let late = w.account("now()-interval '8 days',now()-interval '1 day',null").await;
    assert_eq!(w.send(&late, parts(&[], 5)).await.unwrap_err(), "invitation_expired");
    let used = w.account("now()-interval '1 day',now()+interval '6 days',now()").await;
    assert_eq!(w.send(&used, parts(&[], 5)).await.unwrap_err(), "invitation_required");
    for who in [&nobody, &late, &used] {
        assert_eq!(free_vps::open_invitation(&w.state, &who.email).await.unwrap(), None);
    }
    let ann = w.account(OPEN).await;
    assert!(free_vps::open_invitation(&w.state, &ann.email).await.unwrap().is_some_and(|until| until.ends_with('Z')));
    assert_eq!(w.send(&ann, parts(&[("appSlug", "wordpress"), ("appDomain", "a.example.com")], 5)).await.unwrap_err(), "app_not_available");
    assert_eq!(w.send(&ann, parts(&[("appSlug", "memos"), ("appDomain", "no-such-name.invalid")], 5)).await.unwrap_err(), "app_domain_not_ready");
    // The insert fails (an unusable country value stands in for any database error): no request is saved.
    w.state.db.query("alter table public.lxc_free_vps_requests add constraint c check (request_country is null)", params![]).await.unwrap();
    let broken = Requester { country: Some("CM".into()), ..ann.clone() };
    assert!(free_vps::create_request(&w.state, &broken, parts(&[], 0)).await.is_err());
    assert_eq!(w.row(&ann).await, Value::Null);

    // Eight requests at the same moment: one is saved. The images of an older page are ignored.
    let sent = futures_util::future::join_all((0..8).map(|_| w.send(&ann, parts(&[], 5)))).await;
    assert_eq!(sent.iter().filter(|r| r.is_ok()).count(), 1, "{sent:?}");
    assert!(sent.iter().filter_map(|r| r.as_ref().err()).all(|code| *code == "free_vps_request_pending"), "{sent:?}");
    assert_eq!(w.bucket.uploads.load(Ordering::SeqCst), 0);
    let row = w.row(&ann).await;
    let id = row["id"].as_str().unwrap().to_string();
    assert_eq!((&row["screenshot_path"], &row["share_count"]), (&Value::Null, &0.into()));

    // An older request, with screenshots, cancelled by the customer: files gone, invitation kept, a new
    // request without any image accepted.
    let old: Vec<String> = (1..=5).map(|i| format!("{}/{id}/{i}.png", ann.user_id)).collect();
    w.bucket.files.lock().unwrap().extend(old.iter().cloned());
    let paths = "update public.lxc_free_vps_requests set screenshot_path=$2,screenshot_path_2=$3,screenshot_path_3=$4,screenshot_path_4=$5,screenshot_path_5=$6 where id=$1";
    w.state.db.query(paths, params![&id, &old[0], &old[1], &old[2], &old[3], &old[4]]).await.unwrap();
    assert!(!free_vps::cancel_request(&w.state, &nobody.user_id, &id, None).await.unwrap());
    assert!(free_vps::cancel_request(&w.state, &ann.user_id, &id, None).await.unwrap());
    assert_eq!(w.files(), 0);
    assert_eq!(w.row(&ann).await["screenshot_path_5"], Value::Null);
    assert!(free_vps::open_invitation(&w.state, &ann.email).await.unwrap().is_some());
    assert_eq!(w.send(&ann, parts(&[], 0)).await.unwrap()["status"], "pending");

    // Leaving the waitlist: an open invitation or a request in preparation keeps the place, everybody
    // else leaves, only for themselves and for this product, and may join again at the end of the list.
    let leave = async |who: &Requester| free_vps::leave_waitlist(&w.state, &who.user_id, &who.email).await.unwrap().map_err(|r| r.1);
    let bob = w.account(OPEN).await;
    let eve = w.account("null,null,null").await;
    assert_eq!(leave(&bob).await, Err("free_vps_invited"));
    let expire = "update public.product_waitlist set invite_expires_at=now()-interval '1 minute' where lower(email)=lower($1)";
    w.state.db.query(expire, params![&ann.email]).await.unwrap();
    assert_eq!(leave(&ann).await, Err("free_vps_request_pending"));
    let renew = "update public.product_waitlist set invite_expires_at=now()+interval '7 days' where lower(email)=lower($1)";
    w.state.db.query(renew, params![&ann.email]).await.unwrap();
    w.state.db.query("insert into public.product_waitlist (email,product) values (lower($1),'database-hosting')", params![&eve.email]).await.unwrap();
    for who in [&late, &used, &eve, &eve] {
        assert_eq!(leave(who).await, Ok(()));
        assert!(!free_vps::on_waitlist(&w.state, &who.email).await.unwrap());
    }
    for who in [&ann, &bob, &nobody] {
        assert!(free_vps::on_waitlist(&w.state, &who.email).await.unwrap());
    }
    assert_eq!(w.state.db.query("select 1 from public.product_waitlist where product='database-hosting'", params![]).await.unwrap().rows.len(), 1);
    assert!(free_vps::join_waitlist(&w.state, &eve.user_id, &eve.email, "en").await.unwrap());
    let last =
        w.state.db.query("select email from public.product_waitlist where product='free-vps' order by created_at desc limit 1", params![]).await.unwrap();
    assert_eq!(last.rows[0]["email"], eve.email.to_lowercase());

    // Approved, but the server cannot be created: pending again with the reason, nothing left behind,
    // no email, and the worker does not take it a second time.
    let sql = |text: &'static str| w.state.db.query(text, params![]);
    sql("insert into public.yts_plans values ('free','Free',0,false,1,256,3)").await.unwrap();
    let approve = "update public.lxc_free_vps_requests set status='approved',reviewed_at=now(),app_slug=$2,app_domain=$3 where user_id=$1 and status='pending'";
    let app = ("memos", "no-such-name.invalid");
    let no_app = ("", "");
    let steps: [(&'static str, (&str, &str), &str); 5] = [
        ("select 1", app, "App domain: "),
        ("select 1", no_app, "The Free VPS plan is not active."),
        ("update public.yts_plans set active=true", no_app, "The server location is full."),
        ("update public.yts_hosts set max_ram_mb=1024, ssh_port_end=2201", no_app, "The server location has no free network port or address."),
        ("alter table public.yts_jobs rename to yts_jobs_away", no_app, "Error: "),
    ];
    for (before, (slug, domain), why) in steps {
        if why == "Error: " {
            sql("update public.yts_hosts set ssh_port_end=2202").await.unwrap();
        }
        sql(before).await.unwrap();
        w.state.db.query(approve, params![&ann.user_id, Some(slug).filter(|v| !v.is_empty()), Some(domain).filter(|v| !v.is_empty())]).await.unwrap();
        if slug == "memos" {
            assert_eq!(w.send(&ann, parts(&[], 5)).await.unwrap_err(), "free_vps_request_pending");
            let latest = free_vps::latest_request(&w.state, &ann.user_id).await.unwrap().unwrap();
            assert_eq!((&latest["appSlug"], &latest["appDomain"]), (&"memos".into(), &"no-such-name.invalid".into()));
        }
        assert_eq!(free_vps::process_free_vps_requests(&w.state, 5).await.unwrap(), 1, "{why}");
        assert_eq!(free_vps::process_free_vps_requests(&w.state, 5).await.unwrap(), 0, "{why}");
        let row = w.row(&ann).await;
        assert_eq!(
            (&row["status"], &row["reviewed_at"], &row["order_id"], &row["reject_reason"]),
            (&"pending".into(), &Value::Null, &Value::Null, &Value::Null)
        );
        let problem = row["provision_error"].as_str().unwrap();
        assert!(problem.starts_with(&format!("The server was not created and the request is pending again. {why}")), "{why}: {problem}");
        for table in ["yts_orders", "yts_allocations", "yts_billing_documents"] {
            assert!(w.state.db.query(&format!("select 1 from public.{table}"), params![]).await.unwrap().rows.is_empty(), "{why}: {table}");
        }
        let emails = sql("select 1 from public.yts_email_outbox where event_key not like 'free-vps-received:%'").await.unwrap();
        assert!(emails.rows.is_empty(), "{why}");
    }
    sql("alter table public.yts_jobs_away rename to yts_jobs").await.unwrap();

    // At approval the total limit is passed by an invited account only.
    let direct = "insert into public.lxc_free_vps_requests (id,user_id,host_id,distribution,hostname,share_url,status)
                  values (gen_random_uuid(),$1,'h1','Debian 12','other','x','approved')";
    w.state.db.query(direct, params![&nobody.user_id]).await.unwrap();
    w.state.db.query(approve, params![&ann.user_id, Value::Null, Value::Null]).await.unwrap();
    assert_eq!(free_vps::process_free_vps_requests(&w.state, 5).await.unwrap(), 2);
    let row = w.row(&nobody).await;
    assert!(row["status"] == "pending" && row["provision_error"].as_str().unwrap().contains("YTS_FREE_VPS_MAX"), "{row}");
    let row = w.row(&ann).await;
    assert!(row["status"] == "approved" && row["order_id"].is_string() && row["provision_error"].is_null(), "{row}");
    assert_eq!(sql("select 1 from public.yts_jobs").await.unwrap().rows.len(), 1);
    // The approval takes the account off the waitlist, so it has no invitation any more.
    assert_eq!(w.send(&ann, parts(&[], 5)).await.unwrap_err(), "free_vps_closed");

    // A second approved request of an account that has its Free VPS is rejected, with the email.
    w.state.db.query(direct, params![&ann.user_id]).await.unwrap();
    assert_eq!(free_vps::process_free_vps_requests(&w.state, 5).await.unwrap(), 1);
    let row = w.row(&ann).await;
    assert_eq!((&row["status"], &row["provision_error"]), (&"rejected".into(), &"FREE_VPS_ALREADY_USED".into()));
    assert_eq!(sql("select 1 from public.yts_email_outbox where event_key like 'free-vps-rejected:%'").await.unwrap().rows.len(), 1);
}
