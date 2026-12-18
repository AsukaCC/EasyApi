use super::{Error, Result, dto::Proxy};
use crate::auth::keys::Keys;
use chacha20poly1305::{
    XNonce,
    aead::{Aead, Payload},
};
use hmac::{Hmac, Mac};
use sha2::Sha256;

pub(super) fn tag(keys: &Keys, label: &[u8], fields: &[&str]) -> Vec<u8> {
    let mut mac = Hmac::<Sha256>::new_from_slice(&keys.proxy_index).expect("32-byte HMAC key");
    mac.update(label);
    for f in fields {
        mac.update(&(f.len() as u64).to_be_bytes());
        mac.update(f.as_bytes());
    }
    mac.finalize().into_bytes().to_vec()
}
pub(super) fn auth_match(keys: &Keys, username: &str, password: &str) -> Vec<u8> {
    tag(keys, b"proxy/batch-credentials", &[username, password])
}
pub(crate) fn probe_endpoint(keys: &Keys, row: &Proxy) -> Vec<u8> {
    tag(
        keys,
        b"proxy/probe-endpoint",
        &[
            &row.protocol,
            &row.host,
            &row.port.to_string(),
            &row.username,
            &row.password,
        ],
    )
}
pub(super) fn reference(keys: &Keys, raw: &str) -> Vec<u8> {
    tag(keys, b"reference", &[raw])
}
pub(crate) fn identity(keys: &Keys, p: &Proxy) -> (Vec<u8>, Vec<u8>) {
    let port = p.port.to_string();
    let fields = [
        p.protocol.trim(),
        p.host.trim(),
        &port,
        p.username.trim(),
        p.password.trim(),
    ];
    let identity = tag(keys, b"identity", &fields);
    let wire = fields.join("|");
    (identity, reference(keys, &wire))
}

pub(super) fn tags(keys: &Keys, p: &Proxy) -> (Vec<u8>, Vec<Vec<u8>>) {
    let (identity, canonical) = identity(keys, p);
    let mut refs = vec![canonical];
    if !p.proxy_key.is_empty() {
        let alias = reference(keys, &p.proxy_key);
        if alias != refs[0] {
            refs.push(alias);
        }
    }
    (identity, refs)
}
pub(super) fn seal(keys: &Keys, id: &str, p: &Proxy) -> Result<Vec<u8>> {
    let bytes = serde_json::to_vec(&(&p.username, &p.password)).map_err(|_| Error::Storage)?;
    seal_bytes(keys, id, &bytes)
}
pub(super) fn seal_bytes(keys: &Keys, id: &str, bytes: &[u8]) -> Result<Vec<u8>> {
    let mut nonce = [0; 24];
    getrandom::fill(&mut nonce).map_err(|_| Error::Storage)?;
    let cipher = keys
        .proxy_auth
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: bytes,
                aad: id.as_bytes(),
            },
        )
        .map_err(|_| Error::Storage)?;
    let mut envelope = nonce.to_vec();
    envelope.extend(cipher);
    Ok(envelope)
}
pub(super) fn open(keys: &Keys, id: &str, blob: &[u8]) -> Result<(String, String)> {
    serde_json::from_slice(&open_bytes(keys, id, blob)?).map_err(|_| Error::Storage)
}
pub(super) fn open_bytes(keys: &Keys, id: &str, blob: &[u8]) -> Result<Vec<u8>> {
    let (n, c) = blob.split_at_checked(24).ok_or(Error::Storage)?;
    keys.proxy_auth
        .decrypt(
            XNonce::from_slice(n),
            Payload {
                msg: c,
                aad: id.as_bytes(),
            },
        )
        .map_err(|_| Error::Storage)
}
