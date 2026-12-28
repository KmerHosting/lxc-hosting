//! Project slugs: the name of a project's containers (and, for the projects of before own domains,
//! of its free address `<slug>.<host free zone>`), lowercase [a-z0-9], 4 characters while any 4-character
//! slug is free, then 5, and so on. A slug is unused when it is not reserved, not in
//! `yts_subdomain_labels` for the zone (VPS free domains live there too), not an Instant Deploy
//! slug on any host, and not a server_name of an nginx site on the host. The slug is then kept in
//! `yts_subdomain_labels` (purpose `instant`) forever, like VPS labels, so it is never reused.

use std::collections::HashSet;

use crate::db::Db;
use crate::error::Result;
use crate::hosts::Host;
use crate::params;
use crate::util::{num_of, str_of};

pub const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
pub const MIN_LENGTH: u32 = 4;
pub const MAX_LENGTH: u32 = 12;
const RANDOM_TRIES: usize = 64;

/// Names that look official or are used by the platform.
pub const RESERVED: &[&str] = &[
    "www",
    "api",
    "app",
    "apps",
    "mail",
    "smtp",
    "imap",
    "pop3",
    "admin",
    "dash",
    "root",
    "test",
    "demo",
    "host",
    "hosts",
    "blog",
    "shop",
    "docs",
    "help",
    "news",
    "status",
    "cdn",
    "static",
    "assets",
    "login",
    "auth",
    "oauth",
    "sso",
    "pay",
    "billing",
    "panel",
    "cpanel",
    "webmail",
    "ftp",
    "sftp",
    "ns1",
    "ns2",
    "ns3",
    "dns",
    "mx",
    "vpn",
    "proxy",
    "lxc",
    "kmer",
    "kmerh",
    "support",
    "secure",
    "account",
    "portal",
    "deploy",
    "instant",
    "null",
    "undefined",
];

pub fn space(length: u32) -> u64 {
    36u64.saturating_pow(length)
}

pub fn random_slug(length: u32) -> String {
    (0..length).map(|_| char::from(ALPHABET[rand::random_range(0..ALPHABET.len())])).collect()
}

pub fn is_valid_slug(slug: &str) -> bool {
    (MIN_LENGTH as usize..=MAX_LENGTH as usize).contains(&slug.len()) && slug.bytes().all(|c| ALPHABET.contains(&c))
}

pub fn is_reserved(slug: &str) -> bool {
    RESERVED.contains(&slug)
}

/// The first length that still has free slugs, given how many slugs of each length are used.
pub fn first_open_length(used: impl Fn(u32) -> u64) -> Option<u32> {
    (MIN_LENGTH..=MAX_LENGTH).find(|&len| used(len) < space(len))
}

/// Picks a slug: random tries at the first open length; when they all hit used slugs (the length
/// is nearly full), the next lengths. `taken` says whether a candidate is already used.
pub fn pick(used: impl Fn(u32) -> u64, mut taken: impl FnMut(&str) -> bool, mut random: impl FnMut(u32) -> String) -> Option<String> {
    let start = first_open_length(&used)?;
    for len in start..=MAX_LENGTH {
        if used(len) >= space(len) {
            continue;
        }
        for _ in 0..RANDOM_TRIES {
            let candidate = random(len);
            if is_valid_slug(&candidate) && !is_reserved(&candidate) && !taken(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

/// server_name values of the nginx sites enabled on a host (lowercase).
pub async fn nginx_server_names(host: &Host) -> HashSet<String> {
    let (_, enabled) = host.nginx_dirs();
    let mut names = HashSet::new();
    for file in host.list_dir(&enabled).await {
        let content = host.read_file(&format!("{enabled}/{file}")).await.ok().flatten().unwrap_or_default();
        for line in content.lines() {
            let line = line.trim();
            if let Some(rest) = line.strip_prefix("server_name") {
                for name in rest.trim_end_matches(';').split_whitespace() {
                    names.insert(name.trim_end_matches(';').to_lowercase());
                }
            }
        }
    }
    names
}

/// Reserves a slug for `zone` inside `client`'s transaction (same advisory lock as VPS labels).
pub async fn reserve(client: &Db, zone: &str, nginx_names: &HashSet<String>) -> Result<String> {
    client.query("select pg_advisory_xact_lock(hashtext('yts_subdomain_labels:' || $1))", params![zone]).await?;
    let counts = client
        .query("select length(label) as len, count(*)::text as count from public.yts_subdomain_labels where zone=$1 group by length(label)", params![zone])
        .await?;
    let used = |len: u32| counts.rows.iter().find(|r| num_of(r, "len") as u32 == len).map(|r| num_of(r, "count") as u64).unwrap_or(0);
    // Candidates are checked against the database in batches: draw them first, then ask once.
    for _round in 0..4 {
        let mut drawn: Vec<String> = Vec::new();
        let picked = pick(
            used,
            |c| {
                let fqdn = format!("{c}.{zone}");
                if nginx_names.contains(&fqdn) || drawn.iter().any(|d| d == c) {
                    return true;
                }
                drawn.push(c.to_string());
                drawn.len() < 16
            },
            random_slug,
        );
        if let Some(last) = picked {
            drawn.push(last);
        }
        let free = client
            .query(
                "select c.slug from unnest($1::text[]) as c(slug)
                  where not exists (select 1 from public.yts_subdomain_labels l where l.zone=$2 and l.label=c.slug)
                    and not exists (select 1 from public.instant_projects p where p.slug=c.slug)
                  limit 1",
                params![crate::db::P::array(&drawn), zone],
            )
            .await?;
        if let Some(row) = free.first() {
            let slug = str_of(row, "slug").to_string();
            client.query("insert into public.yts_subdomain_labels (zone,label,purpose) values ($1,$2,'instant')", params![zone, &slug]).await?;
            return Ok(slug);
        }
    }
    Err(crate::error::Error::msg("No free Instant Deploy slug is available"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_are_lowercase_alphanumeric_of_four() {
        for _ in 0..200 {
            let s = random_slug(4);
            assert!(is_valid_slug(&s), "{s}");
        }
        assert!(!is_valid_slug("AB12"));
        assert!(!is_valid_slug("ab-1"));
        assert!(!is_valid_slug("abc"));
        assert_eq!(space(4), 1_679_616);
    }

    #[test]
    fn rolls_over_from_four_to_five_when_four_is_full() {
        assert_eq!(first_open_length(|_| 0), Some(4));
        assert_eq!(first_open_length(|len| if len == 4 { space(4) } else { 0 }), Some(5));
        assert_eq!(first_open_length(|len| if len <= 5 { space(len) } else { 0 }), Some(6));
        assert_eq!(first_open_length(space), None);
        let s = pick(|len| if len == 4 { space(4) } else { 3 }, |_| false, random_slug).unwrap();
        assert_eq!(s.len(), 5);
    }

    #[test]
    fn a_nearly_full_length_moves_on_to_the_next() {
        // Every 4-character candidate is taken although the counter says one is left.
        let s = pick(|len| if len == 4 { space(4) - 1 } else { 0 }, |c| c.len() == 4, random_slug).unwrap();
        assert_eq!(s.len(), 5);
    }

    #[test]
    fn taken_and_reserved_slugs_are_skipped() {
        let mut queue = vec!["admin".to_string(), "used".to_string(), "free".to_string()].into_iter();
        let s = pick(|_| 0, |c| c == "used", |_| queue.next().unwrap_or_else(|| "zzzz".into()));
        assert_eq!(s.as_deref(), Some("free"));
        assert!(is_reserved("www") && is_reserved("admin"));
    }
}
