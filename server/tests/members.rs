//! A member of somebody else's account against the whole router and a real PostgreSQL: what each role
//! gets, what is written in the owner's history, and what happens once the member is removed. Makes
//! its own database next to `TEST_DATABASE_URL`: `cargo test --test members -- --ignored`.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, header};
use lxc_hosting::app::router;
use lxc_hosting::config::Config;
use lxc_hosting::http::read_json;
use lxc_hosting::params;
use lxc_hosting::session::{Member, create_member_cookie, create_session_cookie};
use lxc_hosting::state::AppState;
use serde_json::{Value, json};
use tower::ServiceExt;

const OWNER: &str = "11111111-1111-4111-8111-111111111111";
const MEMBER: &str = "22222222-2222-4222-8222-222222222222";
const SERVER: &str = "33333333-3333-4333-8333-333333333333";
const OTHER_SERVER: &str = "44444444-4444-4444-8444-444444444444";

// account_member_permissions is the function of kmerhosting-supabase, on a table of this test.
const SCHEMA: &str = "
create table public.yts_users (id uuid primary key, email text not null, role text not null default 'customer', full_name text, country text,
  credit_balance numeric not null default 0, session_version int not null default 0, email_verified_at timestamptz default now(),
  created_at timestamptz not null default now(), updated_at timestamptz);
create table public.yts_user_id_aliases (legacy_user_id uuid, user_id uuid);
create table public.yts_billing_profiles (user_id uuid primary key, full_name text, address_line1 text, address_line2 text, city text,
  postal_code text, country text);
create table public.yts_instances (id uuid primary key, user_id uuid, order_id uuid);
create table public.yts_databases (id uuid primary key, user_id uuid, order_id uuid);
create table public.yts_events (id bigserial primary key, user_id uuid, instance_id uuid, level text not null, message text not null,
  metadata jsonb not null default '{}', created_at timestamptz not null default now());
create function public.dashboard_account_is_active(uuid) returns boolean language sql as 'select true';
create table public.members (account uuid, member uuid, permissions text[]);
create function public.account_member_permissions(p_account uuid, p_member uuid) returns text[] language sql stable
  as 'select permissions from public.members where account = p_account and member = p_member';
insert into public.yts_users (id,email,role,credit_balance) values
  ('11111111-1111-4111-8111-111111111111','owner@example.com','admin',50),
  ('22222222-2222-4222-8222-222222222222','member@example.com','customer',1);
insert into public.yts_billing_profiles (user_id,full_name,city) values ('11111111-1111-4111-8111-111111111111','The Owner','Douala');
insert into public.yts_instances (id,user_id) values
  ('33333333-3333-4333-8333-333333333333','11111111-1111-4111-8111-111111111111'),
  ('44444444-4444-4444-8444-444444444444','22222222-2222-4222-8222-222222222222');
";

struct World {
    state: AppState,
    app: Router,
    member: String,
    owner: String,
}

impl World {
    async fn sql(&self, text: &str) -> Vec<Value> {
        self.state.db.query(text, params![]).await.unwrap().rows
    }

    async fn allow(&self, permissions: &str) {
        self.sql("delete from public.members").await;
        let sql = "insert into public.members values ($1,$2,$3)";
        self.state.db.query(sql, params![OWNER, MEMBER, format!("{{{permissions}}}")]).await.unwrap();
    }

    async fn call(&self, cookie: &str, method: &str, path: &str, body: Value, origin: Option<&str>) -> (u16, Value, bool) {
        let mut request = Request::builder().method(method).uri(path).header(header::COOKIE, cookie);
        if let Some(origin) = origin {
            request = request.header(header::ORIGIN, origin);
        }
        let body = if body.is_null() { Body::empty() } else { Body::from(body.to_string()) };
        let response = self.app.clone().oneshot(request.body(body).unwrap()).await.unwrap();
        let cleared = response.headers().get(header::SET_COOKIE).is_some_and(|value| value.to_str().unwrap().contains("Max-Age=0"));
        let (status, body) = read_json(response).await;
        (status, body, cleared)
    }

    async fn as_member(&self, method: &str, path: &str, body: Value) -> (u16, Value) {
        let (status, body, _) = self.call(&self.member, method, path, body, None).await;
        (status, body)
    }
}

fn cookie(set_cookie: String) -> String {
    set_cookie.split(';').next().unwrap().to_string()
}

async fn world() -> World {
    let url = std::env::var("TEST_DATABASE_URL").expect("TEST_DATABASE_URL");
    let admin = AppState::new(Config { database_url: Some(url.clone()), ..Config::for_tests() });
    let name = format!("members_{}", uuid::Uuid::new_v4().simple());
    admin.db.query(&format!("create database {name}"), params![]).await.unwrap();
    let (server, _) = url.rsplit_once('/').unwrap();
    let state = AppState::new(Config { database_url: Some(format!("{server}/{name}")), ..Config::for_tests() });
    let client = state.db.connect_client().await.unwrap();
    client.execute(SCHEMA).await.unwrap();
    drop(client);
    let secret = state.config.session_secret.clone().unwrap();
    let account = json!({ "id": OWNER, "email": "owner@example.com", "role": "admin", "sessionVersion": 0 });
    let member = Member { id: MEMBER.into(), email: "member@example.com".into(), full_name: Some("Ada".into()) };
    World {
        app: router(state.clone()),
        state,
        member: cookie(create_member_cookie(&secret, &account, &member)),
        owner: cookie(create_session_cookie(&secret, &account)),
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs TEST_DATABASE_URL"]
async fn a_member_gets_what_their_role_allows() {
    let w = world().await;
    let restart = json!({ "action": "restart" });
    let restart_path = format!("/api/instances/{SERVER}/actions");
    let keys_path = format!("/api/instances/{SERVER}/ssh-keys");
    let reinstall_path = format!("/api/instances/{SERVER}/reinstall");

    // Read only: sees the account without its balance and address, and changes nothing.
    w.allow("services.view").await;
    let (status, me) = w.as_member("GET", "/api/auth/me", Value::Null).await;
    assert_eq!(status, 200);
    assert_eq!((&me["user"]["id"], &me["user"]["role"], &me["user"]["creditBalance"]), (&json!(OWNER), &json!("customer"), &Value::Null));
    assert_eq!(me["member"], json!({ "email": "member@example.com", "fullName": "Ada", "permissions": ["services.view"] }));
    let (status, profile) = w.as_member("GET", "/api/profile", Value::Null).await;
    assert_eq!((status, &profile["user"]["email"]), (200, &json!("owner@example.com")));
    assert_eq!((&profile["user"]["creditBalance"], &profile["billingProfile"]), (&Value::Null, &Value::Null));
    for (method, path, body) in [
        ("POST", restart_path.as_str(), restart.clone()),
        ("GET", "/api/billing", Value::Null),
        ("GET", "/api/history", Value::Null),
        ("POST", "/api/orders", json!({ "plan": "t1g" })),
        ("GET", keys_path.as_str(), Value::Null),
        ("POST", reinstall_path.as_str(), json!({})),
    ] {
        let (status, body) = w.as_member(method, path, body).await;
        assert_eq!((status, &body["code"]), (403, &json!("member_permission_required")), "{method} {path}");
    }

    // Every permission there is: the owner's own things stay closed.
    w.allow("services.view,services.manage,services.access,services.delete,billing.view,billing.spend,support,team.manage").await;
    for (method, path) in [("PUT", "/api/profile/billing"), ("GET", "/api/free-vps/requests/me"), ("GET", "/api/instant/projects"), ("POST", "/api/internal")] {
        let (status, body) = w.as_member(method, path, Value::Null).await;
        assert_eq!((status, &body["code"]), (403, &json!("member_route_not_allowed")), "{method} {path}");
    }
    let (_, profile) = w.as_member("GET", "/api/profile", Value::Null).await;
    assert_eq!(profile["billingProfile"]["city"], "Douala");
    // The member's language does not become the owner's.
    let (status, language) = w.as_member("PATCH", "/api/profile/language", json!({ "locale": "fr" })).await;
    assert_eq!((status, language), (200, json!({ "locale": "fr", "synchronized": false })));
    assert!(w.sql("select 1 from public.yts_events").await.is_empty());

    // Technical: the change is written in the owner's history, on the server, then handled. (The tables
    // of this test stop the handler, after the guard.)
    w.allow("services.view,services.manage,services.access,support").await;
    let (status, _, _) = w.call(&w.member, "POST", &restart_path, restart.clone(), Some("https://evil.example")).await;
    assert_eq!(status, 403);
    assert!(w.sql("select 1 from public.yts_events").await.is_empty(), "another site cannot act for the member");
    let (status, _) = w.as_member("POST", &restart_path, restart.clone()).await;
    assert_ne!(status, 403);
    w.as_member("POST", &format!("/api/instances/{OTHER_SERVER}/actions"), restart.clone()).await;
    let events =
        w.sql(r#"select user_id as "user",instance_id as "instance",message,metadata->>'memberUserId' as "member" from public.yts_events order by id"#).await;
    assert_eq!(events[0], json!({ "user": OWNER, "instance": SERVER, "message": "member@example.com (team member): server restart", "member": MEMBER }));
    // The member's own server is not on this account.
    assert_eq!((events.len(), &events[1]["instance"]), (2, &Value::Null));

    // Nothing is changed when it cannot be recorded.
    w.sql("alter table public.yts_events rename to yts_events_away").await;
    let (status, body) = w.as_member("POST", &restart_path, restart.clone()).await;
    assert_eq!((status, &body["code"]), (503, &json!("member_audit_failed")));
    w.sql("alter table public.yts_events_away rename to yts_events").await;

    // Removed: the next request is refused and the session ends. The owner's goes on.
    w.sql("delete from public.members").await;
    let (status, body, cleared) = w.call(&w.member, "GET", "/api/profile", Value::Null, None).await;
    assert_eq!((status, &body["code"], cleared), (403, &json!("member_access_ended"), true));
    let (_, me, cleared) = w.call(&w.member, "GET", "/api/auth/me", Value::Null, None).await;
    assert_eq!((&me["user"], cleared), (&Value::Null, true));
    let (status, profile, _) = w.call(&w.owner, "GET", "/api/profile", Value::Null, None).await;
    assert_eq!((status, profile["user"]["creditBalance"].is_null(), &profile["billingProfile"]["city"]), (200, false, &json!("Douala")));
}
