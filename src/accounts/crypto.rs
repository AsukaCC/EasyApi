use super::{Error, Result, dto::PrivateFields};
use crate::auth::keys::Keys;
use chacha20poly1305::{
    XNonce,
    aead::{Aead, Payload},
};
use hmac::{Hmac, Mac};
use sha2::Sha256;

pub(super) fn tag(keys: &Keys, label: &[u8], bytes: &[u8]) -> Vec<u8> {
    let mut mac = Hmac::<Sha256>::new_from_slice(&keys.account_index).expect("32-byte HMAC key");
    mac.update(label);
    mac.update(&[0]);
    mac.update(bytes);
    mac.finalize().into_bytes().to_vec()
}
pub(super) fn seal(keys: &Keys, id: &str, data: &PrivateFields) -> Result<Vec<u8>> {
    let bytes = serde_json::to_vec(data).map_err(|_| Error::Storage)?;
    seal_bytes(keys, id, &bytes)
}
pub(super) fn seal_bytes(keys: &Keys, id: &str, bytes: &[u8]) -> Result<Vec<u8>> {
    let mut nonce = [0; 24];
    getrandom::fill(&mut nonce).map_err(|_| Error::Storage)?;
    let cipher = keys
        .account_auth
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
pub(super) fn credential_tag(
    keys: &Keys,
    platform: &str,
    kind: &str,
    credentials: &serde_json::Map<String, serde_json::Value>,
) -> Result<Vec<u8>> {
    let bytes = serde_json::to_vec(&(platform, kind, credentials)).map_err(|_| Error::Storage)?;
    Ok(tag(keys, b"credentials", &bytes))
}
pub(super) fn open(keys: &Keys, id: &str, envelope: &[u8]) -> Result<PrivateFields> {
    open_json(keys, id, envelope)
}

pub(super) fn open_json<T: serde::de::DeserializeOwned>(
    keys: &Keys,
    id: &str,
    envelope: &[u8],
) -> Result<T> {
    let (n, c) = envelope.split_at_checked(24).ok_or(Error::Storage)?;
    let plain = keys
        .account_auth
        .decrypt(
            XNonce::from_slice(n),
            Payload {
                msg: c,
                aad: id.as_bytes(),
            },
        )
        .map_err(|_| Error::Storage)?;
    serde_json::from_slice(&plain).map_err(|_| Error::Storage)
}
