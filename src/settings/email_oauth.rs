use super::Error;
use crate::Store;
use chacha20poly1305::{
    XNonce,
    aead::{Aead, Payload},
};
use serde_json::{Map, Value};
use sqlx::SqliteConnection;
use std::collections::BTreeMap;
use zeroize::Zeroizing;

impl Store {
    pub(crate) async fn email_oauth_secret(
        &self,
        provider: &str,
    ) -> Result<Zeroizing<String>, crate::auth::Error> {
        use crate::auth::Error::Unavailable;
        let blob: Option<Vec<u8>> = sqlx::query_scalar("SELECT CASE WHEN secret_configured THEN secret_envelope END FROM email_oauth_settings WHERE provider=?")
            .bind(provider).fetch_one(&self.0).await?;
        let name = format!("{provider}_oauth_client_secret");
        let raw = if let Some(blob) = blob {
            let (nonce, msg) = blob.split_at_checked(24).ok_or(Unavailable)?;
            let bytes = Zeroizing::new(
                self.1
                    .email_oauth
                    .decrypt(
                        XNonce::from_slice(nonce),
                        Payload {
                            aad: name.as_bytes(),
                            msg,
                        },
                    )
                    .map_err(|_| Unavailable)?,
            );
            Zeroizing::new(
                std::str::from_utf8(&bytes)
                    .map_err(|_| Unavailable)?
                    .trim()
                    .to_owned(),
            )
        } else {
            let env = Zeroizing::new(std::env::var(name.to_ascii_uppercase()).unwrap_or_default());
            Zeroizing::new(env.trim().to_owned())
        };
        if raw.is_empty() {
            return Err(Unavailable);
        }
        Ok(raw)
    }

    pub const EMAIL_OAUTH_KEYS: [&'static str; 10] = [
        "github_oauth_enabled",
        "github_oauth_client_id",
        "github_oauth_client_secret",
        "github_oauth_redirect_url",
        "github_oauth_frontend_redirect_url",
        "google_oauth_enabled",
        "google_oauth_client_id",
        "google_oauth_client_secret",
        "google_oauth_redirect_url",
        "google_oauth_frontend_redirect_url",
    ];
}

pub(super) type Patch = BTreeMap<&'static str, Zeroizing<String>>;

pub(super) fn take_changes(body: &mut Map<String, Value>) -> Result<Patch, Error> {
    let mut patch = Patch::new();
    for name in Store::EMAIL_OAUTH_KEYS {
        let Some(value) = body.remove(name) else {
            continue;
        };
        let raw = match value {
            Value::Null => continue,
            Value::Bool(b) if name.ends_with("_enabled") => b.to_string(),
            Value::String(s) if !name.ends_with("_enabled") => s,
            _ => return Err(Error::BadInput),
        };
        if name.ends_with("_client_secret") && raw.is_empty() {
            continue;
        }
        let raw = Zeroizing::new(raw);
        let value = if name.ends_with("_frontend_redirect_url") && raw.trim().is_empty() {
            "/auth/oauth/callback"
        } else {
            raw.trim()
        };
        patch.insert(name, Zeroizing::new(value.to_owned()));
    }
    Ok(patch)
}

#[derive(sqlx::FromRow)]
struct Row {
    provider: String,
    enabled: Option<String>,
    client_id: Option<String>,
    redirect_url: Option<String>,
    frontend_redirect_url: Option<String>,
    secret_configured: bool,
}

pub(crate) struct Effective {
    pub(crate) enabled: bool,
    pub(crate) client_id: String,
    pub(crate) secret_configured: bool,
    pub(crate) redirect_url: String,
    pub(crate) frontend_redirect_url: String,
}

impl Effective {
    pub(crate) fn available(&self) -> bool {
        self.enabled
            && !self.client_id.is_empty()
            && self.secret_configured
            && crate::mcp_config::valid_panel_frontend_url(&self.redirect_url)
            && ((self.frontend_redirect_url.starts_with('/')
                && !self.frontend_redirect_url.starts_with("//")
                && !self.frontend_redirect_url.contains(['\r', '\n', '\\']))
                || crate::mcp_config::valid_panel_frontend_url(&self.frontend_redirect_url))
    }
}

pub(crate) async fn google_available(db: &mut SqliteConnection) -> Result<bool, sqlx::Error> {
    Ok(
        sqlx::query_as::<_, Row>(&format!("{PROJECTION} WHERE provider='google'"))
            .fetch_one(db)
            .await?
            .effective()
            .available(),
    )
}

impl Row {
    fn effective(self) -> Effective {
        let env = |field: &str| {
            std::env::var(format!("{}_oauth_{field}", self.provider).to_ascii_uppercase())
                .unwrap_or_default()
        };
        let text = |stored: Option<String>, field, default: &str| {
            stored
                .filter(|s| !s.trim().is_empty())
                .or_else(|| {
                    let base = env(field);
                    (!base.trim().is_empty()).then_some(base)
                })
                .map(|s| s.trim().to_owned())
                .unwrap_or_else(|| default.to_owned())
        };
        Effective {
            enabled: self.enabled.map_or_else(
                || {
                    matches!(
                        env("enabled").as_str(),
                        "1" | "t" | "T" | "true" | "TRUE" | "True"
                    )
                },
                |v| v == "true",
            ),
            client_id: text(self.client_id, "client_id", ""),
            secret_configured: self.secret_configured
                || !Zeroizing::new(env("client_secret")).trim().is_empty(),
            redirect_url: text(self.redirect_url, "redirect_url", ""),
            frontend_redirect_url: text(
                self.frontend_redirect_url,
                "frontend_redirect_url",
                "/auth/oauth/callback",
            ),
        }
    }
}

const PROJECTION: &str = "SELECT provider,enabled,client_id,redirect_url,frontend_redirect_url,secret_configured FROM email_oauth_settings";

impl Store {
    pub(crate) async fn email_oauth_config(
        &self,
        provider: &str,
    ) -> Result<Effective, sqlx::Error> {
        Ok(
            sqlx::query_as::<_, Row>(&format!("{PROJECTION} WHERE provider=?"))
                .bind(provider)
                .fetch_one(&self.0)
                .await?
                .effective(),
        )
    }
}

pub(super) async fn read(
    db: &mut SqliteConnection,
    admin: bool,
) -> Result<Map<String, Value>, Error> {
    let rows: Vec<Row> = sqlx::query_as(PROJECTION).fetch_all(db).await?;
    let mut fields = Map::new();
    for row in rows {
        let prefix = format!("{}_oauth_", row.provider);
        let key = |field| format!("{prefix}{field}");
        let cfg = row.effective();
        fields.insert(
            key("enabled"),
            (if admin { cfg.enabled } else { cfg.available() }).into(),
        );
        if admin {
            fields.insert(key("client_id"), cfg.client_id.into());
            fields.insert(
                key("client_secret_configured"),
                cfg.secret_configured.into(),
            );
            fields.insert(key("redirect_url"), cfg.redirect_url.into());
            fields.insert(
                key("frontend_redirect_url"),
                cfg.frontend_redirect_url.into(),
            );
        }
    }
    Ok(fields)
}

pub(super) fn seal(store: &Store, name: &str, raw: &str) -> Result<Vec<u8>, Error> {
    let mut nonce = [0; 24];
    getrandom::fill(&mut nonce).map_err(|_| Error::Unavailable)?;
    let mut blob = nonce.to_vec();
    blob.extend(
        store
            .1
            .email_oauth
            .encrypt(
                XNonce::from_slice(&nonce),
                Payload {
                    aad: name.as_bytes(),
                    msg: raw.as_bytes(),
                },
            )
            .map_err(|_| Error::Unavailable)?,
    );
    Ok(blob)
}

pub(super) async fn save(
    store: &Store,
    db: &mut SqliteConnection,
    patch: &Patch,
) -> Result<Vec<&'static str>, Error> {
    let mut changed = Vec::new();
    // Names and SQL identifiers come exclusively from EMAIL_OAUTH_KEYS.
    for (&name, value) in patch {
        let (provider, column) = name.split_once("_oauth_").expect("fixed settings key");
        let result = if column == "client_secret" {
            let blob = seal(store, name, value)?;
            sqlx::query("UPDATE email_oauth_settings SET secret_envelope=?,secret_configured=? WHERE provider=?")
                .bind(blob).bind(!value.is_empty()).bind(provider).execute(&mut *db).await?
        } else {
            let query = format!(
                "UPDATE email_oauth_settings SET {column}=?1 WHERE provider=?2 AND {column} IS NOT ?1"
            );
            sqlx::query(&query)
                .bind(value.as_str())
                .bind(provider)
                .execute(&mut *db)
                .await?
        };
        if result.rows_affected() > 0 {
            changed.push(name);
        }
    }
    Ok(changed)
}

#[cfg(feature = "legacy-postgres")]
impl Store {
    pub async fn import_email_oauth_setting(
        &self,
        db: &mut SqliteConnection,
        name: &str,
        value: &str,
    ) -> anyhow::Result<()> {
        use anyhow::{Context, ensure};
        ensure!(
            Self::EMAIL_OAUTH_KEYS.contains(&name),
            "unknown OAuth setting"
        );
        let (provider, column) = name
            .split_once("_oauth_")
            .context("invalid OAuth setting name")?;
        if column == "client_secret" {
            let blob = seal(self, name, value)
                .map_err(|_| anyhow::anyhow!("cannot seal imported OAuth credential"))?;
            let (saved,configured): (Vec<u8>, bool) = sqlx::query_as("UPDATE email_oauth_settings SET secret_envelope=?,secret_configured=? WHERE provider=? AND secret_envelope IS NULL RETURNING secret_envelope,secret_configured")
                .bind(blob).bind(!value.trim().is_empty()).bind(provider).fetch_one(db).await?;
            let (nonce, ciphertext) = saved
                .split_at_checked(24)
                .context("invalid OAuth envelope")?;
            let clear = Zeroizing::new(
                self.1
                    .email_oauth
                    .decrypt(
                        XNonce::from_slice(nonce),
                        Payload {
                            aad: name.as_bytes(),
                            msg: ciphertext,
                        },
                    )
                    .map_err(|_| anyhow::anyhow!("cannot verify OAuth credential"))?,
            );
            ensure!(
                configured != value.trim().is_empty() && clear.as_slice() == value.as_bytes(),
                "OAuth credential readback mismatch"
            );
        } else {
            let sql = format!(
                "UPDATE email_oauth_settings SET {column}=? WHERE provider=? AND {column} IS NULL RETURNING {column}"
            );
            let saved: String = sqlx::query_scalar(&sql)
                .bind(value)
                .bind(provider)
                .fetch_one(db)
                .await?;
            ensure!(saved == value, "OAuth setting readback mismatch");
        }
        Ok(())
    }
}
