use super::{Error, Result};
use axum::http::{HeaderName, HeaderValue, StatusCode};
use base64::{Engine, engine::general_purpose::STANDARD};
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use std::collections::HashSet;
use zeroize::Zeroizing;

pub(crate) struct SessionCipher(LessSafeKey);
impl SessionCipher {
    pub(crate) fn configured() -> anyhow::Result<Option<Self>> {
        let raw = Zeroizing::new(std::env::var("TOTP_ENCRYPTION_KEY").unwrap_or_default());
        Self::from_hex(&raw)
    }
    pub(super) fn from_hex(raw: &str) -> anyhow::Result<Option<Self>> {
        let raw = raw.trim();
        if raw.is_empty() {
            return Ok(None);
        }
        let mut bytes = Zeroizing::new([0u8; 32]);
        hex::decode_to_slice(raw, bytes.as_mut_slice())
            .map_err(|_| anyhow::anyhow!("invalid fixed session encryption key"))?;
        let key = UnboundKey::new(&AES_256_GCM, bytes.as_slice())
            .map_err(|_| anyhow::anyhow!("invalid session encryption key"))?;
        Ok(Some(Self(LessSafeKey::new(key))))
    }
    pub(super) fn open(&self, sealed: &str) -> Result<Zeroizing<String>> {
        let invalid = || {
            Error::ProxyFailure(
                StatusCode::SERVICE_UNAVAILABLE,
                "OLLAMA_CLOUD_USAGE_SESSION_DECRYPT_FAILED",
                "stored Ollama web session cannot be decrypted",
            )
        };
        let mut bytes = Zeroizing::new(STANDARD.decode(sealed).map_err(|_| invalid())?);
        let (iv, body) = bytes.split_at_mut_checked(12).ok_or_else(invalid)?;
        let nonce = Nonce::try_assume_unique_for_key(iv).map_err(|_| invalid())?;
        let plaintext = self
            .0
            .open_in_place(nonce, Aad::empty(), body)
            .map_err(|_| invalid())?;
        let malformed = || {
            Error::ProxyFailure(
                StatusCode::SERVICE_UNAVAILABLE,
                "OLLAMA_CLOUD_USAGE_SESSION_INVALID",
                "stored Ollama web session is invalid",
            )
        };
        normalize(std::str::from_utf8(plaintext).map_err(|_| malformed())?).map_err(|_| malformed())
    }
    pub(super) fn seal(&self, plaintext: &str) -> Result<String> {
        let mut iv = [0u8; 12];
        getrandom::fill(&mut iv).map_err(|_| Error::Storage)?;
        let mut bytes = Zeroizing::new(Vec::with_capacity(12 + plaintext.len() + 16));
        bytes.extend(iv);
        bytes.extend(plaintext.bytes());
        let tag = self
            .0
            .seal_in_place_separate_tag(
                Nonce::assume_unique_for_key(iv),
                Aad::empty(),
                &mut bytes[12..],
            )
            .map_err(|_| Error::Storage)?;
        bytes.extend(tag.as_ref());
        Ok(STANDARD.encode(bytes.as_slice()))
    }
}
fn invalid(message: &'static str) -> Error {
    Error::ProxyFailure(
        StatusCode::BAD_REQUEST,
        "INVALID_OLLAMA_CLOUD_USAGE_SESSION",
        message,
    )
}
fn allowed(name: &str) -> bool {
    if matches!(
        name,
        "wos-session" | "__Secure-session" | "session" | "ollama_session" | "__Host-ollama_session"
    ) {
        return true;
    }
    [
        "next-auth.session-token",
        "__Secure-next-auth.session-token",
        "authjs.session-token",
        "__Secure-authjs.session-token",
    ]
    .iter()
    .any(|base| {
        name == *base
            || name
                .strip_prefix(base)
                .and_then(|s| s.strip_prefix('.'))
                .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
    })
}
pub(super) fn normalize(raw: &str) -> Result<Zeroizing<String>> {
    if raw.len() > 16384 {
        return Err(invalid("session is too large"));
    }
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(invalid("session cannot be empty"));
    }
    HeaderValue::from_bytes(raw.as_bytes())
        .map_err(|_| invalid("session contains invalid header characters"))?;
    let mut seen = HashSet::new();
    let mut normalized = Zeroizing::new(String::new());
    for pair in raw.split(';') {
        let malformed = || invalid("session must be a Cookie header containing name=value pairs");
        let (name, value) = pair.split_once('=').ok_or_else(malformed)?;
        let (name, value) = (name.trim(), value.trim());
        if name.starts_with('$')
            || value.is_empty()
            || HeaderName::from_bytes(name.as_bytes()).is_err()
        {
            return Err(malformed());
        }
        let lower = name.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "domain"
                | "path"
                | "expires"
                | "max-age"
                | "samesite"
                | "secure"
                | "httponly"
                | "partitioned"
        ) {
            return Err(invalid(
                "paste a Cookie header, not a Set-Cookie value with attributes",
            ));
        }
        if !seen.insert(lower) {
            return Err(invalid("session contains duplicate cookie names"));
        }
        if allowed(name) {
            if !normalized.is_empty() {
                normalized.push_str("; ")
            }
            normalized.push_str(name);
            normalized.push('=');
            normalized.push_str(value);
        }
    }
    if normalized.is_empty() {
        return Err(invalid(
            "session does not contain an allowed Ollama session cookie",
        ));
    }
    Ok(normalized)
}
