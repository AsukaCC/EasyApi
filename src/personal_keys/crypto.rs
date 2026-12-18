use super::{Error, Result};
use crate::auth::keys::Keys;
use chacha20poly1305::{
    XNonce,
    aead::{Aead, Payload},
};
use hmac::{Hmac, Mac};
use sha2::Sha256;

pub(super) fn digest(keys: &Keys, purpose: &[u8], bytes: &[u8]) -> Vec<u8> {
    indexed_digest(&keys.key_index, purpose, bytes)
}
pub(super) fn indexed_digest(index: &[u8; 32], purpose: &[u8], bytes: &[u8]) -> Vec<u8> {
    let mut mac = Hmac::<Sha256>::new_from_slice(index).expect("HMAC key");
    mac.update(purpose);
    mac.update(&[0]);
    mac.update(bytes);
    mac.finalize().into_bytes().to_vec()
}
fn aad(owner: &str, id: &str) -> Vec<u8> {
    format!("EasyApi/personal-key/v1\0{owner}\0{id}").into_bytes()
}

/// Open just one owner-bound envelope for a privileged directory lookup.
pub(crate) fn matches_fragment(
    keys: &Keys,
    owner: &str,
    id: &str,
    envelope: &[u8],
    fragment: &regex::Regex,
) -> Result<bool> {
    let plaintext = zeroize::Zeroizing::new(unwrap(keys, owner, id, envelope)?);
    Ok(fragment.is_match(&plaintext))
}

/// Match the old directory's key-fragment filter without a plaintext search index.
pub(crate) async fn owner_matches(
    db: &mut sqlx::SqliteConnection,
    keys: &Keys,
    needle: &str,
    archived: bool,
) -> Result<std::collections::BTreeSet<String>> {
    use futures_util::TryStreamExt;
    let needle = zeroize::Zeroizing::new(needle.to_ascii_lowercase());
    let mut rows=sqlx::query_as::<_,(String,String,Vec<u8>)>("SELECT k.id,k.user_id,k.envelope FROM personal_keys k JOIN users u ON u.id=k.user_id WHERE (u.deleted_at IS NOT NULL)=? AND k.deleted_at IS NULL").bind(archived).fetch(db);
    let mut out = std::collections::BTreeSet::new();
    while let Some((id, owner, blob)) = rows.try_next().await? {
        if !out.contains(&owner) {
            let mut key = zeroize::Zeroizing::new(unwrap(keys, &owner, &id, &blob)?);
            key.make_ascii_lowercase();
            if key.contains(needle.as_str()) {
                out.insert(owner);
            }
        }
    }
    Ok(out)
}
pub(super) fn wrap(keys: &Keys, owner: &str, id: &str, key: &str) -> Result<Vec<u8>> {
    seal_bytes(keys, &aad(owner, id), key.as_bytes())
}
pub(super) fn seal_bytes(keys: &Keys, domain: &[u8], data: &[u8]) -> Result<Vec<u8>> {
    let mut nonce = [0; 24];
    getrandom::fill(&mut nonce).map_err(|_| Error::Storage)?;
    let ciphertext = keys
        .personal
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: data,
                aad: domain,
            },
        )
        .map_err(|_| Error::Storage)?;
    let mut out = nonce.to_vec();
    out.extend(ciphertext);
    Ok(out)
}
pub(super) fn unwrap(keys: &Keys, owner: &str, id: &str, envelope: &[u8]) -> Result<String> {
    String::from_utf8(open_bytes(keys, &aad(owner, id), envelope)?).map_err(|_| Error::Storage)
}
pub(super) fn open_bytes(keys: &Keys, domain: &[u8], envelope: &[u8]) -> Result<Vec<u8>> {
    let (nonce, ciphertext) = envelope.split_at_checked(24).ok_or(Error::Storage)?;
    keys.personal
        .decrypt(
            XNonce::from_slice(nonce),
            Payload {
                msg: ciphertext,
                aad: domain,
            },
        )
        .map_err(|_| Error::Storage)
}
