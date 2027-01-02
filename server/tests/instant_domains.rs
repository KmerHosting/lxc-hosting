//! The own domain of an Instant Deploy project, through the real routes, the real migrations and a
//! real PostgreSQL; DNS answers and nginx are simulated. Makes its own database next to
//! `TEST_DATABASE_URL`: `cargo test --test instant_domains -- --ignored`.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, header};
use lxc_hosting::app::router;
use lxc_hosting::config::Config;
use lxc_hosting::http::read_json;
use lxc_hosting::instant::domains;
use lxc_hosting::params;
use lxc_hosting::session::create_session_cookie;
use lxc_hosting::state::AppState;
use serde_json::{Value, json};
use tower::ServiceExt;

const IP: &str = "192.0.2.77";

// What Supabase and the earlier migrations provide.
const SCHEMA: &str = "
do $$ declare r text; begin
  foreach r in array array['anon','authenticated','service_role','yts_app'] loop
    if not exists (select 1 from pg_roles where rolname = r) then execute format('create role %I', r); end if;
  end loop;
exception when unique_violation or duplicate_object then null; end $$;
create schema auth;
create function auth.uid() returns uuid language sql as 'select null::uuid';
create schema storage;
create table storage.buckets (id text primary key, name text, public boolean, file_size_limit bigint);
create table public.yts_users (id uuid primary key, email text not null, role text not null default 'customer', full_name text, country text,
  credit_balance numeric not null default 0, session_version int not null default 0, email_verified_at timestamptz default now(),
  created_at timestamptz not null default now(), updated_at timestamptz);
create table public.yts_user_id_aliases (legacy_user_id uuid, user_id uuid);
create table public.yts_hosts (id text primary key, name text, public_ipv4 inet, public_ipv6 text, enabled boolean default true,
  free_domain text, ssh_target text, nginx_sites_dir text, is_default boolean default true, status text default 'recommended', sort_order int default 1);
insert into public.yts_hosts (id,name,public_ipv4,free_domain) values ('host77','Host77','192.0.2.77','host77.kmerhosting.com');
create function public.dashboard_account_is_active(uuid) returns boolean language sql as 'select true';
create table public.yts_subdomain_labels (zone text, label text, purpose text, primary key (zone,label),
  constraint yts_subdomain_labels_label_check check (true), constraint yts_subdomain_labels_purpose_check check (true));
create table public.yts_instance_domains (id uuid primary key default gen_random_uuid(), user_id uuid, domain text, status text, generated boolean default false);
create table public.yts_instance_apps (id uuid primary key default gen_random_uuid(), user_id uuid, domain text, pending_domain text);
create table public.domain_domains (user_id uuid, domain_name text, status text, registrar_environment text);
create table public.dashboard_legacy_domains (user_id uuid, domain_name text, status text);
";
const INSTANT: &str = include_str!("../../db/migrations/20261218230000_instant_deploy.sql");
const OWN_DOMAINS: &str = include_str!("../../db/migrations/20261229110000_instant_own_domains.sql");
const ROLLBACK: &str = include_str!("../../db/migrations/20261229110000_instant_own_domains.down.sql");

static DNS: LazyLock<Mutex<HashMap<String, Vec<String>>>> = LazyLock::new(Default::default);

/// An A record as every resolver sees it. `*.name` is a wildcard.
fn dns(name: &str, ips: &[&str]) {
    DNS.lock().unwrap().insert(name.into(), ips.iter().map(|s| s.to_string()).collect());
}

fn simulate() {
    domains::keep_routes_for_tests();
    domains::set_resolvers_for_tests(Arc::new(|name, v6| {
        Box::pin(async move {
            let zone = DNS.lock().unwrap();
            let wildcard = name.split_once('.').map(|(_, parent)| format!("*.{parent}")).unwrap_or_default();
            let found = if v6 { vec![] } else { zone.get(&name).or_else(|| zone.get(&wildcard)).cloned().unwrap_or_default() };
            vec![Ok(found.clone()), Ok(found.clone()), Ok(found)]
        })
    }));
}

struct World {
    state: AppState,
    app: Router,
}

struct User {
    id: String,
    cookie: String,
}

impl World {
    async fn new() -> World {
        simulate();
        let url = std::env::var("TEST_DATABASE_URL").expect("TEST_DATABASE_URL");
        let admin = AppState::new(Config { database_url: Some(url.clone()), ..Config::for_tests() });
        let name = format!("instant_{}", uuid::Uuid::new_v4().simple());
        admin.db.query(&format!("create database {name}"), params![]).await.unwrap();
        let (server, _) = url.rsplit_once('/').unwrap();
        let state = AppState::new(Config { database_url: Some(format!("{server}/{name}")), ..Config::for_tests() });
        let client = state.db.connect_client().await.unwrap();
        for sql in [SCHEMA, INSTANT, OWN_DOMAINS] {
            client.execute(sql).await.unwrap();
        }
        drop(client);
        World { app: router(state.clone()), state }
    }

    async fn sql(&self, text: &str) -> Vec<Value> {
        self.state.db.query(text, params![]).await.unwrap().rows
    }

    async fn user(&self) -> User {
        let id = uuid::Uuid::new_v4().to_string();
        self.sql(&format!("insert into public.yts_users (id,email) values ('{id}','{id}@example.com')")).await;
        let account = json!({ "id": id, "email": format!("{id}@example.com"), "role": "customer", "sessionVersion": 0 });
        let cookie = create_session_cookie(&self.state.config.session_secret.clone().unwrap(), &account);
        User { id, cookie: cookie.split(';').next().unwrap().to_string() }
    }

    async fn send(&self, user: &User, method: &str, path: &str, kind: &str, body: String) -> (u16, Value) {
        let request = Request::builder().method(method).uri(path).header(header::COOKIE, &user.cookie).header(header::CONTENT_TYPE, kind);
        read_json(self.app.clone().oneshot(request.body(Body::from(body)).unwrap()).await.unwrap()).await
    }

    async fn call(&self, user: &User, method: &str, path: &str, body: Value) -> (u16, Value) {
        self.send(user, method, path, "application/json", body.to_string()).await
    }

    async fn deploy(&self, user: &User, domain: &str) -> (u16, Value) {
        self.call(user, "POST", "/api/instant/projects", json!({ "gitUrl": "https://github.com/user/project", "domain": domain })).await
    }

    /// A project that waits for `domain`; returns its id.
    async fn project(&self, user: &User, domain: &str) -> String {
        let (status, body) = self.deploy(user, domain).await;
        assert_eq!(status, 202, "{body}");
        body["project"]["id"].as_str().unwrap().to_string()
    }

    /// The end of a build.
    async fn runs(&self, project: &str) {
        self.sql(&format!(
            "update public.instant_projects set status='live',container='khi-x',private_ipv4='10.250.0.9',port=3000,runtime_state='running' where id='{project}'"
        ))
        .await;
    }

    /// One round of the worker for every request, whatever its next date.
    async fn round(&self) {
        self.sql("update public.instant_domains set next_check_at=now()").await;
        domains::run_due(&self.state).await.unwrap();
    }

    async fn setup(&self, user: &User, project: &str) -> Value {
        let (status, body) = self.call(user, "GET", &format!("/api/instant/projects/{project}"), Value::Null).await;
        assert_eq!(status, 200, "{body}");
        body["project"].clone()
    }

    async fn status(&self, user: &User, project: &str) -> String {
        let p = self.setup(user, project).await;
        let reason = p["domainSetup"]["reason"].as_str().map(|r| format!(":{r}")).unwrap_or_default();
        format!("{}{reason}", p["domainSetup"]["status"].as_str().unwrap_or("none"))
    }
}

fn done(change: &str) -> bool {
    domains::kept_routes().iter().any(|c| c == change)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs TEST_DATABASE_URL"]
async fn nothing_is_deployed_without_a_domain() {
    let w = World::new().await;
    let u = w.user().await;
    let (status, body) = w.call(&u, "POST", "/api/instant/projects", json!({ "gitUrl": "https://github.com/user/project" })).await;
    assert_eq!((status, body["error"]["code"].as_str()), (400, Some("DOMAIN_REQUIRED")), "{body}");
    let form = "--x\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.zip\"\r\n\r\nPK\r\n--x--\r\n";
    let (status, body) = w.send(&u, "POST", "/api/instant/projects", "multipart/form-data; boundary=x", form.into()).await;
    assert_eq!((status, body["error"]["code"].as_str()), (400, Some("DOMAIN_REQUIRED")), "{body}");
    for (domain, code) in [("abcd.host77.kmerhosting.com", "KMERHOSTING_DOMAIN"), ("kmerhosting.com", "KMERHOSTING_DOMAIN"), ("not a domain", "INVALID_DOMAIN")]
    {
        let (status, body) = w.deploy(&u, domain).await;
        assert_eq!((status, body["error"]["code"].as_str()), (400, Some(code)), "{domain}: {body}");
        let (status, body) = w.call(&u, "POST", "/api/instant/domains/check", json!({ "domain": domain })).await;
        assert_eq!((status, body["error"]["code"].as_str()), (400, Some(code)), "{domain}: {body}");
    }
    assert!(w.sql("select 1 from public.instant_projects").await.is_empty());
    let (status, body) = w.call(&u, "GET", "/api/instant/domain-target", Value::Null).await;
    assert_eq!((status, body), (200, json!({ "hostId": "host77", "ipv4": IP })));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs TEST_DATABASE_URL"]
async fn one_a_record_puts_the_project_online() {
    let w = World::new().await;
    let (u, other) = (w.user().await, w.user().await);
    let id = w.project(&u, "Shop.First.example").await;
    let p = w.setup(&u, &id).await;
    assert_eq!((&p["domain"], &p["url"]), (&Value::Null, &Value::Null));
    assert_eq!((p["domainSetup"]["domain"].as_str(), p["domainSetup"]["ipv4"].as_str()), (Some("shop.first.example"), Some(IP)));
    w.round().await;
    assert_eq!(w.status(&u, &id).await, "waiting");
    dns("shop.first.example", &["198.51.100.4"]);
    w.round().await;
    assert_eq!(w.status(&u, &id).await, "waiting:elsewhere");
    assert_eq!(w.setup(&u, &id).await["domainSetup"]["found"], json!(["198.51.100.4"]));

    // The record comes before the end of the build: verified, then online once the project runs.
    dns("shop.first.example", &[IP]);
    w.round().await;
    assert_eq!(w.status(&u, &id).await, "issuing");
    assert!(!done("open shop.first.example 10.250.0.9:3000 www=true"));
    w.runs(&id).await;
    w.round().await;
    assert_eq!(w.status(&u, &id).await, "active");
    assert!(done("open shop.first.example 10.250.0.9:3000 www=true"));
    let p = w.setup(&u, &id).await;
    assert_eq!((p["url"].as_str(), p["freeAddress"].as_bool()), (Some("https://shop.first.example"), Some(false)));

    // It is taken, for this account and for the others.
    for user in [&u, &other] {
        let (status, body) = w.deploy(user, "shop.first.example").await;
        assert_eq!((status, body["error"]["code"].as_str()), (409, Some("DOMAIN_IN_USE")), "{body}");
    }
    // Deleted: the route goes away and the name is free again.
    w.sql(&format!("update public.instant_projects set deleted_at=now() where id='{id}'")).await;
    w.sql("update public.instant_domains set status='released',reason='deleted'").await;
    dns("shop.first.example", &[]);
    w.project(&other, "shop.first.example").await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs TEST_DATABASE_URL"]
async fn a_record_from_before_must_go_and_come_back() {
    let w = World::new().await;
    let (u, owner) = (w.user().await, w.user().await);
    dns("old.second.example", &[IP]);
    let id = w.project(&u, "old.second.example").await;
    w.runs(&id).await;
    for _ in 0..3 {
        w.round().await;
        assert_eq!(w.status(&u, &id).await, "remove");
    }
    dns("old.second.example", &[]);
    w.round().await;
    assert_eq!(w.status(&u, &id).await, "waiting");
    dns("old.second.example", &[IP]);
    w.round().await;
    assert_eq!(w.status(&u, &id).await, "active");

    // A domain the account has with KmerHosting needs none of this; another account cannot ask for it.
    dns("app.registered.example", &[IP]);
    w.sql(&format!("insert into public.domain_domains values ('{}','Registered.example','active','production')", owner.id)).await;
    let id = w.project(&owner, "app.registered.example").await;
    w.runs(&id).await;
    w.round().await;
    assert_eq!(w.status(&owner, &id).await, "active");
    let (status, body) = w.deploy(&u, "blog.registered.example").await;
    assert_eq!((status, body["error"]["code"].as_str()), (409, Some("DOMAIN_OTHER_ACCOUNT")), "{body}");

    // A name served by a VPS.
    w.sql(&format!("insert into public.yts_instance_domains (user_id,domain,status) values ('{}','vps.example','active')", owner.id)).await;
    for user in [&u, &owner] {
        let (_, body) = w.deploy(user, "vps.example").await;
        assert_eq!(body["error"]["code"], "DOMAIN_IN_USE", "{body}");
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs TEST_DATABASE_URL"]
async fn a_wildcard_proves_nothing() {
    let w = World::new().await;
    let u = w.user().await;
    let id = w.project(&u, "a.third.example").await;
    w.runs(&id).await;
    // The owner of the domain adds a wildcard for something else.
    dns("*.third.example", &[IP]);
    w.round().await;
    assert_eq!(w.status(&u, &id).await, "remove:wildcard");
    let (status, body) = w.deploy(&u, "b.third.example").await;
    assert_eq!((status, body["error"]["code"].as_str()), (409, Some("DOMAIN_WILDCARD")), "{body}");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs TEST_DATABASE_URL"]
async fn two_accounts_that_want_one_name_get_nothing() {
    let w = World::new().await;
    let (a, b) = (w.user().await, w.user().await);
    let (pa, pb) = (w.project(&a, "fourth.example").await, w.project(&b, "fourth.example").await);
    w.runs(&pa).await;
    w.runs(&pb).await;
    dns("fourth.example", &[IP]);
    w.round().await;
    w.round().await;
    assert_eq!((w.status(&a, &pa).await, w.status(&b, &pb).await), ("conflict:other_request".into(), "conflict:other_request".into()));
    assert!(!domains::kept_routes().iter().any(|c| c.starts_with("open fourth.example")));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs TEST_DATABASE_URL"]
async fn an_owner_takes_the_name_back() {
    let w = World::new().await;
    let (holder, owner) = (w.user().await, w.user().await);
    let held = w.project(&holder, "fifth.example").await;
    w.runs(&held).await;
    dns("fifth.example", &[IP]);
    w.round().await;
    assert_eq!(w.status(&holder, &held).await, "active");
    // While the record is there, nobody else can ask for the name.
    let (_, body) = w.deploy(&owner, "fifth.example").await;
    assert_eq!(body["error"]["code"], "DOMAIN_IN_USE", "{body}");

    // The owner deletes the record and asks. Nothing moves before a day without a record...
    dns("fifth.example", &[]);
    let mine = w.project(&owner, "fifth.example").await;
    w.runs(&mine).await;
    w.round().await;
    w.round().await;
    assert_eq!(w.status(&holder, &held).await, "active");
    // ... and a record that comes back too early changes nothing for the holder.
    w.sql("update public.instant_domains set absent_since=now()-interval '25 hours' where status='active'").await;
    w.round().await;
    let p = w.setup(&holder, &held).await;
    assert_eq!((p["domain"].clone(), p["domainSetup"]["reason"].as_str()), (Value::Null, Some("record_removed")));
    assert!(done("close fifth.example"));
    dns("fifth.example", &[IP]);
    w.round().await;
    assert_eq!(w.status(&owner, &mine).await, "active");
    assert_eq!(w.setup(&owner, &mine).await["domain"], "fifth.example");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs TEST_DATABASE_URL"]
async fn an_active_domain_survives_a_proxy_and_a_short_absence() {
    let w = World::new().await;
    let (holder, other) = (w.user().await, w.user().await);
    let held = w.project(&holder, "sixth.example").await;
    w.runs(&held).await;
    dns("sixth.example", &[IP]);
    w.round().await;
    // Behind a proxy (other addresses): kept, and nobody else can ask.
    dns("sixth.example", &["198.51.100.9"]);
    w.round().await;
    let (_, body) = w.deploy(&other, "sixth.example").await;
    assert_eq!(body["error"]["code"], "DOMAIN_IN_USE", "{body}");
    // Gone for a moment, asked for by another account, then back: the holder keeps it.
    dns("sixth.example", &[]);
    let id = w.project(&other, "sixth.example").await;
    w.runs(&id).await;
    w.round().await;
    dns("sixth.example", &[IP]);
    w.round().await;
    assert_eq!(w.status(&holder, &held).await, "active");
    assert_eq!(w.status(&other, &id).await, "conflict:other_request");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs TEST_DATABASE_URL"]
async fn requests_are_limited_and_end() {
    let w = World::new().await;
    let u = w.user().await;
    let id = w.project(&u, "one.seventh.example").await;
    for name in ["two", "three"] {
        // Three deployments at a time.
        w.sql("update public.instant_deployments set status='live'").await;
        w.project(&u, &format!("{name}.seventh.example")).await;
    }
    w.sql("update public.instant_deployments set status='live'").await;
    let (status, body) = w.deploy(&u, "four.seventh.example").await;
    assert_eq!((status, body["error"]["code"].as_str()), (429, Some("DOMAIN_LIMIT")), "{body}");

    w.sql("update public.instant_domains set expires_at=now()-interval '1 minute' where domain='one.seventh.example'").await;
    dns("one.seventh.example", &[IP]);
    w.round().await;
    assert_eq!(w.status(&u, &id).await, "expired");
    // Asked again: the record is there now, so it has to go and come back.
    let path = format!("/api/instant/projects/{id}/domain");
    let (status, body) = w.call(&u, "POST", &path, json!({ "domain": "one.seventh.example" })).await;
    assert_eq!((status, body["project"]["domainSetup"]["status"].as_str()), (202, Some("remove")), "{body}");
    // A typing mistake is corrected in place; "check again" is the same call without a domain.
    let (status, body) = w.call(&u, "POST", &path, json!({ "domain": "uno.seventh.example" })).await;
    assert_eq!((status, body["project"]["domainSetup"]["domain"].as_str()), (202, Some("uno.seventh.example")), "{body}");
    assert_eq!(w.call(&u, "POST", &path, json!({})).await.0, 202);
    // Not somebody else's project.
    let stranger = w.user().await;
    assert_eq!(w.call(&stranger, "POST", &path, json!({ "domain": "x.example" })).await.0, 404);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs TEST_DATABASE_URL"]
async fn projects_on_a_free_address_keep_it_until_they_move() {
    let w = World::new().await;
    let u = w.user().await;
    // As the version before this one writes it.
    let old = w
        .sql(&format!(
            "insert into public.instant_projects (user_id,name,slug,host_id,domain,source_type,git_url,status,container,private_ipv4,port,runtime_state,disk_bytes)
             values ('{}','old','ab12','host77','ab12.host77.kmerhosting.com','git','https://github.com/user/project','live','khi-ab12-1','10.250.0.7',8080,'running',2400000000)
             returning id",
            u.id
        ))
        .await;
    let id = old[0]["id"].as_str().unwrap().to_string();
    let p = w.setup(&u, &id).await;
    assert_eq!((p["url"].as_str(), p["freeAddress"].as_bool()), (Some("https://ab12.host77.kmerhosting.com"), Some(true)));
    assert_eq!(p["domainSetup"], Value::Null);

    // Above 1 GB: online, can be redeployed, but nothing new can be added.
    let (status, body) = w.call(&u, "POST", &format!("/api/instant/projects/{id}/redeploy"), Value::Null).await;
    assert_eq!(status, 202, "{body}");
    let (status, body) = w.deploy(&u, "new.eighth.example").await;
    assert_eq!((status, body["error"]["code"].as_str()), (402, Some("QUOTA_EXCEEDED")), "{body}");
    assert_eq!(w.call(&u, "GET", "/api/instant/quota", Value::Null).await.1["limitBytes"], json!(1024 * 1024 * 1024));

    // The free address serves until the own domain is ready.
    let (status, _) = w.call(&u, "POST", &format!("/api/instant/projects/{id}/domain"), json!({ "domain": "eighth.example" })).await;
    assert_eq!(status, 202);
    w.round().await;
    let p = w.setup(&u, &id).await;
    assert_eq!((p["domain"].as_str(), p["domainSetup"]["status"].as_str()), (Some("ab12.host77.kmerhosting.com"), Some("waiting")));
    assert!(!done("close free ab12"));
    dns("eighth.example", &[IP]);
    w.round().await;
    let p = w.setup(&u, &id).await;
    assert_eq!((p["domain"].as_str(), p["freeAddress"].as_bool()), (Some("eighth.example"), Some(false)));
    assert!(done("open eighth.example 10.250.0.7:8080 www=true") && done("close free ab12"));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs TEST_DATABASE_URL"]
async fn the_migration_can_be_undone_only_without_own_domains() {
    let w = World::new().await;
    let u = w.user().await;
    let id = w.project(&u, "ninth.example").await;
    let client = w.state.db.connect_client().await.unwrap();
    assert!(client.execute(ROLLBACK).await.is_err());
    w.sql(&format!("delete from public.instant_projects where id='{id}'")).await;
    client.execute(ROLLBACK).await.unwrap();
    client.execute(OWN_DOMAINS).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs TEST_DATABASE_URL"]
async fn an_account_has_five_projects() {
    let w = World::new().await;
    let u = w.user().await;
    let mut ids = Vec::new();
    for n in 1..=4 {
        let id = w.project(&u, &format!("p{n}.ninth.example")).await;
        // Built, with its domain ready: only the number of projects counts here.
        w.sql("update public.instant_deployments set status='live'").await;
        w.sql("delete from public.instant_domains").await;
        ids.push(id);
    }
    // Two requests together for the last place: one project.
    let (a, b) = tokio::join!(w.deploy(&u, "p5.ninth.example"), w.deploy(&u, "p6.ninth.example"));
    let mut both = [a.0, b.0];
    both.sort();
    assert_eq!(both, [202, 409], "{} {}", a.1, b.1);
    w.sql("update public.instant_deployments set status='live'").await;

    let (status, body) = w.deploy(&u, "p7.ninth.example").await;
    assert_eq!((status, body["error"]["code"].as_str()), (409, Some("PROJECT_LIMIT")), "{body}");
    let (_, quota) = w.call(&u, "GET", "/api/instant/quota", Value::Null).await;
    assert_eq!((quota["projects"].as_i64(), quota["projectLimit"].as_i64()), (Some(5), Some(5)), "{quota}");

    // A failed project keeps its place; another account has its own places.
    w.sql(&format!("update public.instant_projects set status='failed' where id='{}'", ids[0])).await;
    assert_eq!(w.deploy(&u, "p7.ninth.example").await.0, 409);
    let other = w.user().await;
    assert_eq!(w.deploy(&other, "p8.ninth.example").await.0, 202);

    // A deleted project frees its place at once.
    assert_eq!(w.call(&u, "DELETE", &format!("/api/instant/projects/{}", ids[0]), Value::Null).await.0, 202);
    assert_eq!(w.deploy(&u, "p7.ninth.example").await.0, 202);
}
