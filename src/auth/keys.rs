use anyhow::{Context, ensure};
use jsonwebtoken::{DecodingKey, EncodingKey};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{ErrorKind, Read, Write},
    path::Path,
};

pub(crate) struct Keys {
    pub(crate) ollama_session: Option<crate::accounts::ollama::SessionCipher>,
    pub(crate) payment_resume: crate::payment_resume::Keys,
    pub(crate) email_oauth: chacha20poly1305::XChaCha20Poly1305,
    pub(crate) smtp: chacha20poly1305::XChaCha20Poly1305,
    pub(super) email_verification: [u8; 32],
    pub(crate) captcha: chacha20poly1305::XChaCha20Poly1305,
    pub(super) legacy_archive: chacha20poly1305::XChaCha20Poly1305,
    pub(super) dingtalk_index: [u8; 32],
    pub(super) mcp_client: [u8; 32],
    pub(super) oidc_index: [u8; 32],
    pub(super) wechat_index: [u8; 32],
    pub(super) passkey_index: [u8; 32],
    pub encode: EncodingKey,
    pub decode: DecodingKey,
    pub fingerprint: [u8; 32],
    pub(super) totp: chacha20poly1305::XChaCha20Poly1305,
    pub(crate) personal: chacha20poly1305::XChaCha20Poly1305,
    pub(crate) key_index: [u8; 32],
    pub(crate) proxy_auth: chacha20poly1305::XChaCha20Poly1305,
    pub(crate) proxy_index: [u8; 32],
    pub(crate) account_auth: chacha20poly1305::XChaCha20Poly1305,
    pub(crate) account_index: [u8; 32],
    pub(crate) payment_history: chacha20poly1305::XChaCha20Poly1305,
    pub(crate) payment_provider: chacha20poly1305::XChaCha20Poly1305,
}

impl Keys {
    pub(crate) fn totp_encryption_key_configured(&self) -> bool {
        // This cipher is initialized only after the operator's TOTP_ENCRYPTION_KEY is decoded.
        // Native authenticator records retain their separate, root-derived encryption key.
        self.ollama_session.is_some()
    }

    pub fn open(path: &Path, create: bool) -> anyhow::Result<Self> {
        let file = match fs::File::open(path) {
            Ok(f) => f,
            Err(e) if create && e.kind() == ErrorKind::NotFound => {
                let parent = path
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .unwrap_or(Path::new("."));
                let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
                let mut raw = [0; 32];
                getrandom::fill(&mut raw)?;
                tmp.write_all(&raw)?;
                tmp.as_file().sync_all()?;
                match tmp.persist_noclobber(path) {
                    Ok(f) => {
                        drop(f);
                        fs::File::open(parent)?.sync_all()?;
                    }
                    Err(e) if e.error.kind() == ErrorKind::AlreadyExists => {}
                    Err(e) => return Err(e.error.into()),
                }
                fs::File::open(path)?
            }
            Err(e) => return Err(e).context("cannot read session signing key"),
        };
        let meta = file.metadata()?;
        ensure!(
            meta.is_file() && meta.len() == 32,
            "expected a 32-byte signing key file"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            ensure!(
                meta.permissions().mode() & 0o077 == 0,
                "session signing key must be owner-only"
            );
        }
        let mut raw = [0; 32];
        (&file).read_exact(&mut raw)?;
        Self::from_root(&raw)
    }

    pub(crate) fn from_root(raw: &[u8; 32]) -> anyhow::Result<Self> {
        use chacha20poly1305::{Key, KeyInit, XChaCha20Poly1305};
        let mut derived = Key::default();
        hkdf::Hkdf::<Sha256>::new(None, raw)
            .expand(b"EasyApi/totp-seed/v1", &mut derived)
            .map_err(|_| anyhow::anyhow!("cannot derive factor encryption key"))?;
        let derive = hkdf::Hkdf::<Sha256>::new(None, raw);
        let mut personal = Key::default();
        let key_index = personal_index(&derive);
        derive
            .expand(b"EasyApi/personal-key/v1", &mut personal)
            .expect("32-byte HKDF output");
        let mut proxy = Key::default();
        let mut proxy_index = [0; 32];
        derive
            .expand(b"EasyApi/proxy-auth/v1", &mut proxy)
            .expect("32-byte HKDF output");
        derive
            .expand(b"EasyApi/proxy-index/v1", &mut proxy_index)
            .expect("32-byte HKDF output");
        let mut account = Key::default();
        let mut account_index = [0; 32];
        derive
            .expand(b"EasyApi/upstream-account/v1", &mut account)
            .expect("32-byte HKDF output");
        derive
            .expand(b"EasyApi/account-index/v1", &mut account_index)
            .expect("32-byte HKDF output");
        let mut payment = Key::default();
        derive
            .expand(b"EasyApi/payment-order-history/v1", &mut payment)
            .expect("32-byte HKDF output");
        let mut archive = Key::default();
        derive
            .expand(b"EasyApi/passkey-archive/aead/v1", &mut archive)
            .expect("32-byte HKDF output");
        Ok(Self {
            ollama_session: crate::accounts::ollama::SessionCipher::configured()?,
            payment_resume: crate::payment_resume::Keys::configured()?,
            email_oauth: {
                let mut key = Key::default();
                derive
                    .expand(b"EasyApi/email-oauth-client/v1", &mut key)
                    .expect("32-byte HKDF output");
                XChaCha20Poly1305::new(&key)
            },
            smtp: {
                let mut key = Key::default();
                derive
                    .expand(b"EasyApi/smtp-password/v1", &mut key)
                    .expect("32-byte HKDF output");
                XChaCha20Poly1305::new(&key)
            },
            mcp_client: {
                let mut key = [0; 32];
                derive
                    .expand(b"EasyApi/mcp-client-id/v1", &mut key)
                    .expect("32-byte HKDF output");
                key
            },
            email_verification: {
                let mut key = [0; 32];
                derive
                    .expand(b"EasyApi/signup-verification/v1", &mut key)
                    .expect("32-byte HKDF output");
                key
            },
            captcha: {
                let mut key = Key::default();
                derive
                    .expand(b"EasyApi/captcha-settings/v1", &mut key)
                    .expect("32-byte HKDF output");
                XChaCha20Poly1305::new(&key)
            },
            dingtalk_index: {
                let mut key = [0; 32];
                derive
                    .expand(b"EasyApi/dingtalk-identity/index/v1", &mut key)
                    .expect("32-byte HKDF output");
                key
            },
            oidc_index: {
                let mut key = [0; 32];
                derive
                    .expand(b"EasyApi/oidc-identity/index/v1", &mut key)
                    .expect("32-byte HKDF output");
                key
            },
            wechat_index: {
                let mut key = [0; 32];
                derive
                    .expand(b"EasyApi/wechat-identity/index/v1", &mut key)
                    .expect("32-byte HKDF output");
                key
            },
            passkey_index: {
                let mut key = [0; 32];
                derive
                    .expand(b"EasyApi/passkey-archive/index/v1", &mut key)
                    .expect("32-byte HKDF output");
                key
            },
            legacy_archive: XChaCha20Poly1305::new(&archive),
            payment_history: XChaCha20Poly1305::new(&payment),
            payment_provider: {
                let mut key = Key::default();
                derive
                    .expand(b"EasyApi/payment-provider-config/v1", &mut key)
                    .expect("32-byte HKDF output");
                XChaCha20Poly1305::new(&key)
            },
            account_auth: XChaCha20Poly1305::new(&account),
            account_index,
            proxy_auth: XChaCha20Poly1305::new(&proxy),
            proxy_index,
            personal: XChaCha20Poly1305::new(&personal),
            key_index,
            totp: XChaCha20Poly1305::new(&derived),
            encode: EncodingKey::from_secret(raw)?,
            decode: DecodingKey::from_secret(raw)?,
            fingerprint: Sha256::digest(raw).into(),
        })
    }
}

pub(crate) fn personal_index(derive: &hkdf::Hkdf<Sha256>) -> [u8; 32] {
    let mut index = [0; 32];
    derive
        .expand(b"EasyApi/key-index/v1", &mut index)
        .expect("32-byte HKDF output");
    index
}
