//! The customer's own domain of a project (table `instant_domains`). There is no free address any
//! more: a project is built at once, and goes online when its domain is verified.
//!
//! All the projects and servers of a host share one public IPv4, so an A record that points here does
//! not say whose domain it is. What proves it is a change that only the owner of the domain can make,
//! seen after the request:
//!
//! - the record did not point here when the domain was entered (`waiting`): it appears, that is the
//!   proof. The customer creates one A record and nothing else;
//! - it already pointed here (`remove`): it must first disappear, then come back. A domain this
//!   account already has with KmerHosting skips this.
//!
//! A verified domain gets its certificate and its route (`issuing`, then `active`). Two accounts that
//! wait for one name get nothing (`conflict`), and a wildcard record proves nothing. A request ends
//! after 48 hours; it can be started again. An active domain is given up only when its record has been
//! gone for a day and another account asks for the name: that is how an owner takes a name back.

use std::collections::BTreeSet;
use std::future::Future;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use hickory_resolver::TokioResolver;
use hickory_resolver::config::{NameServerConfig, ResolveHosts, ResolverConfig};
use hickory_resolver::proto::rr::RData;
use serde_json::Value;
use tokio::sync::Notify;

use crate::domain_proxy::{self, ProxyInput, RateLimiter};
use crate::error::{Error, Result};
use crate::hosts::{self, Host, HostRef};
use crate::params;
use crate::state::AppState;
use crate::util::{num_of, opt_str, str_of, truthy};

use super::{InstantError, internal, limits};

// ---- DNS, asked to several public resolvers ----

/// The addresses one resolver gives: empty when it says there is none, Err when it did not answer.
pub type Answer = std::result::Result<Vec<String>, ()>;
/// (name, IPv6?) → one answer per resolver. Replaceable in tests.
pub type Ask = Arc<dyn Fn(String, bool) -> Pin<Box<dyn Future<Output = Vec<Answer>> + Send>> + Send + Sync>;

const PUBLIC_RESOLVERS: &str = "1.1.1.1,8.8.8.8,9.9.9.9";
/// A conclusion needs this many resolvers.
const MIN_ANSWERS: usize = 2;

static RESOLVERS: LazyLock<Vec<TokioResolver>> = LazyLock::new(|| {
    let list = crate::config::env("INSTANT_DNS_RESOLVERS").filter(|s| !s.is_empty()).unwrap_or_else(|| PUBLIC_RESOLVERS.into());
    list.split(',')
        .filter_map(|ip| ip.trim().parse::<IpAddr>().ok())
        .filter_map(|ip| {
            let config = ResolverConfig::from_name_servers(vec![NameServerConfig::udp_and_tcp(ip)]);
            let mut builder = TokioResolver::builder_with_config(config, Default::default());
            let options = builder.options_mut();
            options.timeout = Duration::from_millis(2_500);
            options.attempts = 2;
            options.cache_size = 0;
            options.use_hosts_file = ResolveHosts::Never;
            builder.build().ok()
        })
        .collect()
});

async fn ask_one(resolver: &TokioResolver, name: String, v6: bool) -> Answer {
    let found = if v6 { resolver.ipv6_lookup(name).await } else { resolver.ipv4_lookup(name).await };
    match found {
        Ok(found) => Ok(found
            .answers()
            .iter()
            .filter_map(|r| match &r.data {
                RData::A(a) if !v6 => Some(a.0.to_string()),
                RData::AAAA(a) if v6 => Some(a.0.to_string()),
                _ => None,
            })
            .collect()),
        Err(e) if e.is_no_records_found() => Ok(vec![]),
        Err(_) => Err(()),
    }
}

static ASK: LazyLock<Mutex<Ask>> = LazyLock::new(|| {
    Mutex::new(Arc::new(|name: String, v6: bool| {
        Box::pin(async move {
            let name = format!("{name}.");
            futures_util::future::join_all(RESOLVERS.iter().map(|r| ask_one(r, name.clone(), v6))).await
        })
    }))
});

/// Replaces the resolvers (integration tests).
pub fn set_resolvers_for_tests(ask: Ask) {
    *ASK.lock().unwrap_or_else(|p| p.into_inner()) = ask;
}

async fn ask(name: &str, v6: bool) -> Vec<Answer> {
    let ask = ASK.lock().unwrap_or_else(|p| p.into_inner()).clone();
    ask(name.to_string(), v6).await
}

/// Where a name points, as every resolver sees it.
#[derive(Debug, Clone, PartialEq)]
pub enum Seen {
    /// All of them give this host's IPv4 and nothing else.
    Here,
    /// Another address, or one more address than ours.
    Elsewhere(Vec<String>),
    /// No A record at all.
    Absent,
    /// They disagree (the change is spreading) or too few answered.
    Unknown,
}

fn read_answers(answers: &[Answer], expected: &str) -> Seen {
    let given: Vec<&Vec<String>> = answers.iter().flatten().collect();
    if given.len() < MIN_ANSWERS.min(answers.len().max(1)) {
        return Seen::Unknown;
    }
    let here = given.iter().filter(|a| !a.is_empty() && a.iter().all(|ip| ip == expected)).count();
    if here == given.len() {
        return Seen::Here;
    }
    if here > 0 {
        return Seen::Unknown;
    }
    let found: BTreeSet<String> = given.into_iter().flatten().cloned().collect();
    if found.is_empty() { Seen::Absent } else { Seen::Elsewhere(found.into_iter().take(6).collect()) }
}

pub async fn observe(domain: &str, expected: &str) -> Seen {
    let seen = read_answers(&ask(domain, false).await, expected);
    if seen != Seen::Here {
        return seen;
    }
    // Let's Encrypt and visitors prefer IPv6: an AAAA record must not lead somewhere else.
    let allowed = domain_proxy::host_ipv6(expected);
    let wrong: BTreeSet<String> = ask(domain, true).await.into_iter().flatten().flatten().map(|a| a.to_lowercase()).filter(|a| !allowed.contains(a)).collect();
    if wrong.is_empty() { Seen::Here } else { Seen::Elsewhere(wrong.into_iter().take(6).collect()) }
}

/// Whether a wildcard record answers for every name next to `domain` with this host's address.
async fn under_wildcard(domain: &str, expected: &str) -> bool {
    let Some((_, parent)) = domain.split_once('.').filter(|(_, parent)| parent.contains('.')) else { return false };
    let label = format!("kh{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
    // One resolver is enough to refuse.
    ask(&format!("{label}.{parent}"), false).await.iter().flatten().any(|a| a.iter().any(|ip| ip == expected))
}

// ---- the rules ----

#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub status: &'static str,
    pub reason: Option<&'static str>,
}

/// What an observation changes for a request that is not verified yet. "issuing" means: verified,
/// if nobody else asks for the name.
pub fn next_step(status: &str, seen: &Seen, wildcard: bool) -> Step {
    let step = |status, reason| Step { status, reason };
    match (status, seen) {
        // The same name through a wildcard record would come back whatever the customer does.
        (_, Seen::Here) if wildcard => step("remove", Some("wildcard")),
        ("remove", Seen::Here) => step("remove", None),
        ("remove", Seen::Unknown) => step("remove", Some("spreading")),
        ("remove", _) => step("waiting", None),
        (_, Seen::Here) => step("issuing", None),
        (_, Seen::Unknown) => step("waiting", Some("spreading")),
        (_, Seen::Elsewhere(a)) if a.iter().any(|ip| ip.contains(':')) => step("waiting", Some("ipv6")),
        (_, Seen::Elsewhere(_)) => step("waiting", Some("elsewhere")),
        (_, Seen::Absent) => step("waiting", None),
    }
}

/// The first status of a request. `own`: KmerHosting already knows the domain as this account's.
pub fn first_status(own: bool, seen: &Seen) -> &'static str {
    match seen {
        Seen::Absent | Seen::Elsewhere(_) => "waiting",
        _ if own => "waiting",
        Seen::Here | Seen::Unknown => "remove",
    }
}

/// Seconds until the next look at a request, by its age.
pub fn check_delay(age_seconds: i64) -> i64 {
    match age_seconds {
        ..3_600 => 30,
        3_600..21_600 => 120,
        _ => 600,
    }
}

/// Seconds before asking for a certificate again after `attempts` failures; None gives up.
pub fn certificate_delay(attempts: i64) -> Option<i64> {
    [120, 600, 1_800, 3_600, 10_800].get((attempts - 1).max(0) as usize).copied()
}

fn found_of(seen: &Seen) -> Vec<String> {
    if let Seen::Elsewhere(a) = seen { a.clone() } else { vec![] }
}

/// Name of the nginx route and of the certificate of a request.
pub fn route_id(domain_id: &str) -> String {
    format!("instant-{domain_id}")
}

// ---- requests ----

pub mod refusals {
    use super::InstantError;

    pub fn required() -> InstantError {
        InstantError::new(
            400,
            "DOMAIN_REQUIRED",
            "Enter the domain of your project.",
            "Free KmerHosting addresses are no longer available. Use a domain or a subdomain you own.",
        )
    }
    pub fn invalid() -> InstantError {
        InstantError::new(400, "INVALID_DOMAIN", "This domain is not valid.", "Enter the name only, like example.com or shop.example.com.")
    }
    pub fn ours() -> InstantError {
        InstantError::new(400, "KMERHOSTING_DOMAIN", "This name belongs to KmerHosting.", "Use a domain or a subdomain you own.")
    }
    pub fn in_use() -> InstantError {
        InstantError::new(
            409,
            "DOMAIN_IN_USE",
            "This domain is already used on KmerHosting.",
            "Remove it from the other project or server first. If it is used by someone else, delete its A record for 24 hours and try again, or contact support.",
        )
    }
    pub fn other_account() -> InstantError {
        InstantError::new(409, "DOMAIN_OTHER_ACCOUNT", "This domain belongs to another KmerHosting account.", "Deploy from that account, or contact support.")
    }
    pub fn wildcard() -> InstantError {
        InstantError::new(
            409,
            "DOMAIN_WILDCARD",
            "A wildcard record already points this name to our server.",
            "Remove the wildcard (*) record first: it does not show that the domain is yours.",
        )
    }
    pub fn too_many() -> InstantError {
        InstantError::new(
            429,
            "DOMAIN_LIMIT",
            format!("You already have {} domains waiting for their A record.", super::limits::WAITING_DOMAINS_PER_USER),
            "Finish one of them, or delete its project.",
        )
    }
    pub fn slow_down() -> InstantError {
        InstantError::new(429, "RATE_LIMITED", "Too many checks.", "Wait a minute and try again.")
    }
}

/// 20 a minute per account, 600 for everyone.
static CHECKS: LazyLock<RateLimiter> = LazyLock::new(|| RateLimiter::new(60_000, 20, 600, 5_000));

pub fn assert_not_too_fast(user: &str) -> Result<(), InstantError> {
    if CHECKS.limited(user) { Err(refusals::slow_down()) } else { Ok(()) }
}

/// The name as typed, normalized. KmerHosting's own names are refused.
pub fn parse(raw: Option<&str>) -> Result<String, InstantError> {
    let raw = raw.map(str::trim).filter(|d| !d.is_empty()).ok_or_else(refusals::required)?;
    let domain = domain_proxy::normalize_domain(raw).map_err(|_| refusals::invalid())?;
    if domain_proxy::normalize_own_domain(&domain).is_err() || domain_proxy::assert_not_reserved(&domain).is_err() {
        return Err(refusals::ours());
    }
    Ok(domain)
}

pub fn host_ipv4(host: &Host) -> Result<String, InstantError> {
    host.public_ipv4.clone().filter(|ip| domain_proxy::is_ip(ip) == 4).ok_or_else(|| internal(format!("{} has no public IPv4", host.id)))
}

/// A domain that may be asked for: what is stored for the request.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub domain: String,
    pub status: &'static str,
    pub reason: Option<&'static str>,
    pub found: Vec<String>,
}

async fn relation(state: &AppState, user: &str, domain: &str) -> Result<String> {
    let row = state.db.query("select public.instant_domain_relation($1::uuid,$2) as relation", params![user, domain]).await?.into_first();
    Ok(row.map(|r| str_of(&r, "relation").to_string()).unwrap_or_default())
}

/// Every rule a domain must pass before a project may wait for it. `project`: the existing project
/// that asks, if any.
pub async fn examine(state: &AppState, user: &str, raw: Option<&str>, host: &Host, project: Option<&str>) -> Result<Request, InstantError> {
    let domain = parse(raw)?;
    let relation = relation(state, user, &domain).await.map_err(internal)?;
    match relation.as_str() {
        "used" => return Err(refusals::in_use()),
        "other" => return Err(refusals::other_account()),
        _ => {}
    }
    let r = state
        .db
        .query(
            "select coalesce(bool_or(domain=$2 and user_id=$1), false) as mine,
                    coalesce(bool_or(domain=$2 and user_id<>$1 and status in ('issuing','active')), false) as held,
                    count(*) filter (where user_id=$1 and status in ('remove','waiting'))::text as waiting
               from public.instant_domains
              where status in ('remove','waiting','issuing','active') and (user_id=$1 or domain=$2)
                and ($3::uuid is null or project_id<>$3::uuid or status='active')",
            params![user, &domain, project],
        )
        .await
        .map_err(internal)?
        .into_first()
        .unwrap_or_default();
    if r.get("mine").is_some_and(truthy) {
        return Err(refusals::in_use());
    }
    if num_of(&r, "waiting") as i64 >= limits::WAITING_DOMAINS_PER_USER {
        return Err(refusals::too_many());
    }
    let expected = host_ipv4(host)?;
    let seen = observe(&domain, &expected).await;
    // Someone else's domain can be asked for only once its record is gone (see the module's notes).
    if r.get("held").is_some_and(truthy) && seen != Seen::Absent {
        return Err(refusals::in_use());
    }
    let own = relation == "own";
    if !own && seen == Seen::Here && under_wildcard(&domain, &expected).await {
        return Err(refusals::wildcard());
    }
    let status = first_status(own, &seen);
    let reason = if status == "remove" && seen == Seen::Unknown { Some("spreading") } else { None };
    Ok(Request { domain, status, reason, found: found_of(&seen) })
}

/// Stores a request inside the caller's transaction.
pub async fn insert(client: &crate::db::Db, project: &str, user: &str, host_id: &str, request: &Request) -> Result<()> {
    client
        .query(
            "insert into public.instant_domains (project_id,user_id,host_id,domain,status,reason,found) values ($1,$2,$3,$4,$5,$6,$7)",
            params![project, user, host_id, &request.domain, request.status, request.reason, crate::db::P::array(&request.found)],
        )
        .await?;
    Ok(())
}

/// Another domain for an existing project. The address it has now serves until the new one is active.
pub async fn replace(state: &AppState, project: &Value, user: &str, request: &Request) -> Result<()> {
    let client = state.db.connect_client().await?;
    client.begin().await?;
    let id = str_of(project, "id");
    let work = async {
        client
            .query(
                "update public.instant_domains set status='released',reason='replaced',updated_at=now()
                  where project_id=$1 and status in ('remove','waiting','issuing')",
                params![id],
            )
            .await?;
        insert(&client, id, user, str_of(project, "hostId"), request).await
    }
    .await;
    match work {
        Ok(()) => client.commit().await?,
        Err(e) => {
            client.rollback().await;
            return Err(e);
        }
    }
    wake();
    Ok(())
}

/// "Check again": the worker looks at the request now.
pub async fn check_now(state: &AppState, project_id: &str) -> Result<bool> {
    let updated = state
        .db
        .query(
            "update public.instant_domains set next_check_at=now() where project_id=$1 and status in ('remove','waiting','issuing') returning id",
            params![project_id],
        )
        .await?;
    wake();
    Ok(!updated.rows.is_empty())
}

// ---- nginx and certificates on the host ----

/// The changes asked to nginx and certbot, kept instead of made (integration tests).
static KEPT: Mutex<Option<Vec<String>>> = Mutex::new(None);

/// From now on no route or certificate is touched: `kept_routes` lists what would have been done.
pub fn keep_routes_for_tests() {
    KEPT.lock().unwrap_or_else(|p| p.into_inner()).get_or_insert_default();
}

pub fn kept_routes() -> Vec<String> {
    KEPT.lock().unwrap_or_else(|p| p.into_inner()).clone().unwrap_or_default()
}

fn kept(change: impl FnOnce() -> String) -> bool {
    let mut kept = KEPT.lock().unwrap_or_else(|p| p.into_inner());
    kept.as_mut().map(|list| list.push(change())).is_some()
}

async fn open_route(input: ProxyInput<'_>) -> Result<String> {
    if kept(|| format!("open {} {}:{} www={}", input.domain, input.private_ipv4, input.target_port, input.aliases)) {
        return Ok(format!("cert-{}", input.id));
    }
    domain_proxy::provision_domain_proxy(input).await
}

async fn close_route(host: &Host, domain_id: &str, domain: &str, cert: Option<&str>) -> Result<()> {
    if kept(|| format!("close {domain}")) {
        return Ok(());
    }
    domain_proxy::remove_domain_proxy(host, &route_id(domain_id), cert).await
}

async fn close_free_address(host: &Host, slug: &str) -> Result<()> {
    if kept(|| format!("close free {slug}")) {
        return Ok(());
    }
    super::nginx::unpublish(host, slug).await
}

// ---- routes of a project ----

/// Points the project's address to its current container (or to the "suspended" page). Returns the
/// address, None while the project has none.
pub async fn publish(state: &AppState, host: &Host, project: &Value, ipv4: &str, port: u16, suspended: bool) -> Result<Option<String>> {
    let id = str_of(project, "id");
    let row = state
        .db
        .query(
            r#"select p.domain, d.id as "domainId", d.certificate_name as "certificateName" from public.instant_projects p
                 left join public.instant_domains d on d.project_id=p.id and d.status='active' and d.domain=lower(p.domain) where p.id=$1"#,
            params![id],
        )
        .await?
        .into_first()
        .unwrap_or_default();
    let Some(domain) = opt_str(&row, "domain") else { return Ok(None) };
    let (Some(domain_id), Some(cert)) = (opt_str(&row, "domainId"), opt_str(&row, "certificateName")) else {
        // A free address of before.
        super::nginx::publish(host, str_of(project, "slug"), &domain, ipv4, port, suspended).await?;
        return Ok(Some(domain));
    };
    let route = route_id(&domain_id);
    if kept(|| format!("move {domain} {ipv4}:{port} suspended={suspended}")) {
        return Ok(Some(domain));
    }
    if suspended {
        domain_proxy::hold_domain_proxy(host, &route, &domain, &cert, "This project is suspended.").await?;
    } else {
        domain_proxy::update_domain_proxy(host, &route, &domain, ipv4, host.public_ipv4.as_deref().unwrap_or(""), port as i64, &cert).await?;
    }
    Ok(Some(domain))
}

/// Removes every route and certificate of a project that is being deleted.
pub async fn unpublish_all(state: &AppState, host: &Host, project: &Value) -> Result<()> {
    let id = str_of(project, "id");
    let rows = state
        .db
        .query(
            r#"update public.instant_domains set status='released',reason='deleted',updated_at=now()
                where project_id=$1 and status in ('remove','waiting','issuing','active')
              returning id, domain, certificate_name as "certificateName", verified_at is not null as verified"#,
            params![id],
        )
        .await?;
    for row in rows.rows.iter().filter(|r| r.get("verified").is_some_and(truthy)) {
        close_route(host, str_of(row, "id"), str_of(row, "domain"), opt_str(row, "certificateName").as_deref()).await?;
    }
    if opt_str(project, "domain").is_some_and(|d| domain_proxy::is_protected_zone_domain(&d)) {
        close_free_address(host, str_of(project, "slug")).await?;
    }
    Ok(())
}

// ---- the worker ----

static WAKE: LazyLock<Notify> = LazyLock::new(Notify::new);
const TICK: Duration = Duration::from_secs(15);

/// Looks at the due requests now.
pub fn wake() {
    WAKE.notify_one();
}

const ROW: &str = r#"d.id,d.project_id as "projectId",d.user_id as "userId",d.host_id as "hostId",d.domain,d.status,d.attempts,d.verified_at is not null as verified,
  extract(epoch from now()-d.created_at)::bigint::text as age, d.expires_at<now() as expired,
  coalesce(d.absent_since < now() - interval '24 hours', false) as gone"#;

/// Takes the due rows: `next_check_at` moves on, so that no other worker takes them meanwhile.
async fn due(state: &AppState) -> Result<Vec<Value>> {
    Ok(state
        .db
        .query(
            &format!(
                "update public.instant_domains d set next_check_at=now()+interval '5 minutes' where d.id in (
                   select c.id from public.instant_domains c join public.instant_projects p on p.id=c.project_id
                    where c.next_check_at<=now() and p.deleted_at is null and p.status not in ('deleting','suspended')
                      and (c.status in ('remove','waiting','active') or (c.status='issuing' and p.status='live' and p.container is not null))
                    order by c.next_check_at limit 20 for update of c skip locked)
                 returning {ROW}"
            ),
            params![],
        )
        .await?
        .rows)
}

/// One round (also called by the tests).
pub async fn run_due(state: &AppState) -> Result<usize> {
    let rows = due(state).await?;
    let count = rows.len();
    for row in rows {
        if let Err(e) = look(state, &row).await {
            tracing::error!("instant: domain {}: {e}", str_of(&row, "id"));
        }
    }
    Ok(count)
}

async fn look(state: &AppState, row: &Value) -> Result<()> {
    let host = hosts::get(&state.db, str_of(row, "hostId")).await?;
    let expected = host_ipv4(&host).map_err(|e| Error::msg(e.message))?;
    match str_of(row, "status") {
        "active" => watch(state, row, &host, &expected).await,
        "issuing" => certify(state, row, &host, &expected).await,
        _ => verify(state, row, &host, &expected).await,
    }
}

async fn save(state: &AppState, row: &Value, step: &Step, found: &[String], delay: i64) -> Result<bool> {
    let saved = state
        .db
        .query(
            // The 48 hours start again when the record that was there before is gone.
            "update public.instant_domains set status=$2,reason=$3,found=$4,checked_at=now(),updated_at=now(),
               next_check_at=now()+make_interval(secs => $5::double precision),
               expires_at=case when status='remove' and $2='waiting' then now()+interval '48 hours' else expires_at end
             where id=$1 and status=$6 returning id",
            params![str_of(row, "id"), step.status, step.reason, crate::db::P::array(found), delay, str_of(row, "status")],
        )
        .await?;
    Ok(!saved.rows.is_empty())
}

async fn verify(state: &AppState, row: &Value, host: &HostRef, expected: &str) -> Result<()> {
    let domain = str_of(row, "domain");
    if row.get("expired").is_some_and(truthy) {
        save(state, row, &Step { status: "expired", reason: None }, &[], 0).await?;
        return Ok(());
    }
    let seen = observe(domain, expected).await;
    let user = str_of(row, "userId");
    let relation = if seen == Seen::Here { relation(state, user, domain).await? } else { String::new() };
    let own = relation == "own";
    let wildcard = seen == Seen::Here && !own && under_wildcard(domain, expected).await;
    let step = if own { Step { status: "issuing", reason: None } } else { next_step(str_of(row, "status"), &seen, wildcard) };
    if step.status != "issuing" {
        save(state, row, &step, &found_of(&seen), check_delay(num_of(row, "age") as i64)).await?;
        return Ok(());
    }
    if matches!(relation.as_str(), "used" | "other") {
        save(state, row, &Step { status: "conflict", reason: Some("in_use") }, &[], 0).await?;
        return Ok(());
    }
    if claim(state, row, own).await? {
        let mut row = row.clone();
        row["status"] = "issuing".into();
        certify(state, &row, host, expected).await?;
    }
    Ok(())
}

/// Gives the name to a verified request, unless another account asks for it or has it: then nobody
/// gets it and support decides.
async fn claim(state: &AppState, row: &Value, own: bool) -> Result<bool> {
    let (id, domain, user) = (str_of(row, "id"), str_of(row, "domain"), str_of(row, "userId"));
    let client = state.db.connect_client().await?;
    client.begin().await?;
    let work = async {
        client.query("select pg_advisory_xact_lock(hashtext('instant_domains:' || $1))", params![domain]).await?;
        let others = client
            .query(
                "select status from public.instant_domains where domain=$1 and user_id<>$2 and status in ('remove','waiting','issuing','active')",
                params![domain, user],
            )
            .await?;
        let held = others.rows.iter().any(|o| matches!(str_of(o, "status"), "issuing" | "active"));
        if held || (!others.rows.is_empty() && !own) {
            client
                .query(
                    "update public.instant_domains set status='conflict',reason='other_request',checked_at=now(),updated_at=now()
                      where domain=$1 and status in ('remove','waiting') and (id=$2 or not $3)",
                    params![domain, id, held],
                )
                .await?;
            return Ok(false);
        }
        let taken = client
            .query(
                "update public.instant_domains set status='issuing',reason=null,found='{}',attempts=0,verified_at=now(),checked_at=now(),updated_at=now()
                  where id=$1 and status in ('remove','waiting') returning id",
                params![id],
            )
            .await?;
        Ok::<bool, Error>(!taken.rows.is_empty())
    }
    .await;
    match work {
        Ok(taken) => {
            client.commit().await?;
            Ok(taken)
        }
        Err(e) => {
            client.rollback().await;
            Err(e)
        }
    }
}

async fn project_of(state: &AppState, row: &Value) -> Result<Option<Value>> {
    Ok(state
        .db
        .query(
            &format!("select {} from public.instant_projects where id=$1 and deleted_at is null", super::engine::project_columns()),
            params![str_of(row, "projectId")],
        )
        .await?
        .into_first())
}

/// The certificate and the route of a verified domain, once its project runs.
async fn certify(state: &AppState, row: &Value, host: &HostRef, expected: &str) -> Result<()> {
    let (id, domain) = (str_of(row, "id"), str_of(row, "domain"));
    let Some(project) = project_of(state, row).await? else { return Ok(()) };
    let (status, ip) = (str_of(&project, "status"), opt_str(&project, "privateIpv4"));
    let (Some(ip), "live") = (ip, status) else {
        // Verified before the end of the build.
        state.db.query("update public.instant_domains set next_check_at=now() where id=$1", params![id]).await?;
        return Ok(());
    };
    let seen = observe(domain, expected).await;
    if matches!(seen, Seen::Absent | Seen::Elsewhere(_)) {
        // The record is gone again: wait for it, and for its proof, as at the start.
        save(state, row, &next_step("waiting", &seen, false), &found_of(&seen), 30).await?;
        return Ok(());
    }
    let port = (num_of(&project, "port") as i64).max(1);
    let www = format!("www.{domain}");
    let aliases = !domain.starts_with("www.")
        && matches!(relation(state, str_of(row, "userId"), &www).await?.as_str(), "own" | "none")
        && !name_asked(state, &www).await?;
    let route = route_id(id);
    let input = ProxyInput { host, id: &route, domain, private_ipv4: &ip, public_host: expected, target_port: port, aliases };
    let cert = match open_route(input).await {
        Ok(cert) => cert,
        Err(e) => {
            tracing::error!("instant: certificate of {domain}: {}", e.detail());
            let attempts = num_of(row, "attempts") as i64 + 1;
            let delay = certificate_delay(attempts);
            state
                .db
                .query(
                    "update public.instant_domains set status=$2,reason='certificate',attempts=$3,checked_at=now(),updated_at=now(),
                       next_check_at=now()+make_interval(secs => $4::double precision) where id=$1 and status='issuing'",
                    params![id, if delay.is_some() { "issuing" } else { "failed" }, attempts, delay.unwrap_or(0)],
                )
                .await?;
            return Ok(());
        }
    };
    let Some(previous) = activate(state, row, &cert).await? else {
        // Replaced or deleted meanwhile.
        close_route(host, id, domain, Some(&cert)).await?;
        return Ok(());
    };
    // The project may have been redeployed while the certificate was on its way.
    if let Some(now) = project_of(state, row).await? {
        let (new_ip, new_port) = (opt_str(&now, "privateIpv4").unwrap_or_default(), (num_of(&now, "port") as u16).max(1));
        let suspended = str_of(&now, "status") == "suspended";
        if new_ip != ip || new_port as i64 != port || suspended {
            publish(state, host, &now, &new_ip, new_port, suspended).await?;
        }
    }
    if let Some(old) = previous.get("domainId").and_then(Value::as_str) {
        close_route(host, old, str_of(&previous, "domain"), opt_str(&previous, "certificateName").as_deref()).await?;
    } else if opt_str(&project, "domain").is_some() {
        close_free_address(host, str_of(&project, "slug")).await?;
    }
    Ok(())
}

async fn name_asked(state: &AppState, name: &str) -> Result<bool> {
    let row = state
        .db
        .query("select 1 from public.instant_domains where domain=$1 and status in ('remove','waiting','issuing','active') limit 1", params![name])
        .await?;
    Ok(row.first().is_some())
}

/// The domain becomes the project's address. Returns the domain it replaces, None when the request
/// is over (then nothing changed).
async fn activate(state: &AppState, row: &Value, cert: &str) -> Result<Option<Value>> {
    let (id, project_id) = (str_of(row, "id"), str_of(row, "projectId"));
    let client = state.db.connect_client().await?;
    client.begin().await?;
    let work = async {
        let open = client
            .query(
                "select d.id from public.instant_domains d join public.instant_projects p on p.id=d.project_id
                  where d.id=$1 and d.status='issuing' and p.deleted_at is null and p.status<>'deleting' for update",
                params![id],
            )
            .await?;
        if open.first().is_none() {
            return Ok(None);
        }
        let previous = client
            .query(
                r#"update public.instant_domains set status='released',reason='replaced',updated_at=now() where project_id=$1 and status='active'
                   returning id as "domainId", domain, certificate_name as "certificateName""#,
                params![project_id],
            )
            .await?;
        client
            .query(
                "update public.instant_domains set status='active',reason=null,certificate_name=$2,activated_at=now(),checked_at=now(),updated_at=now(),
                   next_check_at=now()+interval '1 hour' where id=$1",
                params![id, cert],
            )
            .await?;
        client.query("update public.instant_projects set domain=$2,updated_at=now() where id=$1", params![project_id, str_of(row, "domain")]).await?;
        Ok::<_, Error>(Some(previous.into_first().unwrap_or_else(|| serde_json::json!({}))))
    }
    .await;
    match work {
        Ok(previous) => {
            client.commit().await?;
            Ok(previous)
        }
        Err(e) => {
            client.rollback().await;
            Err(e)
        }
    }
}

/// An active domain keeps working whatever its DNS says (a proxy in front of it shows other
/// addresses). It is given up only when it has had no A record for 24 hours and another account
/// asks for the name.
async fn watch(state: &AppState, row: &Value, host: &HostRef, expected: &str) -> Result<()> {
    let (id, domain) = (str_of(row, "id"), str_of(row, "domain"));
    let absent = match observe(domain, expected).await {
        Seen::Unknown => return Ok(()),
        seen => seen == Seen::Absent,
    };
    state
        .db
        .query(
            "update public.instant_domains set absent_since=case when $2 then coalesce(absent_since,now()) end,checked_at=now(),next_check_at=now()+interval '1 hour' where id=$1",
            params![id, absent],
        )
        .await?;
    if !absent || !row.get("gone").is_some_and(truthy) {
        return Ok(());
    }
    let wanted = state
        .db
        .query(
            "select 1 from public.instant_domains where domain=$1 and user_id<>$2 and status in ('remove','waiting') limit 1",
            params![domain, str_of(row, "userId")],
        )
        .await?;
    if wanted.first().is_none() {
        return Ok(());
    }
    let released = state
        .db
        .query(
            r#"with r as (update public.instant_domains set status='released',reason='record_removed',updated_at=now() where id=$1 and status='active' returning project_id,domain,certificate_name)
               , p as (update public.instant_projects p set domain=null,updated_at=now() from r where p.id=r.project_id and lower(p.domain)=r.domain)
               select certificate_name as "certificateName" from r"#,
            params![id],
        )
        .await?;
    if let Some(r) = released.first() {
        close_route(host, id, domain, opt_str(r, "certificateName").as_deref()).await?;
    }
    Ok(())
}

pub fn start(state: &AppState) {
    if !state.start_once("instant-domains-worker") {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        loop {
            if let Err(e) = run_due(&state).await
                // The migration is not applied yet.
                && e.code() != "42P01"
            {
                tracing::error!("instant: domains: {e}");
            }
            tokio::select! {
                _ = tokio::time::sleep(TICK) => {}
                _ = WAKE.notified() => {}
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const IP: &str = "192.0.2.77";

    fn a(ips: &[&str]) -> Answer {
        Ok(ips.iter().map(|s| s.to_string()).collect())
    }

    #[test]
    fn every_resolver_must_agree() {
        assert_eq!(read_answers(&[a(&[IP]), a(&[IP]), a(&[IP])], IP), Seen::Here);
        assert_eq!(read_answers(&[a(&[IP]), a(&[IP]), Err(())], IP), Seen::Here);
        // The change is spreading, or too few resolvers answered.
        assert_eq!(read_answers(&[a(&[IP]), a(&[]), a(&[IP])], IP), Seen::Unknown);
        assert_eq!(read_answers(&[a(&[IP]), Err(()), Err(())], IP), Seen::Unknown);
        assert_eq!(read_answers(&[Err(()), Err(()), Err(())], IP), Seen::Unknown);
        assert_eq!(read_answers(&[], IP), Seen::Unknown);
        assert_eq!(read_answers(&[a(&[]), a(&[]), a(&[])], IP), Seen::Absent);
        assert_eq!(read_answers(&[a(&["198.51.100.1"]), a(&[]), a(&[])], IP), Seen::Elsewhere(vec!["198.51.100.1".into()]));
        // One address too many.
        assert!(matches!(read_answers(&[a(&[IP, "198.51.100.1"]), a(&[IP, "198.51.100.1"])], IP), Seen::Elsewhere(_)));
    }

    #[test]
    fn a_record_that_was_already_there_proves_nothing() {
        assert_eq!(first_status(false, &Seen::Absent), "waiting");
        assert_eq!(first_status(false, &Seen::Elsewhere(vec!["198.51.100.1".into()])), "waiting");
        assert_eq!(first_status(false, &Seen::Here), "remove");
        assert_eq!(first_status(false, &Seen::Unknown), "remove");
        assert_eq!(first_status(true, &Seen::Here), "waiting");
        // It has to go away first, whatever the time it stays.
        assert_eq!(next_step("remove", &Seen::Here, false).status, "remove");
        assert_eq!(next_step("remove", &Seen::Unknown, false).status, "remove");
        assert_eq!(next_step("remove", &Seen::Absent, false).status, "waiting");
        assert_eq!(next_step("waiting", &Seen::Here, false).status, "issuing");
    }

    #[test]
    fn a_wildcard_never_verifies_a_name() {
        for status in ["remove", "waiting"] {
            assert_eq!(next_step(status, &Seen::Here, true), Step { status: "remove", reason: Some("wildcard") });
        }
    }

    #[test]
    fn waiting_says_what_is_wrong() {
        assert_eq!(next_step("waiting", &Seen::Absent, false).reason, None);
        assert_eq!(next_step("waiting", &Seen::Unknown, false).reason, Some("spreading"));
        assert_eq!(next_step("waiting", &Seen::Elsewhere(vec!["198.51.100.1".into()]), false).reason, Some("elsewhere"));
        assert_eq!(next_step("waiting", &Seen::Elsewhere(vec!["2001:db8::1".into()]), false).reason, Some("ipv6"));
    }

    #[test]
    fn delays_grow_and_certificates_give_up() {
        assert_eq!((check_delay(0), check_delay(4_000), check_delay(90_000)), (30, 120, 600));
        assert_eq!(certificate_delay(1), Some(120));
        assert_eq!(certificate_delay(5), Some(10_800));
        assert_eq!(certificate_delay(6), None);
    }

    #[test]
    fn only_a_name_the_customer_can_own() {
        assert_eq!(parse(Some(" Shop.Example.COM ")).unwrap(), "shop.example.com");
        assert_eq!(parse(None).unwrap_err().code, "DOMAIN_REQUIRED");
        assert_eq!(parse(Some("  ")).unwrap_err().code, "DOMAIN_REQUIRED");
        for bad in ["localhost", "https://example.com", "example.com/a", "*.example.com", "1.2.3.4", "a b.com", "x;.com", "a_b.com"] {
            assert_eq!(parse(Some(bad)).unwrap_err().code, "INVALID_DOMAIN", "{bad}");
        }
        for ours in ["kmerhosting.com", "abcd.host77.kmerhosting.com", "Dash.KmerHosting.com."] {
            assert_eq!(parse(Some(ours)).unwrap_err().code, "KMERHOSTING_DOMAIN", "{ours}");
        }
    }
}
