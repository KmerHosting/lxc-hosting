//! Install, uninstall and address-change scripts of the app catalog (app-installers.ts).
//!
//! The scripts are kept as files under `data/apps/<slug>/` (written from the TypeScript recipes
//! and checked byte for byte against them in tests/golden/apps). Each file holds the script after
//! the shared prelude; the header with the app's variables is built here. Domains are inserted
//! only after the same SAFE_DOMAIN check, so they can never break out of their quotes.

use std::sync::LazyLock;

use regex::Regex;

use crate::catalog::find_app;
use crate::error::{Error, Result};
use crate::util::shell_quote;

include!(concat!(env!("OUT_DIR"), "/app_scripts.rs"));

pub const APPS_ROOT: &str = "/opt/kmerhosting-apps";
pub const APPS_LOG_DIR: &str = "/var/log/kmerhosting-apps";
const PRELUDE: &str = include_str!("../data/apps/prelude.sh");
const COMPOSE_DIRS: &str = include_str!("../data/apps/compose-dirs.json");
const DOMAIN_MARK: &str = "kmh-app-domain.invalid";
const OLD_DOMAIN_MARK: &str = "kmh-old-domain.invalid";

static SAFE_DOMAIN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z0-9](?:[a-z0-9.-]*[a-z0-9])?$").expect("safe domain"));

fn scripts(slug: &str) -> Option<&'static (&'static str, &'static str, &'static str, &'static str)> {
    APP_SCRIPTS.iter().find(|s| s.0 == slug)
}

pub fn has_recipe(slug: &str) -> bool {
    scripts(slug).is_some()
}

pub fn catalog_slugs_without_recipe(slugs: &[String]) -> Vec<String> {
    slugs.iter().filter(|s| !has_recipe(s)).cloned().collect()
}

fn compose_dir(slug: &str) -> String {
    let dirs: serde_json::Value = serde_json::from_str(COMPOSE_DIRS).unwrap_or_default();
    dirs.get(slug).and_then(|v| v.as_str()).map(str::to_string).unwrap_or_else(|| format!("{APPS_ROOT}/{slug}"))
}

fn header(slug: &str, action: &str, domain: &str) -> Result<String> {
    if !SAFE_DOMAIN.is_match(domain) {
        return Err(Error::msg("Invalid app domain"));
    }
    let app = find_app(slug).ok_or_else(|| Error::msg("Unknown app"))?;
    Ok(format!(
        "#!/bin/sh\nSLUG={}\nVERSION={}\nACTION={action}\nPORT={}\nMINUTES={}\nAPP_DIR={}\nCOMPOSE_DIR={}\nAPP_DOMAIN={}\nAPP_URL={}\n{PRELUDE}",
        shell_quote(&app.slug),
        shell_quote(&app.version),
        app.port,
        app.install_minutes,
        shell_quote(&format!("{APPS_ROOT}/{slug}")),
        shell_quote(&compose_dir(slug)),
        shell_quote(domain),
        shell_quote(&format!("https://{domain}")),
    ))
}

fn known(slug: &str) -> Result<&'static (&'static str, &'static str, &'static str, &'static str)> {
    match (find_app(slug), scripts(slug)) {
        (Some(_), Some(s)) => Ok(s),
        _ => Err(Error::msg("Unknown app")),
    }
}

pub fn build_install_script(slug: &str, domain: &str) -> Result<String> {
    let s = known(slug)?;
    Ok(format!("{}{}", header(slug, "install", domain)?, s.1.replace(DOMAIN_MARK, domain)))
}

pub fn build_uninstall_script(slug: &str, domain: &str) -> Result<String> {
    let s = known(slug)?;
    Ok(format!("{}{}", header(slug, "uninstall", domain)?, s.2.replace(DOMAIN_MARK, domain)))
}

pub fn build_reconfigure_script(slug: &str, domain: &str, previous_domain: &str) -> Result<String> {
    let s = known(slug)?;
    if !SAFE_DOMAIN.is_match(previous_domain) {
        return Err(Error::msg("Invalid app domain"));
    }
    let head = header(slug, "reconfigure", domain)?;
    Ok(format!("{head}{}", s.3.replace(OLD_DOMAIN_MARK, previous_domain).replace(DOMAIN_MARK, domain)))
}

/// Shell that prints the credentials file of an installed app (empty when missing).
pub fn credentials_command(slug: &str) -> Result<String> {
    if find_app(slug).is_none() || !has_recipe(slug) {
        return Err(Error::msg("Unknown app"));
    }
    Ok(format!("cat {APPS_ROOT}/{slug}/credentials.txt 2>/dev/null || true"))
}

/// Shell that prints the end of the app log, used to explain a failure.
pub fn log_tail_command(slug: &str, lines: i64) -> Result<String> {
    if find_app(slug).is_none() {
        return Err(Error::msg("Unknown app"));
    }
    Ok(format!("tail -n {} {APPS_LOG_DIR}/{slug}.log 2>/dev/null || true", lines.clamp(1, 200)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn golden(name: &str) -> String {
        std::fs::read_to_string(format!("{}/tests/golden/apps/{name}", env!("CARGO_MANIFEST_DIR"))).expect("golden")
    }

    #[test]
    fn scripts_match_the_typescript_recipes() {
        for slug in ["wordpress", "supabase", "coolify", "immich"] {
            assert_eq!(build_install_script(slug, "shop.example.com").unwrap(), golden(&format!("{slug}-install.sh")), "{slug}");
            assert_eq!(build_uninstall_script(slug, "a1b2.host173.kmerhosting.com").unwrap(), golden(&format!("{slug}-uninstall.sh")));
            assert_eq!(build_reconfigure_script(slug, "new.example.com", "old.example.org").unwrap(), golden(&format!("{slug}-reconfigure.sh")));
        }
        let commands = [
            credentials_command("wordpress").unwrap(),
            log_tail_command("gitea", 15).unwrap(),
            log_tail_command("gitea", 999).unwrap(),
            log_tail_command("gitea", 0).unwrap(),
        ];
        assert_eq!(format!("{}\n", commands.join("\n")), golden("commands.txt"));
    }

    // tests/app-catalog.test.ts: every catalog app has an installer.
    #[test]
    fn every_catalog_app_has_a_recipe() {
        let slugs: Vec<String> = crate::catalog::catalog().apps.iter().map(|a| a.slug.clone()).collect();
        assert!(catalog_slugs_without_recipe(&slugs).is_empty());
        assert_eq!(APP_SCRIPTS.len(), slugs.len());
    }

    // tests/app-catalog.test.ts: install and uninstall scripts are valid POSIX shell.
    #[test]
    fn scripts_are_valid_posix_shell() {
        use std::io::Write;
        for (slug, ..) in APP_SCRIPTS {
            for script in [
                build_install_script(slug, "3f9a.lxc2.kmerhosting.com").unwrap(),
                build_uninstall_script(slug, "3f9a.lxc2.kmerhosting.com").unwrap(),
                build_reconfigure_script(slug, "3f9a.lxc2.kmerhosting.com", "old.example.org").unwrap(),
            ] {
                let mut child =
                    std::process::Command::new("sh").arg("-n").stdin(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().expect("sh");
                child.stdin.take().unwrap().write_all(script.as_bytes()).unwrap();
                let out = child.wait_with_output().unwrap();
                assert!(out.status.success(), "{slug}: {}", String::from_utf8_lossy(&out.stderr));
            }
        }
    }

    #[test]
    fn domains_are_checked() {
        for bad in ["a'b.com", "x.com; rm -rf /", "UP.com", "-a.com", "a b.com", ""] {
            assert!(build_install_script("wordpress", bad).is_err(), "{bad}");
            assert!(build_reconfigure_script("wordpress", "ok.com", bad).is_err());
        }
        assert!(build_install_script("nope", "ok.com").is_err());
        assert!(credentials_command("nope").is_err());
    }
}
