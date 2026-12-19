//! Short-lived signed tickets for the web terminal (src/lib/server/terminal-ticket.ts). The
//! terminal gateway verifies them again (terminal.rs).

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TerminalTicketPayload {
    pub user_id: String,
    pub instance_id: String,
    pub lxd_name: String,
    /// Linux account the shell runs as; absent means root.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    /// Set only on tickets issued to a KmerHosting administrator from the admin console: the
    /// admin's user id. The terminal gateway accepts the admin console origin only for these.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub admin: Option<String>,
    pub nonce: String,
    pub exp: i64,
}

/// `^[a-z_][a-z0-9_-]{0,31}$`, applied by both the web app and the gateway.
pub fn is_linux_user_name(value: &str) -> bool {
    let b = value.as_bytes();
    if b.is_empty() || b.len() > 32 {
        return false;
    }
    (b[0].is_ascii_lowercase() || b[0] == b'_') && b[1..].iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_' || *c == b'-')
}

fn is_lxd_name(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

fn mac(secret: &str, encoded: &str) -> String {
    let mut m = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("hmac key");
    m.update(encoded.as_bytes());
    URL_SAFE_NO_PAD.encode(m.finalize().into_bytes())
}

/// Creates a ticket valid for 60 seconds. Errors when the secret is missing or the user is invalid.
pub fn create_terminal_ticket(
    secret: Option<&str>,
    user_id: &str,
    instance_id: &str,
    lxd_name: &str,
    user: Option<&str>,
) -> Result<(String, TerminalTicketPayload), String> {
    issue(secret, user_id, instance_id, lxd_name, user, None)
}

/// A root ticket for an administrator (admin console). `user_id` stays the instance owner so the
/// ticket row and events keep their owner; `admin_id` marks who opened it.
pub fn create_admin_terminal_ticket(
    secret: Option<&str>,
    owner_id: &str,
    instance_id: &str,
    lxd_name: &str,
    admin_id: &str,
) -> Result<(String, TerminalTicketPayload), String> {
    if admin_id.is_empty() {
        return Err("Missing administrator".into());
    }
    issue(secret, owner_id, instance_id, lxd_name, None, Some(admin_id))
}

fn issue(
    secret: Option<&str>,
    user_id: &str,
    instance_id: &str,
    lxd_name: &str,
    user: Option<&str>,
    admin: Option<&str>,
) -> Result<(String, TerminalTicketPayload), String> {
    if let Some(u) = user
        && !is_linux_user_name(u)
    {
        return Err("Invalid Linux user name".into());
    }
    let secret = secret.ok_or_else(|| "Missing YTS_TERMINAL_SECRET".to_string())?;
    let nonce: [u8; 18] = rand::random();
    let payload = TerminalTicketPayload {
        user_id: user_id.to_string(),
        instance_id: instance_id.to_string(),
        lxd_name: lxd_name.to_string(),
        user: user.map(str::to_string),
        admin: admin.map(str::to_string),
        nonce: URL_SAFE_NO_PAD.encode(nonce),
        exp: chrono::Utc::now().timestamp() + 60,
    };
    let encoded = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&payload).map_err(|e| e.to_string())?);
    let signature = mac(secret, &encoded);
    Ok((format!("yts-terminal.{encoded}.{signature}"), payload))
}

/// Verifies a ticket: prefix, signature, fields and expiry.
pub fn verify_terminal_ticket(secret: Option<&str>, token: &str, now: i64) -> Option<TerminalTicketPayload> {
    let secret = secret?;
    let mut parts = token.split('.');
    if parts.next()? != "yts-terminal" {
        return None;
    }
    let encoded = parts.next().filter(|s| !s.is_empty())?;
    let received = parts.next().filter(|s| !s.is_empty())?;
    if !crate::session::safe_equal(received, &mac(secret, encoded)) {
        return None;
    }
    let bytes = URL_SAFE_NO_PAD.decode(encoded.trim_end_matches('=')).ok()?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let s = |k: &str| value.get(k).and_then(|v| v.as_str()).filter(|v| !v.is_empty()).map(str::to_string);
    let payload = TerminalTicketPayload {
        nonce: s("nonce")?,
        user_id: s("userId")?,
        instance_id: s("instanceId")?,
        lxd_name: value.get("lxdName").and_then(|v| v.as_str()).filter(|v| is_lxd_name(v))?.to_string(),
        user: match value.get("user") {
            None => None,
            Some(serde_json::Value::String(u)) if is_linux_user_name(u) => Some(u.clone()),
            Some(_) => return None,
        },
        admin: match value.get("admin") {
            None => None,
            Some(serde_json::Value::String(a)) if !a.is_empty() && a.len() <= 64 => Some(a.clone()),
            Some(_) => return None,
        },
        exp: value.get("exp").and_then(|v| v.as_f64())? as i64,
    };
    if payload.exp < now {
        return None;
    }
    Some(payload)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_user_names() {
        assert!(is_linux_user_name("root"));
        assert!(is_linux_user_name("_svc-1"));
        assert!(!is_linux_user_name("Root"));
        assert!(!is_linux_user_name("1abc"));
        assert!(!is_linux_user_name("a;rm"));
        assert!(!is_linux_user_name(&"a".repeat(33)));
        assert!(is_linux_user_name(&"a".repeat(32)));
    }

    #[test]
    fn tickets_round_trip_and_reject_tampering() {
        let now = chrono::Utc::now().timestamp();
        let (token, payload) = create_terminal_ticket(Some("k"), "u", "i", "abc123", Some("deploy")).unwrap();
        assert_eq!(verify_terminal_ticket(Some("k"), &token, now), Some(payload.clone()));
        assert!(verify_terminal_ticket(Some("other"), &token, now).is_none());
        assert!(verify_terminal_ticket(Some("k"), &token, now + 120).is_none());
        assert!(verify_terminal_ticket(None, &token, now).is_none());
        assert!(create_terminal_ticket(Some("k"), "u", "i", "abc", Some("bad user")).is_err());
        let (root, p) = create_terminal_ticket(Some("k"), "u", "i", "abc", None).unwrap();
        assert!(p.user.is_none());
        assert!(!root.contains("\"user\""));
    }

    #[test]
    fn admin_tickets_carry_the_admin_and_stay_signed() {
        let now = chrono::Utc::now().timestamp();
        let (token, payload) = create_admin_terminal_ticket(Some("k"), "owner", "i", "abc", "admin-1").unwrap();
        assert_eq!(payload.admin.as_deref(), Some("admin-1"));
        assert!(payload.user.is_none());
        assert_eq!(verify_terminal_ticket(Some("k"), &token, now), Some(payload));
        assert!(create_admin_terminal_ticket(Some("k"), "owner", "i", "abc", "").is_err());
        // A customer ticket never carries an admin.
        let (_, customer) = create_terminal_ticket(Some("k"), "u", "i", "abc", None).unwrap();
        assert!(customer.admin.is_none());
    }

    #[test]
    fn rejects_unsafe_lxd_names() {
        let encoded = URL_SAFE_NO_PAD.encode(r#"{"nonce":"n","userId":"u","instanceId":"i","lxdName":"a b","exp":99999999999}"#);
        let token = format!("yts-terminal.{encoded}.{}", mac("k", &encoded));
        assert!(verify_terminal_ticket(Some("k"), &token, 0).is_none());
    }
}
