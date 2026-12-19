//! Sign-in attempts as one journald line each (KmerHosting/kmerhosting-supabase#44):
//! `KH-LOGIN service=lxc-panel result=failure ip=198.51.100.7 user=... reason=... entry=lxc-panel:/api/auth/kmerhosting`
//! `entry` is the path the attempt came in by (service + request path).
//! The host's login collector reads these lines from the journal, counts them per hour and sends
//! the counters to the central login-attempt journal. Nothing else reads them.

use axum::http::HeaderMap;

/// Keeps a value on one token: no spaces, quotes or control characters, at most 120 characters.
fn token(value: &str) -> String {
    let cleaned: String = value.chars().filter(|c| c.is_ascii_graphic() && *c != '"' && *c != '=').take(120).collect();
    if cleaned.is_empty() { "-".to_string() } else { cleaned }
}

/// The client address set by nginx (X-Real-IP), or "unknown".
pub fn client_ip(headers: &HeaderMap) -> String {
    headers.get("x-real-ip").and_then(|v| v.to_str().ok()).map(str::trim).filter(|v| !v.is_empty()).unwrap_or("unknown").to_string()
}

pub fn line(service: &str, success: bool, ip: &str, user: &str, reason: &str, entry: &str) -> String {
    format!(
        "KH-LOGIN service={} result={} ip={} user={} reason={} entry={}",
        token(service),
        if success { "success" } else { "failure" },
        token(ip),
        token(user),
        token(reason),
        token(entry)
    )
}

pub fn record(service: &str, success: bool, ip: &str, user: &str, reason: &str, entry: &str) {
    tracing::info!(target: "kh_login", "{}", line(service, success, ip, user, reason, entry));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_parseable_line() {
        assert_eq!(
            line("lxc-panel", false, "198.51.100.7", "a b\"c@x.y", "", "lxc-panel:/api/auth/kmerhosting"),
            "KH-LOGIN service=lxc-panel result=failure ip=198.51.100.7 user=abc@x.y reason=- entry=lxc-panel:/api/auth/kmerhosting"
        );
        let mut headers = HeaderMap::new();
        assert_eq!(client_ip(&headers), "unknown");
        headers.insert("x-real-ip", " 203.0.113.4 ".parse().unwrap());
        assert_eq!(client_ip(&headers), "203.0.113.4");
    }
}
