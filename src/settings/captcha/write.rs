use super::{Error, Store};
use serde_json::{Map, Value};
use sqlx::SqliteConnection;
use std::collections::BTreeMap;
use zeroize::Zeroizing;

mod probe;
pub(in crate::settings) type Patch = BTreeMap<&'static str, Zeroizing<String>>;

pub(in crate::settings) fn take_changes(body: &mut Map<String, Value>) -> Result<Patch, Error> {
    let mut patch = Patch::new();
    for name in Store::CAPTCHA_PUBLIC_KEYS
        .into_iter()
        .chain(Store::CAPTCHA_PRIVATE_KEYS)
    {
        let Some(value) = body.remove(name) else {
            continue;
        };
        let text = if name.ends_with("_enabled") {
            match value {
                Value::Null => false,
                Value::Bool(v) => v,
                _ => return Err(Error::BadInput),
            }
            .to_string()
        } else {
            let raw = match value {
                Value::String(v) => v,
                Value::Null => String::new(),
                _ => return Err(Error::BadInput),
            };
            match name {
                "tencent_captcha_region" if raw != "intl" => "cn".into(),
                "aliyun_captcha_region" if raw != "sgp" => "cn".into(),
                "tencent_captcha_app_id"
                | "tencent_captcha_cloud_secret_id"
                | "tencent_captcha_app_secret_key"
                | "tencent_captcha_cloud_secret_key"
                | "aliyun_captcha_access_key_secret" => raw.trim().to_owned(),
                _ => raw,
            }
        };
        if Store::CAPTCHA_PRIVATE_KEYS.contains(&name)
            && name != "aliyun_captcha_access_key_id"
            && text.is_empty()
        {
            continue;
        }
        patch.insert(name, Zeroizing::new(text));
    }
    Ok(patch)
}

pub(in crate::settings) struct Prepared {
    before: Patch,
    updates: Patch,
}

impl Store {
    async fn captcha_snapshot(&self, db: &mut SqliteConnection) -> Result<Patch, Error> {
        let public: Vec<(String, String)> =
            sqlx::query_as("SELECT name,value FROM captcha_public_settings")
                .fetch_all(&mut *db)
                .await?;
        let private: Vec<(String, Vec<u8>)> =
            sqlx::query_as("SELECT name,envelope FROM captcha_private_settings")
                .fetch_all(db)
                .await?;
        let mut result = Patch::new();
        for (name, value) in public {
            if let Some(&key) = Self::CAPTCHA_PUBLIC_KEYS.iter().find(|&&k| k == name) {
                result.insert(key, Zeroizing::new(value));
            }
        }
        for (name, blob) in private {
            if let Some(&key) = Self::CAPTCHA_PRIVATE_KEYS.iter().find(|&&k| k == name) {
                let bytes = self.open_captcha_value(key, &blob)?;
                let value = std::str::from_utf8(&bytes).map_err(|_| Error::Unavailable)?;
                result.insert(key, Zeroizing::new(value.to_owned()));
            }
        }
        Ok(result)
    }

    pub(in crate::settings) async fn prepare_captcha_patch(
        &self,
        patch: &Patch,
    ) -> Result<Option<Prepared>, Error> {
        if patch.is_empty() {
            return Ok(None);
        }
        let mut tx = self.0.begin().await?;
        let before = self.captcha_snapshot(&mut tx).await?;
        tx.commit().await?;
        let get = |k: &str| {
            patch
                .get(k)
                .or_else(|| before.get(k))
                .map(|v| v.as_str())
                .unwrap_or("")
        };
        let changed = |k: &str| {
            patch
                .get(k)
                .is_some_and(|v| v.as_str() != before.get(k).map(|v| v.as_str()).unwrap_or(""))
        };
        let required = |key, msg| {
            if get(key).is_empty() {
                Err(Error::CaptchaInput(msg))
            } else {
                Ok(())
            }
        };
        let enabled = [
            "turnstile_enabled",
            "tencent_captcha_enabled",
            "aliyun_captcha_enabled",
        ]
        .map(|k| get(k) == "true");
        if enabled.into_iter().filter(|v| *v).count() > 1 {
            return Err(Error::CaptchaInput(
                "Multiple captcha providers (Cloudflare Turnstile / Tencent Captcha / Aliyun Captcha) cannot be enabled at the same time",
            ));
        }
        if patch
            .get("turnstile_enabled")
            .is_some_and(|v| v.as_str() == "true")
        {
            if patch.get("turnstile_site_key").is_none_or(|v| v.is_empty()) {
                return Err(Error::CaptchaInput(
                    "Turnstile Site Key is required when enabled",
                ));
            }
            required(
                "turnstile_secret_key",
                "Turnstile Secret Key is required when enabled",
            )?;
            if changed("turnstile_site_key") || changed("turnstile_secret_key") {
                probe::turnstile(get("turnstile_secret_key")).await?;
            }
        }
        if enabled[1] {
            let id = get("tencent_captcha_app_id");
            if !id.bytes().all(|b| b.is_ascii_digit()) || id.parse::<u64>().unwrap_or(0) == 0 {
                return Err(Error::CaptchaInput(
                    "Tencent Captcha CaptchaAppId must be a positive integer when enabled",
                ));
            }
            required(
                "tencent_captcha_app_secret_key",
                "Tencent Captcha AppSecretKey is required when enabled",
            )?;
            required(
                "tencent_captcha_cloud_secret_id",
                "Tencent Cloud SecretId is required when Tencent Captcha is enabled",
            )?;
            required(
                "tencent_captcha_cloud_secret_key",
                "Tencent Cloud SecretKey is required when Tencent Captcha is enabled",
            )?;
        }
        if enabled[2] {
            required(
                "aliyun_captcha_scene_id",
                "Aliyun Captcha Scene ID is required when enabled",
            )?;
            required(
                "aliyun_captcha_prefix",
                "Aliyun Captcha Prefix is required when enabled",
            )?;
            required(
                "aliyun_captcha_access_key_id",
                "Aliyun Captcha AccessKey ID is required when enabled",
            )?;
            required(
                "aliyun_captcha_access_key_secret",
                "Aliyun Captcha AccessKey Secret is required when enabled",
            )?;
            let region = |v: &str| if v == "sgp" { "sgp" } else { "cn" };
            if [
                "aliyun_captcha_access_key_id",
                "aliyun_captcha_access_key_secret",
                "aliyun_captcha_scene_id",
            ]
            .into_iter()
            .any(changed)
                || region(get("aliyun_captcha_region"))
                    != region(
                        before
                            .get("aliyun_captcha_region")
                            .map(|v| v.as_str())
                            .unwrap_or(""),
                    )
            {
                probe::aliyun(
                    get("aliyun_captcha_access_key_id"),
                    get("aliyun_captcha_access_key_secret"),
                    get("aliyun_captcha_scene_id"),
                    get("aliyun_captcha_region"),
                )
                .await?;
            }
        }
        let updates = patch
            .iter()
            .filter(|(k, _)| changed(k))
            .map(|(&k, v)| (k, v.clone()))
            .collect();
        Ok(Some(Prepared { before, updates }))
    }
    pub(in crate::settings) async fn save_captcha_patch(
        &self,
        db: &mut SqliteConnection,
        prepared: Prepared,
    ) -> Result<Vec<&'static str>, Error> {
        if self.captcha_snapshot(db).await? != prepared.before {
            return Err(Error::CaptchaConflict);
        }
        let mut fields = Vec::new();
        for (name, value) in prepared.updates {
            if Self::CAPTCHA_PRIVATE_KEYS.contains(&name) {
                let blob = self.seal_captcha_value(name, &value)?;
                sqlx::query("INSERT INTO captcha_private_settings(name,configured,envelope) VALUES(?,?,?) ON CONFLICT(name) DO UPDATE SET configured=excluded.configured,envelope=excluded.envelope").bind(name).bind(!value.is_empty()).bind(blob).execute(&mut *db).await?;
            } else {
                sqlx::query("INSERT INTO captcha_public_settings(name,value) VALUES(?,?) ON CONFLICT(name) DO UPDATE SET value=excluded.value").bind(name).bind(value.as_str()).execute(&mut *db).await?;
            }
            fields.push(name);
        }
        Ok(fields)
    }
}
