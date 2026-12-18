//! SSH keys of a customer server's root account (src/lib/server/ssh-keys.ts).

use std::sync::LazyLock;

use base64::Engine;
use regex::Regex;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::error::{Error, Result};
use crate::instance_access::{Owned, record_instance_event};
use crate::lxd;
use crate::state::AppState;

pub const MAX_SSH_KEYS: usize = 20;
pub const MAX_SSH_KEY_LENGTH: usize = 1024;

/// `new SshKeyError(message, status, code)`.
pub fn ssh_key_error(message: &str, status: u16, code: &str) -> Error {
    Error { message: message.into(), kind: "SshKeyError", status: Some(status), code: Some(code.into()), ..Default::default() }
}

static KEY_PATTERN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(ssh-ed25519|ssh-rsa|ecdsa-sha2-nistp(?:256|384|521)) ([A-Za-z0-9+/]{40,}={0,2})(?: ([^\r\n\x00-\x1f\x7f]+))?$").expect("key pattern")
});
static FINGERPRINT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^SHA256:[A-Za-z0-9+/]{43}$").expect("fingerprint"));

#[derive(Debug, Clone, PartialEq)]
pub struct SshKey {
    pub kind: String,
    pub fingerprint: String,
    pub comment: String,
    pub line: String,
}

impl SshKey {
    pub fn entry(&self) -> Value {
        json!({ "type": self.kind, "fingerprint": self.fingerprint, "comment": self.comment })
    }
}

/// Node's lenient base64 decoder: stops at the first `=`, ignores leftover bits.
pub fn node_base64(text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut acc: u32 = 0;
    let mut bits = 0;
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            _ => continue,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    out
}

/// Validates and normalises one public key line. The base64 blob must embed the same algorithm.
pub fn parse_ssh_public_key(input: Option<&Value>) -> Result<SshKey> {
    let raw = input.and_then(Value::as_str).map(str::trim).unwrap_or("");
    if raw.is_empty() || crate::zod::len16(raw) > MAX_SSH_KEY_LENGTH || raw.contains(['\r', '\n']) {
        return Err(ssh_key_error("Paste a single public key of at most 1024 characters", 400, "invalid_ssh_key"));
    }
    let invalid_type = || ssh_key_error("Use an ssh-ed25519, ssh-rsa or ecdsa-sha2-nistp256/384/521 public key", 400, "invalid_ssh_key");
    let caps = KEY_PATTERN.captures(raw).ok_or_else(invalid_type)?;
    let kind = caps.get(1).map(|m| m.as_str()).unwrap_or("");
    let blob = caps.get(2).map(|m| m.as_str()).unwrap_or("");
    let comment = caps.get(3).map(|m| m.as_str()).unwrap_or("");
    if crate::zod::len16(comment) > 100 {
        return Err(invalid_type());
    }
    let bytes = node_base64(blob);
    let name_length = if bytes.len() >= 4 { u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize } else { 0 };
    let end = (4 + name_length).min(bytes.len());
    let embedded = bytes.get(4.min(bytes.len())..end).unwrap_or(&[]);
    if String::from_utf8_lossy(embedded) != kind {
        return Err(ssh_key_error("The public key data does not match its key type", 400, "invalid_ssh_key"));
    }
    let digest = Sha256::digest(&bytes);
    let fingerprint = format!("SHA256:{}", base64::engine::general_purpose::STANDARD_NO_PAD.encode(digest));
    let line = if comment.is_empty() { format!("{kind} {blob}") } else { format!("{kind} {blob} {comment}") };
    Ok(SshKey { kind: kind.into(), fingerprint, comment: comment.into(), line })
}

fn entry_from_line(line: &str) -> Option<SshKey> {
    parse_ssh_public_key(Some(&Value::String(line.to_string()))).ok()
}

fn split_lines(content: &str) -> Vec<String> {
    content.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l).to_string()).filter(|l| !l.trim().is_empty()).collect()
}

fn list_entries(lines: &[String]) -> Vec<SshKey> {
    lines.iter().filter_map(|l| entry_from_line(l)).collect()
}

fn assert_writable(instance: &Owned) -> Result<()> {
    if matches!(instance.billing_status(), "suspended" | "cancelled") {
        return Err(ssh_key_error("Renew or reactivate billing before changing SSH keys", 409, "billing_blocked"));
    }
    Ok(())
}

async fn read_lines(host: &crate::hosts::Host, instance: &Owned) -> Result<Vec<String>> {
    let runtime = lxd::get_lxd_instance(host, instance.lxd_name()).await.ok().flatten();
    if runtime.as_ref().map(lxd::status_of) != Some("running") {
        return Err(ssh_key_error("Start the instance before managing SSH keys", 409, "instance_not_running"));
    }
    Ok(split_lines(&lxd::read_instance_authorized_keys(host, instance.lxd_name()).await?))
}

pub async fn list_ssh_keys(host: &crate::hosts::Host, instance: &Owned) -> Result<Vec<Value>> {
    Ok(list_entries(&read_lines(host, instance).await?).iter().map(SshKey::entry).collect())
}

pub async fn add_ssh_key(state: &AppState, instance: &Owned, input: Option<&Value>) -> Result<Value> {
    assert_writable(instance)?;
    let key = parse_ssh_public_key(input)?;
    let Some(_guard) = state.instance_operation(instance.id()) else {
        return Err(ssh_key_error("Another action is already in progress", 409, "operation_in_progress"));
    };
    let host = instance.host(&state.db).await?;
    let lines = read_lines(&host, instance).await?;
    let keys = list_entries(&lines);
    if keys.iter().any(|k| k.fingerprint == key.fingerprint) {
        return Err(ssh_key_error("This SSH key is already installed", 409, "ssh_key_exists"));
    }
    if keys.len() >= MAX_SSH_KEYS {
        return Err(ssh_key_error(&format!("An instance can have at most {MAX_SSH_KEYS} SSH keys"), 409, "ssh_key_limit"));
    }
    let mut all = lines.clone();
    all.push(key.line.clone());
    lxd::write_instance_authorized_keys(&host, instance.lxd_name(), &format!("{}\n", all.join("\n"))).await?;
    record_instance_event(&state.db, instance, "info", "SSH key added", json!({ "fingerprint": key.fingerprint, "type": key.kind })).await?;
    Ok(key.entry())
}

pub async fn remove_ssh_key(state: &AppState, instance: &Owned, fingerprint: Option<&Value>) -> Result<()> {
    assert_writable(instance)?;
    let Some(fingerprint) = fingerprint.and_then(Value::as_str).filter(|f| FINGERPRINT.is_match(f)) else {
        return Err(ssh_key_error("Invalid SSH key fingerprint", 400, "invalid_ssh_key"));
    };
    let Some(_guard) = state.instance_operation(instance.id()) else {
        return Err(ssh_key_error("Another action is already in progress", 409, "operation_in_progress"));
    };
    let host = instance.host(&state.db).await?;
    let lines = read_lines(&host, instance).await?;
    let kept: Vec<String> = lines.iter().filter(|l| entry_from_line(l).map(|k| k.fingerprint) != Some(fingerprint.to_string())).cloned().collect();
    if kept.len() == lines.len() {
        return Err(ssh_key_error("SSH key not found", 404, "ssh_key_not_found"));
    }
    let content = if kept.is_empty() { String::new() } else { format!("{}\n", kept.join("\n")) };
    lxd::write_instance_authorized_keys(&host, instance.lxd_name(), &content).await?;
    record_instance_event(&state.db, instance, "warning", "SSH key removed", json!({ "fingerprint": fingerprint })).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ED25519: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIMrRTH9crf17e6mZxuPvK01yV+XQq+/LQwo1gddYtuKh test@host";
    const RSA: &str = "ssh-rsa AAAAB3NzaC1yc2EAAAADAQABAAABAQDJpcSu9aVyk5jaHnSh4uAuwCxUINDMuH2qcvkz41p2dNe7bxjubiOFZj/oLIUhrT0VpudRrSu8Z/rZiI7BaqitAUHy9ztusaTMhP7I8b+/gJr54ZMCyZIXzIT8GVooTg4FpMMaena0woV9HufgckfJ+BgK3zQDkJZmA560POVxoyDOjzvRFmOcgPk4x+3hJ4GvqZutcsN0PekWkUVDXk4+MyHGthzs0JrijZrmdP9rM0NM7JsFgwMQnV9t1K4drBlwoouUMqusU7M5X1pcCKvBYB4op6JmKOSPwtE6VyOnHuSEy+DR2IT69gECe1iAxjv6KwjJezyr1/WWjwOcnnfp";

    fn s(v: &str) -> Value {
        Value::String(v.into())
    }

    // tests/ssh-keys.test.ts
    #[test]
    fn accepts_and_fingerprints_keys() {
        let ed = parse_ssh_public_key(Some(&s(ED25519))).unwrap();
        assert_eq!(ed.kind, "ssh-ed25519");
        assert_eq!(ed.comment, "test@host");
        assert_eq!(ed.fingerprint, "SHA256:X8b8s7fvYnE2i2QhLsWEdHj5JaeC5Fe7+QXZHlcJZik");
        assert_eq!(parse_ssh_public_key(Some(&s(RSA))).unwrap().kind, "ssh-rsa");
    }

    #[test]
    fn rejects_bad_keys() {
        let bad = [
            s("ssh-dss AAAAB3NzaC1kc3MAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA x"),
            s(&format!("{ED25519}\nssh-ed25519 AAAA")),
            s(&ED25519.replace("ssh-ed25519", "ssh-rsa")),
            s(""),
            s(&"x".repeat(2000)),
            json!(42),
        ];
        for input in bad {
            let e = parse_ssh_public_key(Some(&input)).unwrap_err();
            assert_eq!(e.kind, "SshKeyError");
        }
    }
}
