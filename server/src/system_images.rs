//! Which systems of the catalog can really be installed. The image servers remove a release at the
//! end of its support, or when a build fails: it is then hidden and refused before anything is
//! erased, and offered again as soon as its image is back.

use std::collections::{BTreeSet, HashSet};
use std::sync::RwLock;
use std::time::Duration;

use serde_json::Value;

use crate::error::{Error, Result};
use crate::reconcile::{FailureCount, ops_alert};
use crate::state::AppState;

const SOURCES: [(&str, &str); 2] = [
    ("ubuntu", "https://cloud-images.ubuntu.com/releases/streams/v1/com.ubuntu.cloud:released:download.json"),
    ("images", "https://images.lxd.canonical.com/streams/v1/images.json"),
];
const CHECK_EVERY: Duration = Duration::from_secs(1800);
/// Checks in a row before the Admin Console is told: a daily build can be late for an hour.
const ALERT_AFTER: u32 = 4;

/// Names of the catalog systems whose image does not exist at the last successful check.
static MISSING: RwLock<BTreeSet<String>> = RwLock::new(BTreeSet::new());

pub fn is_unavailable(distribution: &str) -> bool {
    MISSING.read().unwrap_or_else(|p| p.into_inner()).contains(distribution)
}

pub fn unavailable() -> Vec<String> {
    MISSING.read().unwrap_or_else(|p| p.into_inner()).iter().cloned().collect()
}

/// `<remote>:<alias>` of every container image a source offers for our servers (amd64).
fn offered(remote: &str, source: &Value) -> HashSet<String> {
    let mut aliases = HashSet::new();
    for product in source.get("products").and_then(Value::as_object).into_iter().flat_map(|p| p.values()) {
        if product.get("arch").and_then(Value::as_str) != Some("amd64") {
            continue;
        }
        let complete = product.get("versions").and_then(Value::as_object).into_iter().flat_map(|v| v.values()).any(|version| {
            let has = |kinds: &[&str]| {
                version
                    .get("items")
                    .and_then(Value::as_object)
                    .into_iter()
                    .flat_map(|i| i.values())
                    .any(|item| item.get("ftype").and_then(Value::as_str).is_some_and(|kind| kinds.contains(&kind)))
            };
            has(&["lxd.tar.xz", "lxd_combined.tar.gz"]) && has(&["squashfs", "root.tar.xz"])
        });
        if complete {
            let names = product.get("aliases").and_then(Value::as_str).unwrap_or_default();
            aliases.extend(names.split(',').map(|name| format!("{remote}:{}", name.trim())));
        }
    }
    aliases
}

/// Catalog systems without an image. An answer that would hide half of them is not believed.
fn missing_from(offered: &HashSet<String>) -> Result<BTreeSet<String>> {
    let systems = &crate::catalog::catalog().distributions;
    let missing: BTreeSet<String> = systems.iter().filter(|d| !offered.contains(&d.alias)).map(|d| d.name.clone()).collect();
    if missing.len() * 2 >= systems.len() {
        return Err(Error::msg(format!("{} of {} systems without an image: answer ignored", missing.len(), systems.len())));
    }
    Ok(missing)
}

async fn check(state: &AppState) -> Result<BTreeSet<String>> {
    let mut found = HashSet::new();
    for (remote, url) in SOURCES {
        let response = state.http.get(url).timeout(Duration::from_secs(60)).send().await.and_then(|r| r.error_for_status());
        let source: Value = match response {
            Ok(r) => r.json().await.map_err(|e| Error::msg(e.to_string()))?,
            Err(e) => return Err(Error::msg(e.to_string())),
        };
        found.extend(offered(remote, &source));
    }
    missing_from(&found)
}

/// Checks the images at startup, then every half hour. When a source does not answer, the last
/// known list stays in use.
pub fn start_image_check(state: &AppState) {
    if !state.start_once("image-check") {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        let mut failures = FailureCount::default();
        let mut interval = tokio::time::interval(CHECK_EVERY);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            interval.tick().await;
            let missing = match check(&state).await {
                Ok(missing) => missing,
                Err(e) => {
                    tracing::warn!("System images not checked: {e}");
                    continue;
                }
            };
            for system in &crate::catalog::catalog().distributions {
                let key = format!("image:{}", system.alias);
                let gone = missing.contains(&system.name);
                if gone && failures.failed(&key, ALERT_AFTER) {
                    let text = format!("{} has no image any more: it is hidden from the order pages", system.name);
                    ops_alert(&state, &key, "Offer a system", None, "image_missing", &text, ALERT_AFTER, "failed").await;
                } else if !gone && failures.succeeded(&key, ALERT_AFTER) {
                    let text = format!("{} is available again", system.name);
                    ops_alert(&state, &key, "Offer a system", None, "image_missing", &text, ALERT_AFTER, "recovered").await;
                }
            }
            *MISSING.write().unwrap_or_else(|p| p.into_inner()) = missing;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_complete_amd64_images_count() {
        let items = json!({ "1": { "items": { "a": { "ftype": "lxd.tar.xz" }, "b": { "ftype": "squashfs" } } } });
        let source = json!({ "products": {
            "a": { "arch": "amd64", "aliases": "debian/12/default,debian/12", "versions": items },
            "b": { "arch": "arm64", "aliases": "debian/13", "versions": items },
            "c": { "arch": "amd64", "aliases": "debian/14", "versions": { "1": { "items": { "a": { "ftype": "lxd.tar.xz" } } } } },
        }});
        let found = offered("images", &source);
        assert!(found.contains("images:debian/12"));
        assert!(!found.contains("images:debian/13") && !found.contains("images:debian/14"));
    }

    #[test]
    fn one_missing_system_is_hidden_and_an_empty_answer_ignored() {
        let mut all: HashSet<String> = crate::catalog::catalog().distributions.iter().map(|d| d.alias.clone()).collect();
        assert!(missing_from(&all).unwrap().is_empty());
        all.remove("images:debian/12");
        assert_eq!(missing_from(&all).unwrap().into_iter().collect::<Vec<_>>(), ["Debian 12"]);
        assert!(missing_from(&HashSet::new()).is_err());
    }
}
