//! Settings from the environment. Like ecosystem.config.cjs did for PM2, the `.env` file of the
//! working directory (the application directory) is read at startup and its values win over the
//! process environment.

use std::path::Path;

/// Parses a `.env` file the way ecosystem.config.cjs did: `KEY=value` lines, `#` comments, one
/// leading and one trailing quote removed from the value.
pub fn parse_env_file(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| {
            let value = line.trim();
            if value.is_empty() || value.starts_with('#') || !value.contains('=') {
                return None;
            }
            let index = value.find('=')?;
            let mut v = &value[index + 1..];
            if v.starts_with('\'') || v.starts_with('"') {
                v = &v[1..];
            }
            if v.ends_with('\'') || v.ends_with('"') {
                v = &v[..v.len() - 1];
            }
            Some((value[..index].to_string(), v.to_string()))
        })
        .collect()
}

/// Loads `<dir>/.env` into the process environment (its values override). Called once at startup,
/// before any thread is started.
pub fn load_env_file(dir: &Path) {
    let Ok(text) = std::fs::read_to_string(dir.join(".env")) else { return };
    for (key, value) in parse_env_file(&text) {
        if key.is_empty() || key.contains('\0') || value.contains('\0') {
            continue;
        }
        // SAFETY: called from main before the runtime and any other thread start.
        unsafe { std::env::set_var(key, value) };
    }
}

static TEST_MODE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Turns test mode on for the whole process (commands run by lxd.rs and databases.rs check it).
/// Set once at start-up by `serve` and the terminal gateway; never turned off.
pub fn enable_test_mode() {
    TEST_MODE.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// Whether the process runs as a test copy (YTS_TEST_MODE=true).
pub fn test_mode() -> bool {
    TEST_MODE.load(std::sync::atomic::Ordering::SeqCst)
}

/// A variable from the environment, None when unset or empty (`process.env.X || ...`).
pub fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

pub fn env_or(name: &str, default: &str) -> String {
    env(name).unwrap_or_else(|| default.to_string())
}

pub const DEFAULT_CENTRAL_BASE: &str = "https://igihzeyfgwhnuiflamvn.supabase.co/functions/v1";

#[derive(Debug, Clone)]
pub struct Config {
    pub host: String,
    pub port: u16,
    pub database_url: Option<String>,
    pub pg_host: Option<String>,
    pub pg_port: u16,
    pub pg_database: String,
    pub pg_user: String,
    pub pg_password: Option<String>,
    /// A second address of the same database, used when the first one can't be reached. The direct
    /// address only has IPv6; Supabase's session pooler also answers over IPv4 (its user name is
    /// `<user>.<project ref>`). The password and the database are the same.
    pub pg_fallback_host: Option<String>,
    pub pg_fallback_user: Option<String>,
    /// PGSSLMODE=disable (local development only; production always uses TLS as before).
    pub pg_ssl_disabled: bool,
    pub session_secret: Option<String>,
    pub terminal_secret: Option<String>,
    pub terminal_port: u16,
    /// KMERHOSTING_GATEWAY_SECRET: shared with the dash's API gateway (at least 32 characters).
    pub gateway_secret: Option<String>,
    pub public_origin: Option<String>,
    /// KMERHOSTING_ADMIN_API_SECRET: shared with the admin console backend (admin-data-tools) for
    /// the signed /api/admin routes (at least 32 characters; shorter or unset turns them off).
    pub admin_api_secret: Option<String>,
    /// YTS_ADMIN_ORIGIN: the admin console origin the terminal gateway accepts for admin tickets.
    pub admin_origin: Option<String>,
    pub app_url: Option<String>,
    /// YTS_TEST_MODE=true: a test copy on the production database (DEPLOY-TEST.md). No background
    /// workers, no change through the API, no LXD or host command that changes anything, emails
    /// only logged.
    pub test_mode: bool,
    /// Directory of the built web interface served from disk when present (else the embedded one).
    pub web_dir: Option<String>,
}

impl Config {
    pub fn from_env() -> Config {
        Config {
            host: env_or("HOST", "127.0.0.1"),
            port: env("PORT").and_then(|p| p.parse().ok()).unwrap_or(3050),
            database_url: env("DATABASE_URL"),
            pg_host: env("PGHOST"),
            pg_port: env("PGPORT").and_then(|p| p.parse().ok()).unwrap_or(5432),
            pg_database: env_or("PGDATABASE", "postgres"),
            pg_user: env_or("PGUSER", "postgres"),
            pg_password: std::env::var("PGPASSWORD").ok(),
            pg_fallback_host: env("PGFALLBACKHOST"),
            pg_fallback_user: env("PGFALLBACKUSER"),
            pg_ssl_disabled: env("PGSSLMODE").as_deref() == Some("disable"),
            session_secret: env("YTS_SESSION_SECRET"),
            terminal_secret: env("YTS_TERMINAL_SECRET"),
            terminal_port: env("YTS_TERMINAL_PORT").and_then(|p| p.parse().ok()).unwrap_or(3051),
            gateway_secret: env("KMERHOSTING_GATEWAY_SECRET"),
            public_origin: env("YTS_PUBLIC_ORIGIN"),
            admin_api_secret: env("KMERHOSTING_ADMIN_API_SECRET"),
            admin_origin: env("YTS_ADMIN_ORIGIN"),
            app_url: env("APP_URL"),
            test_mode: env("YTS_TEST_MODE").as_deref() == Some("true"),
            web_dir: env("LXC_WEB_DIR"),
        }
    }

    /// A configuration for unit tests (no database, fixed secrets).
    pub fn for_tests() -> Config {
        Config {
            host: "127.0.0.1".into(),
            port: 0,
            database_url: None,
            pg_host: Some("localhost".into()),
            pg_port: 5432,
            pg_database: "postgres".into(),
            pg_user: "postgres".into(),
            pg_password: None,
            pg_fallback_host: None,
            pg_fallback_user: None,
            pg_ssl_disabled: true,
            session_secret: Some("test-session-secret".into()),
            terminal_secret: Some("test-terminal-secret".into()),
            terminal_port: 3051,
            gateway_secret: Some("test-gateway-secret-test-gateway-secret".into()),
            public_origin: Some("https://lxc.example.com".into()),
            admin_api_secret: Some("test-admin-api-secret-test-admin-api-secret".into()),
            admin_origin: Some("https://admin.example.com".into()),
            app_url: Some("https://lxc.example.com".into()),
            test_mode: false,
            web_dir: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_file_parsing_matches_ecosystem() {
        let parsed = parse_env_file("# c\nA=1\n B = x \nC=\"quoted\"\nD='a=b'\nnoequals\n\nE=");
        assert_eq!(
            parsed,
            vec![("A".into(), "1".into()), ("B ".into(), " x".into()), ("C".into(), "quoted".into()), ("D".into(), "a=b".into()), ("E".into(), "".into()),]
        );
    }
}
