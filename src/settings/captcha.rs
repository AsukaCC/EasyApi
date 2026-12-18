use super::Error;
pub(crate) mod action;
pub(super) mod write;
use crate::Store;
use chacha20poly1305::{
    XNonce,
    aead::{Aead, Payload},
};
use serde::Serialize;
use sqlx::SqliteConnection;
use std::collections::HashMap;
use zeroize::Zeroizing;

#[derive(Serialize)]
pub(super) struct Public {
    turnstile_enabled: bool,
    turnstile_site_key: String,
    tencent_captcha_enabled: bool,
    tencent_captcha_app_id: String,
    tencent_captcha_region: String,
    aliyun_captcha_enabled: bool,
    aliyun_captcha_scene_id: String,
    aliyun_captcha_prefix: String,
    aliyun_captcha_region: String,
}

impl Public {
    pub(super) async fn read(conn: &mut SqliteConnection) -> Result<Self, Error> {
        let rows: Vec<(String, String)> =
            sqlx::query_as("SELECT name,value FROM captcha_public_settings")
                .fetch_all(conn)
                .await?;
        let mut values: HashMap<_, _> = rows.into_iter().collect();
        let mut take = |k: &str| values.remove(k).unwrap_or_default();
        Ok(Self {
            turnstile_enabled: take("turnstile_enabled") == "true",
            turnstile_site_key: take("turnstile_site_key"),
            tencent_captcha_enabled: take("tencent_captcha_enabled") == "true",
            tencent_captcha_app_id: take("tencent_captcha_app_id"),
            tencent_captcha_region: if take("tencent_captcha_region") == "intl" {
                "intl"
            } else {
                "cn"
            }
            .into(),
            aliyun_captcha_enabled: take("aliyun_captcha_enabled") == "true",
            aliyun_captcha_scene_id: take("aliyun_captcha_scene_id"),
            aliyun_captcha_prefix: take("aliyun_captcha_prefix"),
            aliyun_captcha_region: if take("aliyun_captcha_region") == "sgp" {
                "sgp"
            } else {
                "cn"
            }
            .into(),
        })
    }
}

#[derive(Serialize)]
pub(super) struct Admin {
    #[serde(flatten)]
    public: Public,
    turnstile_secret_key_configured: bool,
    tencent_captcha_app_secret_key_configured: bool,
    tencent_captcha_cloud_secret_id_configured: bool,
    tencent_captcha_cloud_secret_key_configured: bool,
    aliyun_captcha_access_key_secret_configured: bool,
    aliyun_captcha_access_key_id: String,
}

impl Store {
    fn open_captcha_value(&self, name: &str, blob: &[u8]) -> Result<Zeroizing<Vec<u8>>, Error> {
        let (nonce, msg) = blob.split_at_checked(24).ok_or(Error::Unavailable)?;
        self.1
            .captcha
            .decrypt(
                XNonce::from_slice(nonce),
                Payload {
                    aad: name.as_bytes(),
                    msg,
                },
            )
            .map(Zeroizing::new)
            .map_err(|_| Error::Unavailable)
    }
    pub(super) async fn admin_captcha_settings(
        &self,
        db: &mut SqliteConnection,
    ) -> Result<Admin, Error> {
        let public = Public::read(db).await?;
        let flags: Vec<(String, bool)> =
            sqlx::query_as("SELECT name,configured FROM captcha_private_settings")
                .fetch_all(&mut *db)
                .await?;
        let flags: HashMap<_, _> = flags.into_iter().collect();
        let configured = |name: &str| flags.get(name) == Some(&true);
        let key = "aliyun_captcha_access_key_id";
        let blob: Option<Vec<u8>> =
            sqlx::query_scalar("SELECT envelope FROM captcha_private_settings WHERE name=?")
                .bind(key)
                .fetch_optional(db)
                .await?;
        let id = match blob {
            None => String::new(),
            Some(b) => std::str::from_utf8(&self.open_captcha_value(key, &b)?)
                .map_err(|_| Error::Unavailable)?
                .to_owned(),
        };
        Ok(Admin {
            public,
            turnstile_secret_key_configured: configured("turnstile_secret_key"),
            tencent_captcha_app_secret_key_configured: configured("tencent_captcha_app_secret_key"),
            tencent_captcha_cloud_secret_id_configured: configured(
                "tencent_captcha_cloud_secret_id",
            ),
            tencent_captcha_cloud_secret_key_configured: configured(
                "tencent_captcha_cloud_secret_key",
            ),
            aliyun_captcha_access_key_secret_configured: configured(
                "aliyun_captcha_access_key_secret",
            ),
            aliyun_captcha_access_key_id: id,
        })
    }

    pub const CAPTCHA_PUBLIC_KEYS: [&'static str; 9] = [
        "turnstile_enabled",
        "turnstile_site_key",
        "tencent_captcha_enabled",
        "tencent_captcha_app_id",
        "tencent_captcha_region",
        "aliyun_captcha_enabled",
        "aliyun_captcha_scene_id",
        "aliyun_captcha_prefix",
        "aliyun_captcha_region",
    ];
    pub const CAPTCHA_PRIVATE_KEYS: [&'static str; 6] = [
        "turnstile_secret_key",
        "tencent_captcha_app_secret_key",
        "tencent_captcha_cloud_secret_id",
        "tencent_captcha_cloud_secret_key",
        "aliyun_captcha_access_key_id",
        "aliyun_captcha_access_key_secret",
    ];

    fn seal_captcha_value(&self, name: &str, value: &str) -> Result<Vec<u8>, Error> {
        let mut nonce = [0; 24];
        getrandom::fill(&mut nonce).map_err(|_| Error::Unavailable)?;
        let mut blob = nonce.to_vec();
        blob.extend(
            self.1
                .captcha
                .encrypt(
                    XNonce::from_slice(&nonce),
                    Payload {
                        aad: name.as_bytes(),
                        msg: value.as_bytes(),
                    },
                )
                .map_err(|_| Error::Unavailable)?,
        );
        Ok(blob)
    }

    #[cfg(feature = "legacy-postgres")]
    pub async fn import_captcha_setting(
        &self,
        db: &mut SqliteConnection,
        name: &str,
        value: &str,
    ) -> anyhow::Result<()> {
        use anyhow::{Context, ensure};
        if Self::CAPTCHA_PUBLIC_KEYS.contains(&name) {
            let saved: String = sqlx::query_scalar(
                "INSERT INTO captcha_public_settings(name,value) VALUES(?,?) RETURNING value",
            )
            .bind(name)
            .bind(value)
            .fetch_one(db)
            .await
            .context("cannot install public captcha setting")?;
            ensure!(saved == value, "public captcha setting readback mismatch");
        } else {
            ensure!(
                Self::CAPTCHA_PRIVATE_KEYS.contains(&name),
                "unknown captcha setting"
            );
            let blob = self
                .seal_captcha_value(name, value)
                .map_err(|_| anyhow::anyhow!("cannot encrypt captcha setting"))?;
            let (configured,saved):(bool,Vec<u8>)=sqlx::query_as("INSERT INTO captcha_private_settings(name,configured,envelope) VALUES(?,?,?) RETURNING configured,envelope")
                .bind(name).bind(!value.is_empty()).bind(blob).fetch_one(db).await.context("cannot install private captcha setting")?;
            let raw = self
                .open_captcha_value(name, &saved)
                .map_err(|_| anyhow::anyhow!("cannot verify private captcha setting"))?;
            ensure!(
                configured != value.is_empty() && raw.as_slice() == value.as_bytes(),
                "private captcha setting readback mismatch"
            );
        }
        Ok(())
    }
}
