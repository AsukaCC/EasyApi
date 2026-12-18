use anyhow::{Result, anyhow, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use std::{env, fs::File, io::Read};
use zeroize::Zeroizing;

pub fn old_key() -> Result<Option<LessSafeKey>> {
    let Some(path) = env::var_os("EASYAPI_LEGACY_TOTP_KEY_FILE") else {
        return Ok(None);
    };
    let file = File::open(path).map_err(|_| anyhow!("cannot open legacy TOTP key file"))?;
    let meta = file
        .metadata()
        .map_err(|_| anyhow!("cannot inspect legacy TOTP key file"))?;
    ensure!(
        meta.is_file() && (64..=66).contains(&meta.len()),
        "expected a file containing the upstream 64-digit hex TOTP key"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        ensure!(
            meta.permissions().mode() & 0o077 == 0,
            "legacy TOTP key must be owner-only"
        );
    }
    let mut text = Zeroizing::new(String::new());
    file.take(67)
        .read_to_string(&mut text)
        .map_err(|_| anyhow!("cannot read legacy TOTP key"))?;
    let mut raw = Zeroizing::new([0u8; 32]);
    hex::decode_to_slice(text.trim_end_matches(['\r', '\n']), raw.as_mut())
        .map_err(|_| anyhow!("invalid legacy TOTP key encoding"))?;
    Ok(Some(LessSafeKey::new(
        UnboundKey::new(&AES_256_GCM, raw.as_slice())
            .map_err(|_| anyhow!("invalid legacy TOTP key"))?,
    )))
}

pub fn seed(key: &LessSafeKey, blob: &str) -> Option<Zeroizing<Vec<u8>>> {
    if blob.len() > 4096 {
        return None;
    }
    let mut raw = Zeroizing::new(STANDARD.decode(blob).ok()?);
    let (nonce, data) = raw.split_at_mut_checked(12)?;
    let plain = key
        .open_in_place(
            Nonce::try_assume_unique_for_key(nonce).ok()?,
            Aad::empty(),
            data,
        )
        .ok()?;
    let encoded = std::str::from_utf8(plain).ok()?;
    let bytes = Zeroizing::new(totp_rs::Secret::Encoded(encoded.into()).to_bytes().ok()?);
    (bytes.len() >= 16).then_some(bytes)
}
