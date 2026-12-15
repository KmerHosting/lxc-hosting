//! The catalog shared with the interface (web/src/data/*.ts, exported to data/catalog.json by
//! web/scripts/export-catalog.ts): plans, Linux systems, extra port ranges, apps and database
//! engines, with the helper functions of those files.

use std::sync::LazyLock;

use serde::Deserialize;
use serde_json::Value;

#[derive(Debug, Clone, Deserialize)]
pub struct Plan {
    pub code: String,
    pub name: String,
    pub price: f64,
    pub vcpu: u32,
    pub ports: u32,
    pub snapshots: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Distribution {
    pub name: String,
    pub alias: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FreeVps {
    pub out_of_stock: bool,
    pub renew_window_days: u32,
    pub keep_stopped_days: u32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtraPorts {
    pub base: i64,
    pub slot: i64,
    pub last: i64,
    pub custom_plan_ports: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogApp {
    pub slug: String,
    pub name: String,
    pub provider: String,
    pub category: String,
    pub description: String,
    pub version: String,
    pub license: String,
    pub website: String,
    pub method: String,
    pub port: u16,
    pub disk_gb: f64,
    pub min_ram_mb: f64,
    pub recommended_ram_mb: f64,
    pub families: Vec<String>,
    pub install_minutes: u64,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanResources {
    pub ram_mb: f64,
    pub disk_gb: f64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DatabaseEngine {
    pub slug: String,
    pub name: String,
    pub version: String,
    pub versions: Option<Vec<String>>,
    pub min_plan: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DatabasePlan {
    pub code: String,
    pub name: String,
    pub ram_mb: u32,
    pub disk_gb: u32,
    pub vcpu: u32,
    pub price: f64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    pub plans: Vec<Plan>,
    pub distributions: Vec<Distribution>,
    pub free_vps: FreeVps,
    pub managed_price_multiplier: f64,
    pub extra_ports: ExtraPorts,
    pub apps: Vec<CatalogApp>,
    pub app_address_update: std::collections::BTreeMap<String, String>,
    pub plan_resources: indexmap_like::OrderedResources,
    pub os_reserved_gb: f64,
    pub database_engines: Vec<DatabaseEngine>,
    pub database_plans: Vec<DatabasePlan>,
    pub database_hostname: String,
    pub daily_backups_kept: u32,
    pub manual_backups_kept: u32,
}

/// PLAN_RESOURCES keeps its key order (smallest plan first), which smallestSafePlan relies on.
pub mod indexmap_like {
    use super::PlanResources;
    use serde::{Deserialize, Deserializer};

    #[derive(Debug, Clone)]
    pub struct OrderedResources(pub Vec<(String, PlanResources)>);

    impl<'de> Deserialize<'de> for OrderedResources {
        fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
            let map = serde_json::Map::<String, serde_json::Value>::deserialize(d)?;
            let mut out = Vec::new();
            for (k, v) in map {
                let r: PlanResources = serde_json::from_value(v).map_err(serde::de::Error::custom)?;
                out.push((k, r));
            }
            Ok(OrderedResources(out))
        }
    }
}

pub static CATALOG: LazyLock<Catalog> = LazyLock::new(|| serde_json::from_str(include_str!("../data/catalog.json")).expect("data/catalog.json"));

/// The raw catalog JSON (served to tests and tools).
pub fn raw() -> Value {
    serde_json::from_str(include_str!("../data/catalog.json")).unwrap_or(Value::Null)
}

pub fn catalog() -> &'static Catalog {
    &CATALOG
}

/// LXD image alias of a distribution name.
pub fn distro_alias(name: &str) -> Option<&'static str> {
    CATALOG.distributions.iter().find(|d| d.name == name).map(|d| d.alias.as_str())
}

pub fn is_supported_distribution(name: &str) -> bool {
    distro_alias(name).is_some()
}

pub fn find_plan(code: &str) -> Option<&'static Plan> {
    CATALOG.plans.iter().find(|p| p.code == code)
}

/// `^custom-[0-9a-f]{8}$`: plans built for one customer in the admin console.
pub fn is_custom_plan(code: Option<&str>) -> bool {
    let Some(code) = code else { return false };
    let Some(rest) = code.strip_prefix("custom-") else { return false };
    rest.len() == 8 && rest.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

/// Number of extra ports a plan includes. The Free VPS and unknown plans have none.
pub fn extra_port_count(code: Option<&str>) -> i64 {
    if is_custom_plan(code) {
        return CATALOG.extra_ports.custom_plan_ports;
    }
    code.and_then(find_plan).map(|p| p.ports as i64).unwrap_or(0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct ExtraPortRange {
    pub start: i64,
    pub end: i64,
    pub count: i64,
}

/// The extra ports of a server follow from its SSH port: slot n owns BASE + n * SLOT and the next
/// SLOT - 1 ports.
pub fn extra_port_range(code: Option<&str>, ssh_port: Option<i64>, ssh_port_start: Option<i64>) -> Option<ExtraPortRange> {
    let count = extra_port_count(code);
    let (ssh_port, start_port) = (ssh_port?, ssh_port_start?);
    if count <= 0 {
        return None;
    }
    let slot = ssh_port - start_port;
    if slot < 0 {
        return None;
    }
    let p = &CATALOG.extra_ports;
    let start = p.base + slot * p.slot;
    let end = start + count.min(p.slot) - 1;
    if end > p.last {
        return None;
    }
    Some(ExtraPortRange { start, end, count: end - start + 1 })
}

/// `Math.round(x)` of JavaScript.
pub fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

pub fn managed_monthly_price(monthly: f64, managed: bool) -> f64 {
    let m = if managed { CATALOG.managed_price_multiplier } else { 1.0 };
    js_round((monthly * m + f64::EPSILON) * 100.0) / 100.0
}

pub fn billing_total(monthly: f64, months: i64, managed: bool) -> f64 {
    let m = if managed { CATALOG.managed_price_multiplier } else { 1.0 };
    js_round((monthly * months as f64 * m + f64::EPSILON) * 100.0) / 100.0
}

pub fn is_billing_months(m: i64) -> bool {
    matches!(m, 1 | 3 | 6 | 12)
}

pub fn find_app(slug: &str) -> Option<&'static CatalogApp> {
    CATALOG.apps.iter().find(|a| a.slug == slug)
}

/// Linux family of a catalog distribution, from its LXD image alias.
pub fn distro_family(distribution: &str) -> Option<&'static str> {
    let alias = distro_alias(distribution).unwrap_or("");
    let after = |p: &str| alias.strip_prefix(p);
    if alias.starts_with("ubuntu:") {
        return Some("ubuntu");
    }
    if matches!(after("images:debian/"), Some("11" | "12" | "13")) {
        return Some("debian");
    }
    if ["images:rockylinux/", "images:almalinux/", "images:centos/", "images:oracle/"].iter().any(|p| alias.starts_with(p)) {
        return Some("rhel");
    }
    if alias.starts_with("images:fedora/") {
        return Some("fedora");
    }
    if alias.starts_with("images:alpine/3.") {
        return Some("alpine");
    }
    if alias.starts_with("images:amazonlinux/") {
        return Some("amazon");
    }
    if alias.starts_with("images:opensuse/") {
        return Some("suse");
    }
    if alias == "images:archlinux" {
        return Some("arch");
    }
    if alias.starts_with("images:mint/") {
        return Some("mint");
    }
    None
}

pub fn app_supports_distribution(app: &CatalogApp, distribution: &str) -> bool {
    distro_family(distribution).is_some_and(|f| app.families.iter().any(|x| x == f))
}

pub fn plan_resources(code: &str) -> Option<PlanResources> {
    CATALOG.plan_resources.0.iter().find(|(c, _)| c == code).map(|(_, r)| *r)
}

/// "safe" | "tight" | "blocked" (appFit).
pub fn app_fit(app: &CatalogApp, ram_mb: f64, disk_gb: f64, free_disk_gb: Option<f64>) -> &'static str {
    let available = match free_disk_gb {
        Some(f) if f.is_finite() => f,
        _ => disk_gb - CATALOG.os_reserved_gb,
    };
    if ram_mb < app.min_ram_mb || available < app.disk_gb {
        return "blocked";
    }
    if ram_mb < app.recommended_ram_mb || available < app.disk_gb * 2.0 {
        return "tight";
    }
    "safe"
}

pub fn app_address_update(slug: &str) -> &'static str {
    CATALOG.app_address_update.get(slug).map(String::as_str).unwrap_or("manual")
}

pub fn find_engine(slug: &str) -> Option<&'static DatabaseEngine> {
    CATALOG.database_engines.iter().find(|e| e.slug == slug)
}

pub fn engine_versions(engine: &DatabaseEngine) -> Vec<String> {
    match &engine.versions {
        Some(v) if !v.is_empty() => v.clone(),
        _ => vec![engine.version.clone()],
    }
}

pub fn find_database_plan(code: &str) -> Option<&'static DatabasePlan> {
    CATALOG.database_plans.iter().find(|p| p.code == code)
}

fn plan_rank(code: &str) -> i64 {
    CATALOG.database_plans.iter().position(|p| p.code == code).map(|i| i as i64).unwrap_or(-1)
}

pub fn engine_fits_plan(engine: &DatabaseEngine, plan: &str) -> bool {
    plan_rank(plan) >= plan_rank(&engine.min_plan)
}

/// `^[a-z][a-z0-9_]{2,30}$`.
pub fn is_database_name(value: &str) -> bool {
    let b = value.as_bytes();
    (3..=31).contains(&b.len()) && b[0].is_ascii_lowercase() && b[1..].iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_loads() {
        assert_eq!(CATALOG.plans.len(), 7);
        assert_eq!(distro_alias("Ubuntu 24.04 LTS"), Some("ubuntu:24.04"));
        assert!(find_app("wordpress").is_some());
        assert_eq!(plan_resources("t1g").unwrap().ram_mb, 1024.0);
    }

    #[test]
    fn prices_round_like_javascript() {
        assert_eq!(billing_total(1.99, 3, false), 5.97);
        assert_eq!(billing_total(1.99, 1, true), 2.39);
        assert_eq!(managed_monthly_price(4.99, true), 5.99);
        assert_eq!(billing_total(14.99, 12, false), 179.88);
    }

    #[test]
    fn custom_plans_and_ports() {
        assert!(is_custom_plan(Some("custom-0a1b2c3d")));
        assert!(!is_custom_plan(Some("custom-0A1B2C3D")));
        assert!(!is_custom_plan(None));
        assert_eq!(extra_port_count(Some("custom-0a1b2c3d")), 30);
        assert_eq!(extra_port_count(Some("free")), 0);
    }

    #[test]
    fn database_names() {
        assert!(is_database_name("app_db1"));
        assert!(!is_database_name("ab"));
        assert!(!is_database_name("1abc"));
        assert!(!is_database_name("Abc"));
    }
}
