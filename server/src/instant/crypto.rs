//! Secrets at rest (Git tokens, env values, database passwords): XChaCha20-Poly1305 with the key
//! INSTANT_SECRET_KEY (base64 of 32 bytes). Without it the key is derived from YTS_SESSION_SECRET.
//! Stored form: `v1:<base64(nonce || ciphertext)>`. Plaintext never reaches a log.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use sha2::{Digest, Sha256};

fn key() -> Option<[u8; 32]> {
    if let Some(raw) = crate::config::env("INSTANT_SECRET_KEY")
        && let Ok(bytes) = STANDARD.decode(raw.trim())
        && bytes.len() == 32
    {
        let mut k = [0u8; 32];
        k.copy_from_slice(&bytes);
        return Some(k);
    }
    let secret = crate::config::env("YTS_SESSION_SECRET").filter(|s| !s.is_empty())?;
    Some(derive(&secret))
}

fn derive(secret: &str) -> [u8; 32] {
    Sha256::digest(format!("kmerhosting-instant-deploy:v1:{secret}").as_bytes()).into()
}

pub fn encrypt_with(key: &[u8; 32], plaintext: &str) -> String {
    let cipher = XChaCha20Poly1305::new(key.into());
    let nonce_bytes: [u8; 24] = rand::random();
    let nonce = XNonce::from(nonce_bytes);
    let ciphertext = cipher.encrypt(&nonce, plaintext.as_bytes()).expect("encryption cannot fail");
    let mut out = nonce_bytes.to_vec();
    out.extend_from_slice(&ciphertext);
    format!("v1:{}", STANDARD.encode(out))
}

pub fn decrypt_with(key: &[u8; 32], stored: &str) -> Option<String> {
    let raw = STANDARD.decode(stored.strip_prefix("v1:")?).ok()?;
    if raw.len() < 24 + 16 {
        return None;
    }
    let cipher = XChaCha20Poly1305::new(key.into());
    let nonce = XNonce::from_slice(&raw[..24]);
    String::from_utf8(cipher.decrypt(nonce, &raw[24..]).ok()?).ok()
}

/// Encrypts a secret; None when no key is configured (the caller refuses to store it).
pub fn encrypt(plaintext: &str) -> Option<String> {
    key().map(|k| encrypt_with(&k, plaintext))
}

pub fn decrypt(stored: &str) -> Option<String> {
    key().and_then(|k| decrypt_with(&k, stored))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_tamper() {
        let k = derive("s");
        let a = encrypt_with(&k, "ghp_secret");
        let b = encrypt_with(&k, "ghp_secret");
        assert_ne!(a, b, "random nonce");
        assert!(!a.contains("ghp_secret"));
        assert_eq!(decrypt_with(&k, &a).as_deref(), Some("ghp_secret"));
        assert_eq!(decrypt_with(&derive("other"), &a), None);
        let mut t = a.clone();
        t.pop();
        t.push(if a.ends_with('A') { 'B' } else { 'A' });
        assert_eq!(decrypt_with(&k, &t), None);
        assert_eq!(decrypt_with(&k, "plain"), None);
    }
}
