//! Web domains on the host nginx (src/lib/server/domain-proxy.ts): hostname validation, the DNS
//! check customers see, nginx route files, Let's Encrypt certificates (certbot) and their cleanup.
//! Every nginx/certbot change runs one at a time (`serialized`).

use std::collections::HashMap;
use std::future::Future;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use hickory_resolver::TokioResolver;
use hickory_resolver::proto::rr::RData;
use regex::Regex;
use serde_json::{Value, json};

use crate::config::env;
use crate::error::{Error, Result};
use crate::hosts::Host;
use crate::network::instance_ipv4_sql;
use crate::params;
use crate::state::AppState;
use crate::subdomains::is_generated_zone_domain;
use crate::util::{js_slice, str_of};

/// nginx directories on the server's host (its `nginx_sites_dir`, else YTS_NGINX_SITES_*).
fn sites_available(host: &Host) -> String {
    host.nginx_dirs().0
}
fn sites_enabled(host: &Host) -> String {
    host.nginx_dirs().1
}
fn acme_root() -> String {
    env("YTS_ACME_WEBROOT").filter(|s| !s.is_empty()).unwrap_or_else(|| "/var/lib/yourtinyserver/acme".into())
}
const RENEW_HOOK: &str = "/etc/letsencrypt/renewal-hooks/deploy/yourtinyserver-nginx";
const UNKNOWN_TLS_GUARD: &str = "server {
  listen 443 ssl default_server;
  listen [::]:443 ssl default_server;
  server_name _;
  ssl_reject_handshake on;
}
";

static PROXY_QUEUE: LazyLock<tokio::sync::Mutex<()>> = LazyLock::new(|| tokio::sync::Mutex::new(()));

/// A DNS lookup (A or AAAA records), replaceable in tests.
pub type Lookup = Arc<dyn Fn(String) -> Pin<Box<dyn Future<Output = std::result::Result<Vec<String>, ()>> + Send>> + Send + Sync>;

// Lookups for customer input: short timeouts so a slow or hostile name server cannot hold a
// request for long (Resolver({ timeout: 2500, tries: 2 })). No hosts file, no cache: like
// node's dns.Resolver, which asks the name servers.
static RESOLVER: LazyLock<Option<TokioResolver>> = LazyLock::new(|| {
    let mut builder = TokioResolver::builder_tokio().ok()?;
    let options = builder.options_mut();
    options.timeout = Duration::from_millis(2_500);
    options.attempts = 2;
    options.cache_size = 0;
    options.use_hosts_file = hickory_resolver::config::ResolveHosts::Never;
    builder.build().ok()
});

fn fqdn(name: &str) -> String {
    if name.ends_with('.') { name.to_string() } else { format!("{name}.") }
}

pub fn resolve4() -> Lookup {
    Arc::new(|name: String| {
        Box::pin(async move {
            let resolver = RESOLVER.as_ref().ok_or(())?;
            let found = resolver.ipv4_lookup(fqdn(&name)).await.map_err(|_| ())?;
            // Only the A records of the answer (a CNAME chain may come with them).
            Ok(found.answers().iter().filter_map(|r| if let RData::A(a) = &r.data { Some(a.0.to_string()) } else { None }).collect())
        })
    })
}

pub fn resolve6() -> Lookup {
    Arc::new(|name: String| {
        Box::pin(async move {
            let resolver = RESOLVER.as_ref().ok_or(())?;
            let found = resolver.ipv6_lookup(fqdn(&name)).await.map_err(|_| ())?;
            // Only the AAAA records of the answer (a CNAME chain may come with them).
            Ok(found.answers().iter().filter_map(|r| if let RData::AAAA(a) = &r.data { Some(a.0.to_string()) } else { None }).collect())
        })
    })
}

/// node's `isIP`: 4, 6 or 0.
pub fn is_ip(value: &str) -> u8 {
    match value.parse::<IpAddr>() {
        Ok(IpAddr::V4(_)) => {
            // net.isIPv4 accepts only dotted quads without leading zeros.
            let ok = value.split('.').all(|p| p == "0" || !p.starts_with('0'));
            if ok { 4 } else { 0 }
        }
        Ok(IpAddr::V6(_)) => 6,
        Err(_) => 0,
    }
}

static LABEL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z0-9](?:[a-z0-9-]*[a-z0-9])?$").expect("label"));

/// A hostname as the customer typed it, normalized (lowercase, punycode) and checked.
pub fn normalize_domain(value: &str) -> Result<String> {
    let lower = value.trim().to_lowercase();
    let input = lower.strip_suffix('.').unwrap_or(&lower);
    if input.is_empty() || input.contains("://") || input.contains('/') || input.starts_with("*.") {
        return Err(Error::msg("Enter a hostname only, without a protocol, path, or wildcard"));
    }
    let invalid = || Error::msg("Enter a valid fully qualified domain name");
    // Ports, credentials, percent-escapes, IPv6 literals, wildcards and spaces are never part of a hostname.
    if input.chars().any(|c| c.is_whitespace() || "%@:[]\\*?#".contains(c)) {
        return Err(invalid());
    }
    let ascii = idna::domain_to_ascii(input).unwrap_or_default();
    let domain = ascii.strip_suffix('.').unwrap_or(&ascii).to_string();
    let labels: Vec<&str> = domain.split('.').collect();
    let last = labels.last().copied().unwrap_or("");
    if domain.is_empty()
        || domain.len() > 253
        || labels.len() < 2
        || is_ip(&domain) != 0
        // A top-level domain always has a letter: rejects IPv4 written as numbers (127.1, 1.2.3.4).
        || !last.bytes().any(|c| c.is_ascii_lowercase())
        || labels.iter().any(|l| l.is_empty() || l.len() > 63 || !LABEL.is_match(l))
    {
        return Err(invalid());
    }
    Ok(domain)
}

/// KmerHosting zones (kmerhosting.com and YTS_PROTECTED_ZONES).
pub fn protected_zones() -> Vec<String> {
    protected_zones_from(&env("YTS_PROTECTED_ZONES").unwrap_or_default())
}

fn protected_zones_from(extra: &str) -> Vec<String> {
    std::iter::once("kmerhosting.com".to_string())
        .chain(extra.split(',').map(str::to_string))
        .map(|z| {
            let z = z.trim().to_lowercase();
            let z = z.strip_prefix("*.").or_else(|| z.strip_prefix('.')).unwrap_or(&z).to_string();
            z.strip_suffix('.').map(str::to_string).unwrap_or(z)
        })
        .filter(|z| !z.is_empty())
        .collect()
}

pub fn is_protected_zone_domain(domain: &str) -> bool {
    in_zones(domain, &protected_zones())
}

fn in_zones(domain: &str, zones: &[String]) -> bool {
    let name = domain.to_lowercase();
    zones.iter().any(|zone| name == *zone || name.ends_with(&format!(".{zone}")))
}

/// A hostname the customer may use as an own domain (not generated, not KmerHosting's).
pub fn normalize_own_domain(value: &str) -> Result<String> {
    normalize_own_domain_in(value, &protected_zones())
}

fn normalize_own_domain_in(value: &str, zones: &[String]) -> Result<String> {
    let domain = normalize_domain(value)?;
    if is_generated_zone_domain(&domain) {
        return Err(Error::msg(format!("{domain} is a KmerHosting subdomain. Use your own domain.")));
    }
    if in_zones(&domain, zones) {
        return Err(Error::msg(format!("{domain} belongs to KmerHosting and cannot be used as your own domain")));
    }
    Ok(domain)
}

pub async fn assert_domain_points_to(domain: &str, expected_host: &str) -> Result<String> {
    let expected = if is_ip(expected_host) == 4 {
        vec![expected_host.to_string()]
    } else {
        resolve4()(expected_host.to_string()).await.map_err(|_| Error::msg(format!("queryA ENOTFOUND {expected_host}")))?
    };
    if expected.is_empty() {
        return Err(Error::msg("The platform public IPv4 is unavailable"));
    }
    let addresses = resolve4()(domain.to_string()).await.unwrap_or_default();
    if !addresses.iter().any(|a| expected.contains(a)) {
        return Err(Error::msg(format!("Create a DNS-only A record for {domain} pointing to {}", expected[0])));
    }
    Ok(expected[0].clone())
}

#[derive(Debug, Clone, PartialEq)]
pub struct DnsCheck {
    pub domain: String,
    pub expected: String,
    pub addresses: Vec<String>,
    pub points: bool,
}

impl DnsCheck {
    pub fn to_json(&self) -> Value {
        json!({ "domain": self.domain, "expected": self.expected, "addresses": self.addresses, "points": self.points })
    }
}

/// IPv6 addresses an AAAA record may point to for a server behind `expected_host`: that host's
/// `public_ipv6` (multi-host), plus YTS_HOST_PUBLIC_IPV6 for the local host as before.
pub(crate) fn host_ipv6(expected_host: &str) -> Vec<String> {
    let mut allowed: Vec<String> =
        env("YTS_HOST_PUBLIC_IPV6").unwrap_or_default().split(',').map(|v| v.trim().to_lowercase()).filter(|v| !v.is_empty()).collect();
    if let Some(v6) = crate::hosts::cached_public_ipv6_of(expected_host) {
        allowed.extend(v6.split(',').map(|v| v.trim().to_lowercase()).filter(|v| !v.is_empty()));
    }
    allowed
}

/// The DNS check shown before an own domain can be used: every A record must point to the
/// server, and no AAAA record may point elsewhere. `lookup6` None skips AAAA (tests).
pub async fn check_domain_dns(raw_domain: &str, expected_host: &str, lookup: &Lookup, lookup6: Option<&Lookup>) -> Result<DnsCheck> {
    check_domain_dns_with(raw_domain, expected_host, lookup, lookup6, &host_ipv6(expected_host)).await
}

async fn check_domain_dns_with(raw_domain: &str, expected_host: &str, lookup: &Lookup, lookup6: Option<&Lookup>, allowed6: &[String]) -> Result<DnsCheck> {
    let domain = normalize_own_domain(raw_domain)?;
    let expected = if is_ip(expected_host) == 4 { vec![expected_host.to_string()] } else { lookup(expected_host.to_string()).await.unwrap_or_default() };
    if expected.is_empty() {
        return Err(Error::msg("The platform public IPv4 is unavailable"));
    }
    let (found4, found6) = tokio::join!(lookup(domain.clone()), async {
        match lookup6 {
            Some(l) => l(domain.clone()).await.unwrap_or_default(),
            None => vec![],
        }
    });
    let mut ipv4: Vec<String> = found4.unwrap_or_default().into_iter().filter(|a| is_ip(a) == 4).collect();
    ipv4.sort();
    ipv4.dedup();
    let mut ipv6: Vec<String> = found6.into_iter().map(|a| a.to_lowercase()).filter(|a| is_ip(a) == 6).collect();
    ipv6.sort();
    ipv6.dedup();
    let wrong6 = ipv6.iter().filter(|a| !allowed6.contains(a)).count();
    let points = !ipv4.is_empty() && ipv4.iter().all(|a| expected.contains(a)) && wrong6 == 0;
    Ok(DnsCheck { domain, expected: expected[0].clone(), addresses: ipv4.into_iter().chain(ipv6).collect(), points })
}

/// Public IPv4 an own domain's A record must point to, or None.
pub async fn domain_dns_target(public_host: Option<&str>, lookup: &Lookup) -> Option<String> {
    let host = public_host.filter(|h| !h.is_empty())?;
    if is_ip(host) == 4 {
        return Some(host.to_string());
    }
    lookup(host.to_string()).await.unwrap_or_default().into_iter().find(|a| is_ip(a) == 4)
}

/// Server-side guard for every own domain: same rule as the check the customer sees.
pub async fn assert_domain_dns_ready(raw_domain: &str, expected_host: &str, lookup: &Lookup, lookup6: Option<&Lookup>) -> Result<DnsCheck> {
    let check = check_domain_dns(raw_domain, expected_host, lookup, lookup6).await?;
    if !check.points {
        let found = if check.addresses.is_empty() { "no A record".to_string() } else { check.addresses.join(", ") };
        let ipv6 = if check.addresses.iter().any(|a| is_ip(a) == 6) { " Remove the AAAA (IPv6) records." } else { "" };
        return Err(Error::msg(format!(
            "{} does not point to this server yet (found: {found}). Create a DNS-only A record pointing to {}, then check again.{ipv6}",
            check.domain, check.expected
        )));
    }
    Ok(check)
}

/// The real lookups.
pub async fn assert_domain_dns_ready_live(raw_domain: &str, expected_host: &str) -> Result<DnsCheck> {
    assert_domain_dns_ready(raw_domain, expected_host, &resolve4(), Some(&resolve6())).await
}

pub async fn check_domain_dns_live(raw_domain: &str, expected_host: &str) -> Result<DnsCheck> {
    check_domain_dns(raw_domain, expected_host, &resolve4(), Some(&resolve6())).await
}

/// Fixed-window limiter: per key, global, and a bounded number of tracked keys.
pub struct RateLimiter {
    window_ms: i64,
    per_key: u32,
    global: u32,
    max_keys: usize,
    state: Mutex<(i64, u32, HashMap<String, u32>)>,
}

impl RateLimiter {
    pub fn new(window_ms: i64, per_key: u32, global: u32, max_keys: usize) -> RateLimiter {
        RateLimiter { window_ms, per_key, global, max_keys, state: Mutex::new((0, 0, HashMap::new())) }
    }
    /// true when the request must be refused.
    pub fn limited_at(&self, key: &str, now: i64) -> bool {
        let mut s = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if now - s.0 >= self.window_ms {
            *s = (now, 0, HashMap::new());
        }
        if s.1 >= self.global {
            return true;
        }
        let count = s.2.get(key).copied();
        if count.is_none() && s.2.len() >= self.max_keys {
            return true;
        }
        if count.unwrap_or(0) >= self.per_key {
            return true;
        }
        s.2.insert(key.to_string(), count.unwrap_or(0) + 1);
        s.1 += 1;
        false
    }
    pub fn limited(&self, key: &str) -> bool {
        self.limited_at(key, crate::util::now_ms())
    }
}

pub fn is_app_zone_domain(domain: &str) -> bool {
    is_generated_zone_domain(domain)
}

async fn aliases_pointing_to_host(domain: &str, expected_host: &str) -> Vec<String> {
    // The app zone has a wildcard record, so www.<app> always resolves: never add it.
    if domain.starts_with("www.") || is_app_zone_domain(domain) {
        return vec![];
    }
    let alias = format!("www.{domain}");
    match assert_domain_points_to(&alias, expected_host).await {
        Ok(_) => vec![alias],
        Err(_) => vec![],
    }
}

fn is_cert_name(name: &str) -> bool {
    name.strip_prefix("yts-domain-").is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-'))
}

async fn certificate_dns_names(host: &Host, cert_name: &str) -> Vec<String> {
    if !is_cert_name(cert_name) {
        return vec![];
    }
    let args = crate::args!["x509", "-in", format!("/etc/letsencrypt/live/{cert_name}/fullchain.pem"), "-noout", "-ext", "subjectAltName"];
    let out = host.exec("/usr/bin/openssl", &args, 10_000).await.map(|o| o.stdout).unwrap_or_default();
    static DNS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"DNS:([^,\s]+)").expect("dns"));
    DNS.captures_iter(&out).map(|c| c[1].to_lowercase()).collect()
}

async fn certified_domain_aliases(host: &Host, domain: &str, expected_host: &str, cert_name: &str) -> Vec<String> {
    let aliases = aliases_pointing_to_host(domain, expected_host).await;
    let names = certificate_dns_names(host, cert_name).await;
    aliases.into_iter().filter(|a| names.contains(a)).collect()
}

fn safe_id(value: &str) -> Result<String> {
    let safe: String = value.to_lowercase().chars().filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '-').collect();
    if safe.is_empty() || safe.len() > 64 {
        return Err(Error::msg("Invalid domain route identifier"));
    }
    Ok(safe)
}

struct RoutePaths {
    available: String,
    enabled: String,
}

fn route_paths(host: &Host, id: &str) -> Result<RoutePaths> {
    let filename = format!("yts-domain-{}.conf", safe_id(id)?);
    Ok(RoutePaths { available: format!("{}/{filename}", sites_available(host)), enabled: format!("{}/{filename}", sites_enabled(host)) })
}

fn certificate_name(id: &str) -> Result<String> {
    Ok(format!("yts-domain-{}", safe_id(id)?))
}

fn proxy_location(private_ipv4: &str, target_port: i64) -> String {
    let protocol = if target_port == 443 { "https" } else { "http" };
    let tls = if protocol == "https" { "\n    proxy_ssl_server_name on;\n    proxy_ssl_name $host;\n    proxy_ssl_verify off;" } else { "" };
    format!(
        "  location / {{
    proxy_pass {protocol}://{private_ipv4}:{target_port};
    proxy_http_version 1.1;
    proxy_set_header Host $host;
    proxy_set_header X-Real-IP $remote_addr;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Host $host;
    proxy_set_header X-Forwarded-Proto $scheme;
    proxy_set_header Upgrade $http_upgrade;
    proxy_set_header Connection \"upgrade\";
    proxy_read_timeout 3600s;
    proxy_send_timeout 3600s;
    proxy_request_buffering off;
    proxy_buffering off;{tls}
  }}"
    )
}

fn acme_location(private_ipv4: &str) -> String {
    format!(
        "  location ^~ /.well-known/acme-challenge/ {{
    root {};
    default_type text/plain;
    try_files $uri @yts_instance_acme;
  }}

  location @yts_instance_acme {{
    proxy_pass http://{private_ipv4}:80;
    proxy_set_header Host $host;
    proxy_set_header X-Real-IP $remote_addr;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Proto $scheme;
  }}",
        acme_root()
    )
}

pub fn render_http_domain_config(domain: &str, private_ipv4: &str, target_port: i64, aliases: &[String]) -> String {
    let names = std::iter::once(domain.to_string()).chain(aliases.iter().cloned()).collect::<Vec<_>>().join(" ");
    format!(
        "server {{
  listen 80;
  listen [::]:80;
  server_name {names};
  client_max_body_size 0;

{}

{}
}}
",
        acme_location(private_ipv4),
        proxy_location(private_ipv4, target_port)
    )
}

pub fn render_tls_domain_config(domain: &str, private_ipv4: &str, target_port: i64, cert_name: &str, aliases: &[String]) -> String {
    let names = std::iter::once(domain.to_string()).chain(aliases.iter().cloned()).collect::<Vec<_>>().join(" ");
    format!(
        "server {{
  listen 80;
  listen [::]:80;
  server_name {names};

{}

  location / {{
    return 301 https://$host$request_uri;
  }}
}}

server {{
  listen 443 ssl;
  listen [::]:443 ssl;
  server_name {names};
  client_max_body_size 0;

  ssl_certificate /etc/letsencrypt/live/{cert_name}/fullchain.pem;
  ssl_certificate_key /etc/letsencrypt/live/{cert_name}/privkey.pem;
  ssl_protocols TLSv1.2 TLSv1.3;

{}
}}
",
        acme_location(private_ipv4),
        proxy_location(private_ipv4, target_port)
    )
}

/// Runs a command on the server's host; a failure carries the end of its stderr.
async fn command(host: &Host, name: &str, args: &[String], timeout_ms: u64) -> Result<crate::lxd::Output> {
    host.exec(name, args, timeout_ms).await.map_err(|e| {
        let stderr = e.stderr.trim();
        if stderr.is_empty() {
            Error::msg(e.message)
        } else {
            let chars: Vec<char> = stderr.chars().collect();
            let tail: String = chars[chars.len().saturating_sub(2000)..].iter().collect();
            Error::msg(format!("{}: {tail}", e.message))
        }
    })
}

async fn certbot_path(host: &Host) -> Result<&'static str> {
    for candidate in ["/snap/bin/certbot", "/usr/bin/certbot"] {
        if host.path_exists(candidate).await {
            return Ok(candidate);
        }
    }
    Err(Error::msg("Certbot is not installed on the LXD host"))
}

// The files written on a host are only the yts-* routes, the renewal hook and the unknown-TLS
// guard: other sites served by the same nginx are never touched.
async fn ensure_runtime_directories(host: &Host) -> Result<()> {
    host.create_dir_all(&sites_available(host)).await?;
    host.create_dir_all(&sites_enabled(host)).await?;
    host.create_dir_all(&format!("{}/.well-known/acme-challenge", acme_root())).await?;
    host.create_dir_all("/etc/letsencrypt/renewal-hooks/deploy").await?;
    host.write_file(RENEW_HOOK, b"#!/bin/sh\nsystemctl reload nginx\n", 0o755).await?;
    let guard = format!("{}/000-yts-reject-unknown-https.conf", sites_available(host));
    write_route(host, &guard, UNKNOWN_TLS_GUARD).await?;
    enable_route(host, &guard, &format!("{}/000-yts-reject-unknown-https.conf", sites_enabled(host))).await
}

async fn write_route(host: &Host, path: &str, content: &str) -> Result<()> {
    host.write_file(path, content.as_bytes(), 0o644).await
}

async fn enable_route(host: &Host, available: &str, enabled: &str) -> Result<()> {
    host.symlink(available, enabled).await
}

async fn reload_nginx(host: &Host) -> Result<()> {
    command(host, "/usr/sbin/nginx", &crate::args!["-t"], 30_000).await?;
    command(host, "/usr/bin/systemctl", &crate::args!["reload", "nginx"], 30_000).await?;
    Ok(())
}

async fn assert_nginx_server_name_available(host: &Host, domains: &[String], own_enabled_path: &str) -> Result<()> {
    let own_name = own_enabled_path.rsplit('/').next().unwrap_or("");
    static SERVER_NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bserver_name\s+([^;]+);").expect("server_name"));
    let enabled_dir = sites_enabled(host);
    for filename in host.list_dir(&enabled_dir).await {
        if filename == own_name {
            continue;
        }
        let content = host.read_file(&format!("{enabled_dir}/{filename}")).await.ok().flatten().unwrap_or_default();
        for caps in SERVER_NAME.captures_iter(&content) {
            if let Some(conflict) = caps[1].split_whitespace().find(|n| domains.iter().any(|d| d == n)) {
                return Err(Error::msg(format!("{conflict} is already configured on this host")));
            }
        }
    }
    Ok(())
}

fn url_hostname(value: Option<String>) -> String {
    value.and_then(|v| url::Url::parse(&v).ok()).and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default()
}

pub(crate) fn assert_not_reserved(domain: &str) -> Result<()> {
    let mut reserved = vec![url_hostname(env("APP_URL")), url_hostname(env("YTS_PUBLIC_ORIGIN")), env("YTS_LXD_DOMAIN").unwrap_or_default()];
    reserved.extend(env("YTS_RESERVED_DOMAINS").unwrap_or_default().split(',').map(str::to_string));
    if reserved.iter().map(|v| v.trim().to_lowercase()).any(|v| !v.is_empty() && v == domain) {
        return Err(Error::msg(format!("{domain} is reserved by the platform")));
    }
    Ok(())
}

pub struct ProxyInput<'a> {
    /// The host of the server: nginx and certbot run there.
    pub host: &'a Host,
    pub id: &'a str,
    pub domain: &'a str,
    pub private_ipv4: &'a str,
    pub public_host: &'a str,
    pub target_port: i64,
    /// false skips the www. alias (generated app hostnames never have one).
    pub aliases: bool,
}

fn check_port(port: i64) -> Result<()> {
    if !(1..=65535).contains(&port) {
        return Err(Error::msg("Target port must be between 1 and 65535"));
    }
    Ok(())
}

/// Writes the HTTP route, gets the certificate, then switches to the TLS route. Returns the
/// certificate name.
pub async fn provision_domain_proxy(input: ProxyInput<'_>) -> Result<String> {
    let _queue = PROXY_QUEUE.lock().await;
    let domain = normalize_domain(input.domain)?;
    if is_ip(input.private_ipv4) != 4 {
        return Err(Error::msg("The instance private IPv4 is unavailable"));
    }
    check_port(input.target_port)?;
    assert_not_reserved(&domain)?;
    let host = input.host;
    ensure_runtime_directories(host).await?;
    let paths = route_paths(host, input.id)?;
    let cert_name = certificate_name(input.id)?;
    let aliases = if input.aliases { aliases_pointing_to_host(&domain, input.public_host).await } else { vec![] };
    let names: Vec<String> = std::iter::once(domain.clone()).chain(aliases.iter().cloned()).collect();
    assert_nginx_server_name_available(host, &names, &paths.enabled).await?;
    let result: Result<()> = async {
        write_route(host, &paths.available, &render_http_domain_config(&domain, input.private_ipv4, input.target_port, &aliases)).await?;
        enable_route(host, &paths.available, &paths.enabled).await?;
        reload_nginx(host).await?;
        let certbot = certbot_path(host).await?;
        let email = env("YTS_ACME_EMAIL")
            .filter(|s| !s.is_empty())
            .or_else(|| env("MAILTRAP_SENDER_EMAIL").filter(|s| !s.is_empty()))
            .unwrap_or_else(|| "support@kmerhosting.com".into());
        let mut args = crate::args!["certonly", "--webroot", "--webroot-path", acme_root()];
        for name in &names {
            args.push("--domain".into());
            args.push(name.clone());
        }
        args.extend(crate::args!["--cert-name", &cert_name, "--non-interactive", "--agree-tos", "--email", email, "--keep-until-expiring"]);
        command(host, certbot, &args, 180_000).await?;
        write_route(host, &paths.available, &render_tls_domain_config(&domain, input.private_ipv4, input.target_port, &cert_name, &aliases)).await?;
        reload_nginx(host).await
    }
    .await;
    if let Err(e) = result {
        let _ = host.remove_file(&paths.enabled).await;
        let _ = host.remove_file(&paths.available).await;
        let _ = reload_nginx(host).await;
        return Err(e);
    }
    Ok(cert_name)
}

async fn remove_unqueued(host: &Host, id: &str, certificate: Option<&str>) -> Result<()> {
    let paths = route_paths(host, id)?;
    for path in [&paths.enabled, &paths.available] {
        host.remove_file(path).await?;
    }
    reload_nginx(host).await?;
    let cert_name = match certificate.filter(|c| !c.is_empty()) {
        Some(c) => c.to_string(),
        None => certificate_name(id)?,
    };
    if let Ok(certbot) = certbot_path(host).await {
        let _ = command(host, certbot, &crate::args!["delete", "--cert-name", cert_name, "--non-interactive"], 60_000).await;
    }
    Ok(())
}

pub async fn remove_domain_proxy(host: &Host, id: &str, certificate: Option<&str>) -> Result<()> {
    let _queue = PROXY_QUEUE.lock().await;
    remove_unqueued(host, id, certificate).await
}

pub async fn update_domain_proxy(host: &Host, id: &str, domain: &str, private_ipv4: &str, public_host: &str, target_port: i64, cert_name: &str) -> Result<()> {
    let _queue = PROXY_QUEUE.lock().await;
    if is_ip(private_ipv4) != 4 {
        return Err(Error::msg("The instance private IPv4 is unavailable"));
    }
    check_port(target_port)?;
    ensure_runtime_directories(host).await?;
    let paths = route_paths(host, id)?;
    let aliases = certified_domain_aliases(host, domain, public_host, cert_name).await;
    write_route(host, &paths.available, &render_tls_domain_config(domain, private_ipv4, target_port, cert_name, &aliases)).await?;
    reload_nginx(host).await
}

/// Answers a fixed page on a domain (a suspended project) with its own certificate. The renewal of
/// that certificate keeps working.
pub async fn hold_domain_proxy(host: &Host, id: &str, domain: &str, cert_name: &str, message: &str) -> Result<()> {
    let _queue = PROXY_QUEUE.lock().await;
    let paths = route_paths(host, id)?;
    write_route(host, &paths.available, &render_held_domain_config(domain, cert_name, message)).await?;
    enable_route(host, &paths.available, &paths.enabled).await?;
    reload_nginx(host).await
}

fn render_held_domain_config(domain: &str, cert_name: &str, message: &str) -> String {
    format!(
        "server {{
  listen 80;
  listen [::]:80;
  server_name {domain};

  location ^~ /.well-known/acme-challenge/ {{
    root {};
    default_type text/plain;
    try_files $uri =404;
  }}

  location / {{
    return 301 https://$host$request_uri;
  }}
}}

server {{
  listen 443 ssl;
  listen [::]:443 ssl;
  server_name {domain};
  ssl_certificate /etc/letsencrypt/live/{cert_name}/fullchain.pem;
  ssl_certificate_key /etc/letsencrypt/live/{cert_name}/privkey.pem;
  ssl_protocols TLSv1.2 TLSv1.3;
  default_type text/plain;
  return 503 \"{message}\\n\";
}}
",
        acme_root()
    )
}

pub async fn remove_instance_domain_proxies(state: &AppState, instance_id: &str) -> Result<()> {
    let result = state
        .db
        .query(r#"select id,certificate_name as "certificateName" from public.yts_instance_domains where instance_id=$1"#, params![instance_id])
        .await?;
    if result.rows.is_empty() {
        return Ok(());
    }
    let host = crate::hosts::for_instance_id(&state.db, instance_id).await?;
    for domain in &result.rows {
        let id = str_of(domain, "id");
        state.db.query("update public.yts_instance_domains set status='deleting',updated_at=now() where id=$1", params![id]).await?;
        match remove_domain_proxy(&host, id, domain.get("certificateName").and_then(Value::as_str)).await {
            Ok(()) => {
                state.db.query("delete from public.yts_instance_domains where id=$1", params![id]).await?;
            }
            Err(e) => {
                state
                    .db
                    .query(
                        "update public.yts_instance_domains set status='failed',error_message=$1,updated_at=now() where id=$2",
                        params![js_slice(&e.message, 2000), id],
                    )
                    .await?;
                return Err(e);
            }
        }
    }
    Ok(())
}

fn route_sql(status_filter: &str) -> String {
    format!(
        r#"select d.id,d.domain,d.target_port as "targetPort",{} as "privateIpv4",i.ssh_host as "publicHost",
              d.certificate_name as "certificateName",{} as "hostId"
       from public.yts_instance_domains d
       join public.yts_instances i on i.id=d.instance_id
       left join public.yts_orders o on o.id=i.order_id
       where {status_filter}"#,
        instance_ipv4_sql("i", None),
        crate::reconcile::INSTANCE_HOST_SQL
    )
}

async fn refresh_active_domain_proxies(state: &AppState) -> Result<()> {
    let _queue = PROXY_QUEUE.lock().await;
    let routes = state.db.query(&route_sql("d.status='active' and i.status <> 'deleted'"), params![]).await?;
    if routes.rows.is_empty() {
        return Ok(());
    }
    // Grouped by host: each host gets its files and one nginx reload.
    let mut by_host: Vec<(String, Vec<&Value>)> = Vec::new();
    for route in &routes.rows {
        let id = str_of(route, "hostId").to_string();
        match by_host.iter_mut().find(|(h, _)| *h == id) {
            Some((_, list)) => list.push(route),
            None => by_host.push((id, vec![route])),
        }
    }
    for (host_id, routes) in by_host {
        let host = crate::hosts::get(&state.db, &host_id).await?;
        if let Err(e) = refresh_host_routes(&host, &routes).await {
            tracing::error!("Active domain proxy refresh failed on {host_id}: {e}");
        }
    }
    Ok(())
}

async fn refresh_host_routes(host: &Host, routes: &[&Value]) -> Result<()> {
    ensure_runtime_directories(host).await?;
    let mut changed = false;
    for route in routes {
        let (Some(ip), Some(public), Some(cert)) = (
            route.get("privateIpv4").and_then(Value::as_str).filter(|s| !s.is_empty()),
            route.get("publicHost").and_then(Value::as_str).filter(|s| !s.is_empty()),
            route.get("certificateName").and_then(Value::as_str).filter(|s| !s.is_empty()),
        ) else {
            continue;
        };
        let paths = route_paths(host, str_of(route, "id"))?;
        let domain = str_of(route, "domain");
        let aliases = certified_domain_aliases(host, domain, public, cert).await;
        let port = route.get("targetPort").and_then(Value::as_i64).unwrap_or(0);
        write_route(host, &paths.available, &render_tls_domain_config(domain, ip, port, cert, &aliases)).await?;
        changed = true;
    }
    if changed {
        reload_nginx(host).await?;
    }
    Ok(())
}

pub async fn reconcile_pending_domain_proxies(state: &AppState) -> Result<()> {
    let control = state.db.connect_client().await?;
    let locked = control
        .query("select pg_try_advisory_lock(hashtext('yts_domain_proxy_reconcile')) as locked", params![])
        .await?
        .first()
        .and_then(|r| r.get("locked"))
        .is_some_and(crate::util::truthy);
    if !locked {
        return Ok(());
    }
    let result = reconcile_locked(state, &control).await;
    let _ = control.query("select pg_advisory_unlock(hashtext('yts_domain_proxy_reconcile'))", params![]).await;
    result
}

async fn reconcile_locked(state: &AppState, control: &crate::db::Db) -> Result<()> {
    let pending = control
        .query(
            &format!(
                "{}
         -- Routes of an app being installed or moved are set up by that job.
         and not exists (
           select 1 from public.yts_instance_apps a
           where a.status in ('queued','installing','moving')
             and (a.domain_id=d.id or a.pending_domain_id=d.id)
         )
       order by d.created_at asc limit 20",
                route_sql("d.status='provisioning' and i.status <> 'deleted'")
            ),
            params![],
        )
        .await?;
    // Routes left in 'deleting' for two minutes are finished here.
    let deleting = control
        .query(
            r#"select d.id,d.domain,d.instance_id as "instanceId",d.user_id as "userId",d.certificate_name as "certificateName",
              (select coalesce(i.host_id, o.host_id) from public.yts_instances i left join public.yts_orders o on o.id=i.order_id
                where i.id=d.instance_id) as "hostId"
       from public.yts_instance_domains d
       where d.status='deleting' and d.updated_at < now() - interval '2 minutes'
         and not exists (
           select 1 from public.yts_instance_apps a where a.domain_id=d.id or a.pending_domain_id=d.id
         )
       order by d.updated_at asc limit 20"#,
            params![],
        )
        .await?;
    for route in &deleting.rows {
        let id = str_of(route, "id");
        let domain = str_of(route, "domain");
        let done: Result<()> = async {
            let host = crate::hosts::get(&state.db, route.get("hostId").and_then(Value::as_str).unwrap_or(crate::hosts::LEGACY_HOST_ID)).await?;
            remove_domain_proxy(&host, id, route.get("certificateName").and_then(Value::as_str)).await?;
            state.db.query("delete from public.yts_instance_domains where id=$1 and status='deleting'", params![id]).await?;
            state
                .db
                .query(
                    "insert into public.yts_events (user_id,instance_id,level,message,metadata) values ($1,$2,'info',$3,$4)",
                    params![
                        str_of(route, "userId"),
                        str_of(route, "instanceId"),
                        format!("Web domain {domain} removed"),
                        crate::db::P::json(&json!({ "domain": domain }))
                    ],
                )
                .await?;
            Ok(())
        }
        .await;
        if let Err(e) = done {
            state
                .db
                .query(
                    "update public.yts_instance_domains set status='failed',error_message=$1,updated_at=now()
           where id=$2 and status='deleting'",
                    params![js_slice(&e.message, 2000), id],
                )
                .await?;
        }
    }
    for route in &pending.rows {
        let id = str_of(route, "id");
        let done: Result<String> = async {
            let ip = route.get("privateIpv4").and_then(Value::as_str).filter(|s| !s.is_empty());
            let host = route.get("publicHost").and_then(Value::as_str).filter(|s| !s.is_empty());
            let (Some(ip), Some(host)) = (ip, host) else {
                return Err(Error::msg("Instance networking is not ready"));
            };
            let server_host = crate::hosts::get(&state.db, str_of(route, "hostId")).await?;
            let domain = str_of(route, "domain");
            let has_cert = route.get("certificateName").and_then(Value::as_str).is_some_and(|s| !s.is_empty());
            if !is_generated_zone_domain(domain) && !has_cert {
                assert_domain_dns_ready_live(domain, host).await?;
            }
            provision_domain_proxy(ProxyInput {
                host: &server_host,
                id,
                domain,
                private_ipv4: ip,
                public_host: host,
                target_port: route.get("targetPort").and_then(Value::as_i64).unwrap_or(0),
                aliases: true,
            })
            .await
        }
        .await;
        match done {
            Ok(cert) => {
                state
                    .db
                    .query(
                        "update public.yts_instance_domains
           set status='active',certificate_name=$1,error_message=null,activated_at=coalesce(activated_at,now()),updated_at=now()
           where id=$2 and status='provisioning'",
                        params![cert, id],
                    )
                    .await?;
            }
            Err(e) => {
                state
                    .db
                    .query(
                        "update public.yts_instance_domains set status='failed',error_message=$1,updated_at=now()
           where id=$2 and status='provisioning'",
                        params![js_slice(&e.message, 2000), id],
                    )
                    .await?;
            }
        }
    }
    Ok(())
}

pub fn start_domain_proxy_collector(state: &AppState) {
    if !state.start_once("domain-proxy-collector") {
        return;
    }
    let state1 = state.clone();
    tokio::spawn(async move {
        if let Err(e) = refresh_active_domain_proxies(&state1).await {
            tracing::error!("Active domain proxy refresh failed: {e}");
        }
    });
    let state2 = state.clone();
    tokio::spawn(async move {
        if let Err(e) = reconcile_pending_domain_proxies(&state2).await {
            tracing::error!("Initial domain proxy reconciliation failed: {e}");
        }
        let mut interval = tokio::time::interval(Duration::from_secs(60));
        interval.tick().await;
        loop {
            interval.tick().await;
            if let Err(e) = reconcile_pending_domain_proxies(&state2).await {
                tracing::error!("Domain proxy reconciliation failed: {e}");
            }
        }
    });
}

/// Waits until https://<domain>/ answers below 500 with a valid certificate.
pub async fn wait_for_https(state: &AppState, domain: &str, timeout_ms: i64) -> Result<u16> {
    let deadline = crate::util::now_ms() + timeout_ms;
    let mut last = "no answer".to_string();
    let client =
        reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).timeout(Duration::from_secs(15)).build().unwrap_or_else(|_| state.http.clone());
    while crate::util::now_ms() < deadline {
        match normalize_domain(domain) {
            Ok(name) => match client.get(format!("https://{name}/")).send().await {
                Ok(r) if r.status().as_u16() < 500 => return Ok(r.status().as_u16()),
                Ok(r) => last = format!("HTTP {}", r.status().as_u16()),
                Err(e) => last = e.to_string(),
            },
            Err(e) => last = e.message,
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
    Err(Error::msg(format!("https://{domain} did not answer in time ({last})")))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOST: &str = "173.212.255.34";

    fn resolver(records: &[(&str, &[&str])]) -> (Lookup, Arc<Mutex<Vec<String>>>) {
        let map: HashMap<String, Vec<String>> = records.iter().map(|(k, v)| (k.to_string(), v.iter().map(|s| s.to_string()).collect())).collect();
        let calls = Arc::new(Mutex::new(Vec::new()));
        let c = calls.clone();
        let lookup: Lookup = Arc::new(move |name: String| {
            c.lock().unwrap().push(name.clone());
            let found = map.get(&name).cloned();
            Box::pin(async move { found.ok_or(()) })
        });
        (lookup, calls)
    }

    fn fixed(values: &[&str]) -> Lookup {
        let v: Vec<String> = values.iter().map(|s| s.to_string()).collect();
        Arc::new(move |_| {
            let v = v.clone();
            Box::pin(async move { Ok(v) })
        })
    }

    #[test]
    fn a_held_domain_keeps_its_certificate_and_reaches_no_app() {
        let s = render_held_domain_config("shop.example.com", "yts-domain-instant-1", "This project is suspended.");
        assert!(s.contains("return 503 \"This project is suspended.\\n\";"), "{s}");
        assert!(s.contains("/etc/letsencrypt/live/yts-domain-instant-1/fullchain.pem"));
        assert!(s.contains("acme-challenge"));
        assert!(!s.contains("proxy_pass"));
    }

    // tests/dns-check.test.ts
    #[test]
    fn normalize_domain_accepts_and_converts_idn() {
        assert_eq!(normalize_domain("  Shop.Example.COM. ").unwrap(), "shop.example.com");
        assert_eq!(normalize_domain("münchen.de").unwrap(), "xn--mnchen-3ya.de");
    }

    #[test]
    fn normalize_domain_rejects_ips_and_junk() {
        for value in ["1.2.3.4", "127.1", "0x7f.1", "10.0.0.1.", "[::1]", "::1", "2001:db8::1", "a.123"] {
            assert!(normalize_domain(value).is_err(), "{value}");
        }
        let long = format!("{}.com", "a".repeat(64));
        for value in [
            "*.example.com",
            "a.*.example.com",
            "https://example.com",
            "example.com/path",
            "example.com:443",
            "user@example.com",
            "exa mple.com",
            "example.com?x",
            "example.com#x",
            "ex%61mple.com",
            "example\\.com",
            "localhost",
            "a..com",
            "-a.com",
            "a_b.com",
            "",
            long.as_str(),
        ] {
            assert!(normalize_domain(value).is_err(), "{value}");
        }
    }

    #[test]
    fn own_domains_exclude_kmerhosting_names() {
        if std::env::var("YTS_PROTECTED_ZONES").is_ok() {
            return;
        }
        for value in [
            "host173.kmerhosting.com",
            "3f9a.host173.kmerhosting.com",
            "lxc2.kmerhosting.com",
            "3f9a.lxc2.kmerhosting.com",
            "kmerhosting.com",
            "lxc.kmerhosting.com",
            "dash.KmerHosting.com",
            "ｌｘｃ.ｋｍｅｒｈｏｓｔｉｎｇ.ｃｏｍ",
            "kmerhosting。com",
            "kmer\u{00AD}hosting.com",
            "ⓚmerhosting.com",
        ] {
            assert!(normalize_own_domain(value).is_err(), "{value}");
        }
        assert_eq!(normalize_own_domain("kmerhosting.com.example.org").unwrap(), "kmerhosting.com.example.org");
        assert_eq!(normalize_own_domain("notkmerhosting.com").unwrap(), "notkmerhosting.com");
    }

    #[test]
    fn protected_zones_env_adds_zones() {
        let zones = protected_zones_from("*.example.net, other.org.");
        assert!(normalize_own_domain_in("a.example.net", &zones).is_err());
        assert!(normalize_own_domain_in("other.org", &zones).is_err());
        assert_eq!(normalize_own_domain_in("example.org", &zones).unwrap(), "example.org");
    }

    #[tokio::test]
    async fn host_ipv6_is_accepted_when_configured() {
        let (lookup, _) = resolver(&[("example.com", &[HOST])]);
        let check = check_domain_dns_with("example.com", HOST, &lookup, Some(&fixed(&["2001:DB8::34"])), &["2001:db8::34".to_string()]).await.unwrap();
        assert!(check.points);
    }

    #[tokio::test]
    async fn dns_checks() {
        let (lookup, _) = resolver(&[("example.com", &[HOST, HOST])]);
        let check = check_domain_dns("Example.com", HOST, &lookup, None).await.unwrap();
        assert_eq!(check, DnsCheck { domain: "example.com".into(), expected: HOST.into(), addresses: vec![HOST.into()], points: true });

        let (lookup, _) = resolver(&[("example.com", &[HOST, "104.21.53.114"])]);
        let check = check_domain_dns("example.com", HOST, &lookup, None).await.unwrap();
        assert!(!check.points);
        assert_eq!(check.addresses, vec!["104.21.53.114", HOST]);

        let (lookup, _) = resolver(&[]);
        let check = check_domain_dns("example.com", HOST, &lookup, None).await.unwrap();
        assert_eq!(check, DnsCheck { domain: "example.com".into(), expected: HOST.into(), addresses: vec![], points: false });

        let (lookup, _) = resolver(&[("example.com", &[HOST])]);
        let check = check_domain_dns("example.com", HOST, &lookup, Some(&fixed(&["2606:4700::1"]))).await.unwrap();
        assert!(!check.points);
        assert_eq!(check.addresses, vec![HOST, "2606:4700::1"]);

        let (lookup, _) = resolver(&[("example.com", &[HOST, "not-an-ip"])]);
        assert_eq!(check_domain_dns("example.com", HOST, &lookup, None).await.unwrap().addresses, vec![HOST]);

        let (lookup, calls) = resolver(&[("kmerhosting.com", &[HOST]), ("a.lxc2.kmerhosting.com", &[HOST])]);
        for value in ["kmerhosting.com", "a.lxc2.kmerhosting.com", "127.1", "*.example.com"] {
            assert!(check_domain_dns(value, HOST, &lookup, None).await.is_err());
        }
        assert!(calls.lock().unwrap().is_empty());

        let (lookup, _) = resolver(&[("lxc.kmerhosting.com", &[HOST]), ("example.com", &[HOST])]);
        assert!(check_domain_dns("example.com", "lxc.kmerhosting.com", &lookup, None).await.unwrap().points);
        let (empty, _) = resolver(&[("example.com", &[HOST])]);
        assert_eq!(check_domain_dns("example.com", "missing.invalid", &empty, None).await.unwrap_err().message, "The platform public IPv4 is unavailable");

        let (lookup, _) = resolver(&[("example.com", &["1.1.1.1"]), ("ok.example.com", &[HOST])]);
        assert!(assert_domain_dns_ready("example.com", HOST, &lookup, None).await.unwrap_err().message.contains("found: 1.1.1.1"));
        assert_eq!(assert_domain_dns_ready("ok.example.com", HOST, &lookup, None).await.unwrap().domain, "ok.example.com");
        assert!(assert_domain_dns_ready("ok.example.com", HOST, &lookup, Some(&fixed(&["2606:4700::1"]))).await.unwrap_err().message.contains("AAAA"));

        assert_eq!(domain_dns_target(Some(HOST), &lookup).await.as_deref(), Some(HOST));
        let (named, _) = resolver(&[("host173.example.com", &[HOST])]);
        assert_eq!(domain_dns_target(Some("host173.example.com"), &named).await.as_deref(), Some(HOST));
        assert_eq!(domain_dns_target(Some("missing.example.com"), &named).await, None);
        assert_eq!(domain_dns_target(None, &named).await, None);
    }

    #[test]
    fn rate_limiter() {
        let limiter = RateLimiter::new(60_000, 2, 5, 3);
        let mut now = 1_000;
        assert!(!limiter.limited_at("a", now));
        assert!(!limiter.limited_at("a", now));
        assert!(limiter.limited_at("a", now));
        assert!(!limiter.limited_at("b", now));
        assert!(!limiter.limited_at("c", now));
        assert!(limiter.limited_at("d", now));
        assert!(!limiter.limited_at("b", now));
        assert!(limiter.limited_at("c", now));
        now += 60_000;
        assert!(!limiter.limited_at("d", now));
    }

    #[test]
    fn nginx_routes() {
        let http = render_http_domain_config("example.com", "10.241.35.104", 80, &["www.example.com".to_string()]);
        assert!(http.contains("server_name example.com www.example.com;"));
        assert!(http.contains("proxy_pass http://10.241.35.104:80;"));
        let tls = render_tls_domain_config("example.com", "10.241.35.104", 443, "yts-domain-abc", &[]);
        assert!(tls.contains("proxy_pass https://10.241.35.104:443;\n"));
        assert!(tls.contains("proxy_buffering off;\n    proxy_ssl_server_name on;"));
        assert!(tls.contains("ssl_certificate /etc/letsencrypt/live/yts-domain-abc/fullchain.pem;"));
        assert_eq!(safe_id("ABC-1;rm").unwrap(), "abc-1rm");
        assert!(safe_id(";;").is_err());
    }
}
