//! Free KmerHosting subdomains (src/lib/server/subdomains.ts): random lowercase hex labels, 4
//! characters while any 4-character label of the zone is free, then 5, and so on. Labels are kept
//! in yts_subdomain_labels forever, so a removed subdomain is never handed out again.

use crate::config::env;
use crate::db::Db;
use crate::error::{Error, Result};
use crate::params;
use crate::state::AppState;
use crate::util::{num_of, str_of};

pub const MIN_LABEL_LENGTH: u32 = 4;
const MAX_LABEL_LENGTH: u32 = 8;
const RANDOM_TRIES: usize = 24;

fn clean_zone(zone: &str) -> String {
    let z = zone.trim().to_lowercase();
    z.strip_suffix('.').map(str::to_string).unwrap_or(z)
}

/// DNS zone of new generated hostnames (YTS_APP_DOMAIN_ZONE).
pub fn subdomain_zone() -> String {
    clean_zone(&env("YTS_APP_DOMAIN_ZONE").filter(|s| !s.is_empty()).unwrap_or_else(|| "host173.kmerhosting.com".into()))
}

/// Earlier zones (YTS_APP_DOMAIN_LEGACY_ZONES): still generated, no new names there.
pub fn legacy_subdomain_zones() -> Vec<String> {
    std::env::var("YTS_APP_DOMAIN_LEGACY_ZONES")
        .unwrap_or_else(|_| "lxc2.kmerhosting.com".into())
        .split(',')
        .map(clean_zone)
        .filter(|z| !z.is_empty())
        .collect()
}

/// A hostname in a zone of generated names: the configured zone, the legacy zones, or the free
/// zone of any host (`yts_hosts.free_domain`, e.g. host77.kmerhosting.com).
pub fn is_generated_zone_domain(domain: &str) -> bool {
    let name = domain.to_lowercase();
    std::iter::once(subdomain_zone())
        .chain(legacy_subdomain_zones())
        .chain(crate::hosts::cached_free_zones())
        .any(|zone| name == zone || name.ends_with(&format!(".{zone}")))
}

pub fn random_label(length: u32) -> String {
    (0..length).map(|_| char::from(b"0123456789abcdef"[rand::random_range(0..16usize)])).collect()
}

pub fn label_space(length: u32) -> u64 {
    16u64.pow(length)
}

async fn reserve_in_transaction(client: &Db, zone: &str, purpose: &str, instance_id: Option<&str>) -> Result<String> {
    client.query("select pg_advisory_xact_lock(hashtext('yts_subdomain_labels:' || $1))", params![zone]).await?;
    for length in MIN_LABEL_LENGTH..=MAX_LABEL_LENGTH {
        let used =
            client.query("select count(*)::text as count from public.yts_subdomain_labels where zone=$1 and length(label)=$2", params![zone, length]).await?;
        if used.first().map(|r| num_of(r, "count")).unwrap_or(0.0) >= label_space(length) as f64 {
            continue;
        }
        for _ in 0..RANDOM_TRIES {
            let inserted = client
                .query(
                    "insert into public.yts_subdomain_labels (zone,label,purpose,instance_id) values ($1,$2,$3,$4)
         on conflict do nothing returning label",
                    params![zone, random_label(length), purpose, instance_id],
                )
                .await?;
            if let Some(row) = inserted.first() {
                return Ok(str_of(row, "label").to_string());
            }
        }
        // The length is nearly full: pick a random free label among the remaining ones.
        let free = client
            .query(
                "select lpad(to_hex(n), $2::integer, '0') as label
       from generate_series(0, $3::bigint - 1) as n
       where not exists (
         select 1 from public.yts_subdomain_labels l
         where l.zone=$1 and l.label=lpad(to_hex(n), $2::integer, '0')
       )
       order by random() limit 1",
                params![zone, length, label_space(length)],
            )
            .await?;
        if let Some(row) = free.first() {
            let label = str_of(row, "label").to_string();
            client
                .query(
                    "insert into public.yts_subdomain_labels (zone,label,purpose,instance_id) values ($1,$2,$3,$4)",
                    params![zone, &label, purpose, instance_id],
                )
                .await?;
            return Ok(label);
        }
    }
    Err(Error::msg("No free subdomain is available"))
}

/// Reserves a new label and returns the full hostname, inside `client`'s transaction when given.
/// The zone is the free zone of the server's host (host77.kmerhosting.com for a server on host77).
pub async fn reserve_subdomain(state: &AppState, purpose: &str, instance_id: Option<&str>, client: Option<&Db>) -> Result<String> {
    let zone = match instance_id {
        Some(id) => crate::hosts::for_instance_id(&state.db, id).await?.free_zone(),
        None => subdomain_zone(),
    };
    if let Some(client) = client {
        return Ok(format!("{}.{zone}", reserve_in_transaction(client, &zone, purpose, instance_id).await?));
    }
    let own = state.db.connect_client().await?;
    own.begin().await?;
    match reserve_in_transaction(&own, &zone, purpose, instance_id).await {
        Ok(label) => {
            own.commit().await?;
            Ok(format!("{label}.{zone}"))
        }
        Err(e) => {
            own.rollback().await;
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // tests/subdomain-zones.test.ts (defaults, with YTS_APP_DOMAIN_* unset)
    #[test]
    fn generated_zones() {
        if std::env::var("YTS_APP_DOMAIN_ZONE").is_ok() || std::env::var("YTS_APP_DOMAIN_LEGACY_ZONES").is_ok() {
            return;
        }
        assert_eq!(subdomain_zone(), "host173.kmerhosting.com");
        assert_eq!(legacy_subdomain_zones(), vec!["lxc2.kmerhosting.com"]);
        assert!(is_generated_zone_domain("3f9a.host173.kmerhosting.com"));
        assert!(is_generated_zone_domain("3F9A.LXC2.kmerhosting.com"));
        assert!(!is_generated_zone_domain("3f9axlxc2.kmerhosting.com"));
        assert!(!is_generated_zone_domain("example.com"));
        let label = random_label(4);
        assert!(label.len() == 4 && label.bytes().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
        assert_eq!(label_space(4), 65_536);
    }
}
