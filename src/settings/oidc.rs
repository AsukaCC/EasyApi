use super::Error;
use crate::Store;
use serde_json::{Map, Value};
use sqlx::SqliteConnection;
use std::collections::BTreeMap;
use zeroize::Zeroizing;

const ENABLED: &str = "oidc_connect_enabled";
const NAME: &str = "oidc_connect_provider_name";
const SECRET: &str = "oidc_connect_client_secret";
const SKEW: &str = "oidc_connect_clock_skew_seconds";
const PKCE: &str = "oidc_connect_use_pkce";
const VALIDATE: &str = "oidc_connect_validate_id_token";
const VERIFIED: &str = "oidc_connect_require_email_verified";
const PRIVATE: &[&str] = &[
    "oidc_connect_client_id",
    SECRET,
    "oidc_connect_issuer_url",
    "oidc_connect_discovery_url",
    "oidc_connect_authorize_url",
    "oidc_connect_token_url",
    "oidc_connect_userinfo_url",
    "oidc_connect_jwks_url",
    "oidc_connect_scopes",
    "oidc_connect_redirect_url",
    "oidc_connect_frontend_redirect_url",
    "oidc_connect_token_auth_method",
    PKCE,
    VALIDATE,
    "oidc_connect_allowed_signing_algs",
    SKEW,
    VERIFIED,
    "oidc_connect_userinfo_email_path",
    "oidc_connect_userinfo_id_path",
    "oidc_connect_userinfo_username_path",
];

fn keys() -> impl Iterator<Item = &'static str> {
    [ENABLED, NAME].into_iter().chain(PRIVATE.iter().copied())
}

fn boolean(k: &str) -> bool {
    matches!(k, ENABLED | PKCE | VALIDATE | VERIFIED)
}

fn default_value(k: &str) -> &'static str {
    match k {
        PKCE | VALIDATE => "true",
        ENABLED | VERIFIED => "false",
        NAME => "OIDC",
        SKEW => "120",
        "oidc_connect_scopes" => "openid email profile",
        "oidc_connect_frontend_redirect_url" => "/auth/oidc/callback",
        "oidc_connect_token_auth_method" => "client_secret_post",
        "oidc_connect_allowed_signing_algs" => "RS256,ES256,PS256",
        _ => "",
    }
}

pub(super) type Patch = BTreeMap<&'static str, Zeroizing<String>>;

pub(super) fn take_changes(body: &mut Map<String, Value>) -> Result<Patch, Error> {
    let mut patch = Patch::new();
    for key in keys() {
        let Some(value) = body.remove(key) else {
            continue;
        };
        let raw = match value {
            Value::Null => continue,
            Value::Bool(b) if boolean(key) => b.to_string(),
            Value::Number(n) if key == SKEW => n.as_i64().ok_or(Error::BadInput)?.to_string(),
            Value::String(s) if !boolean(key) && key != SKEW => s,
            _ => return Err(Error::BadInput),
        };
        let raw = Zeroizing::new(raw);
        if key == SECRET && raw.trim().is_empty() {
            continue;
        }
        patch.insert(key, Zeroizing::new(raw.trim().to_owned()));
    }
    Ok(patch)
}

pub(crate) struct Config(Patch);

impl Config {
    pub(crate) fn text(&self, key: &str) -> &str {
        self.0.get(key).map(|v| v.as_str()).unwrap_or_default()
    }
    pub(crate) fn flag(&self, key: &str) -> bool {
        self.text(key) == "true"
    }

    pub(crate) fn absolute(url: &str) -> bool {
        !url.contains(['\r', '\n', '\\'])
            && reqwest::Url::parse(url).is_ok_and(|u| {
                matches!(u.scheme(), "http" | "https") && u.has_host() && u.fragment().is_none()
            })
    }
    fn validate(&self) -> Result<(), (&'static str, &'static str)> {
        if self.text("oidc_connect_client_id").is_empty() {
            return Err((
                "OIDC Client ID is required when enabled",
                "oauth client id not configured",
            ));
        }
        if self.text("oidc_connect_issuer_url").is_empty() {
            return Err((
                "OIDC Issuer URL is required when enabled",
                "oauth issuer url not configured",
            ));
        }
        if self.text("oidc_connect_redirect_url").is_empty() {
            return Err((
                "OIDC Redirect URL is required when enabled",
                "oauth redirect url not configured",
            ));
        }
        for (key, admin_error, login_error) in [
            (
                "oidc_connect_issuer_url",
                "OIDC Issuer URL must be an absolute http(s) URL",
                "oauth issuer url invalid",
            ),
            (
                "oidc_connect_discovery_url",
                "OIDC Discovery URL must be an absolute http(s) URL",
                "oauth discovery url invalid",
            ),
            (
                "oidc_connect_authorize_url",
                "OIDC Authorize URL must be an absolute http(s) URL",
                "oauth authorize url invalid",
            ),
            (
                "oidc_connect_token_url",
                "OIDC Token URL must be an absolute http(s) URL",
                "oauth token url invalid",
            ),
            (
                "oidc_connect_userinfo_url",
                "OIDC UserInfo URL must be an absolute http(s) URL",
                "oauth userinfo url invalid",
            ),
            (
                "oidc_connect_redirect_url",
                "OIDC Redirect URL must be an absolute http(s) URL",
                "oauth redirect url invalid",
            ),
            (
                "oidc_connect_jwks_url",
                "OIDC JWKS URL must be an absolute http(s) URL",
                "oauth jwks url invalid",
            ),
        ] {
            let url = self.text(key);
            if !url.is_empty() && !Self::absolute(url) {
                return Err((admin_error, login_error));
            }
        }
        let front = self.text("oidc_connect_frontend_redirect_url");
        if !(front.starts_with('/')
            && !front.starts_with("//")
            && !front.contains(['\r', '\n', '\\'])
            || Self::absolute(front))
        {
            return Err((
                "OIDC Frontend Redirect URL is invalid",
                "oauth frontend redirect url invalid",
            ));
        }
        if !self
            .text("oidc_connect_scopes")
            .split_whitespace()
            .any(|s| s.eq_ignore_ascii_case("openid"))
        {
            return Err((
                "OIDC scopes must contain openid",
                "oauth scopes must contain openid",
            ));
        }
        match self.text("oidc_connect_token_auth_method") {
            "none" => {}
            "client_secret_basic" | "client_secret_post" => {
                if self.text(SECRET).is_empty() {
                    return Err((
                        "OIDC Client Secret is required when enabled",
                        "oauth client secret not configured",
                    ));
                }
            }
            _ => {
                return Err((
                    "OIDC Token Auth Method must be one of client_secret_post/client_secret_basic/none",
                    "oauth token_auth_method invalid",
                ));
            }
        }
        if !self
            .text(SKEW)
            .parse::<i64>()
            .is_ok_and(|v| (0..=600).contains(&v))
        {
            return Err((
                "OIDC clock skew seconds must be between 0 and 600",
                "oauth clock skew must be between 0 and 600",
            ));
        }
        Ok(())
    }
}

async fn stored(store: &Store, db: &mut SqliteConnection) -> Result<Patch, Error> {
    let mut fields = Patch::new();
    let (enabled,name):(Option<bool>,Option<String>)=sqlx::query_as("SELECT oidc_connect_enabled,oidc_connect_provider_name FROM panel_settings WHERE singleton=1").fetch_one(&mut *db).await?;
    if let Some(v) = enabled {
        fields.insert(ENABLED, Zeroizing::new(v.to_string()));
    }
    if let Some(v) = name {
        fields.insert(NAME, Zeroizing::new(v));
    }
    let rows: Vec<(String, Vec<u8>)> =
        sqlx::query_as("SELECT name,envelope FROM oidc_connect_settings")
            .fetch_all(db)
            .await?;
    for (name, blob) in rows {
        let key = PRIVATE
            .iter()
            .copied()
            .find(|k| *k == name)
            .ok_or(Error::Unavailable)?;
        let plain = store
            .archive_open(key, &blob)
            .map_err(|_| Error::Unavailable)?;
        let value = std::str::from_utf8(&plain).map_err(|_| Error::Unavailable)?;
        fields.insert(key, Zeroizing::new(value.into()));
    }
    Ok(fields)
}

fn effective(raw: &Patch) -> Config {
    let mut config = Patch::new();
    for key in keys() {
        let env = Zeroizing::new(std::env::var(key.to_ascii_uppercase()).unwrap_or_default());
        let stored = raw.get(key).map(|v| v.trim());
        let mut text = stored
            .filter(|s| {
                !s.is_empty()
                    || boolean(key)
                    || key.starts_with("oidc_connect_userinfo_") && key.ends_with("_path")
            })
            .unwrap_or_else(|| {
                if env.trim().is_empty() {
                    default_value(key)
                } else {
                    env.trim()
                }
            })
            .to_owned();
        if boolean(key) {
            let on = if stored.is_some() {
                text == "true"
            } else {
                matches!(text.as_str(), "1" | "t" | "T" | "true" | "TRUE" | "True")
            };
            text = on.to_string();
        } else if key == "oidc_connect_token_auth_method" {
            text.make_ascii_lowercase();
        } else if key == SKEW && text.parse::<i64>().is_err() {
            text = "120".into();
        }
        config.insert(key, Zeroizing::new(text));
    }
    Config(config)
}

pub(super) async fn read(
    store: &Store,
    db: &mut SqliteConnection,
) -> Result<Map<String, Value>, Error> {
    let cfg = effective(&stored(store, db).await?);
    let mut data = Map::new();
    for key in keys() {
        if key == SECRET {
            data.insert(
                "oidc_connect_client_secret_configured".into(),
                (!cfg.text(key).is_empty()).into(),
            );
        } else {
            let value = if boolean(key) {
                cfg.flag(key).into()
            } else if key == SKEW {
                cfg.text(key)
                    .parse::<i64>()
                    .map_err(|_| Error::Unavailable)?
                    .into()
            } else {
                cfg.text(key).into()
            };
            data.insert(key.into(), value);
        }
    }
    Ok(data)
}

async fn write(
    store: &Store,
    db: &mut SqliteConnection,
    key: &str,
    value: &str,
) -> Result<(), Error> {
    match key {
        ENABLED => {
            sqlx::query("UPDATE panel_settings SET oidc_connect_enabled=? WHERE singleton=1")
                .bind(value == "true")
                .execute(db)
                .await?;
        }
        NAME => {
            sqlx::query("UPDATE panel_settings SET oidc_connect_provider_name=? WHERE singleton=1")
                .bind(value)
                .execute(db)
                .await?;
        }
        _ => {
            let envelope = store
                .archive_seal(key, value.as_bytes())
                .map_err(|_| Error::Unavailable)?;
            sqlx::query("INSERT INTO oidc_connect_settings(name,envelope) VALUES(?,?) ON CONFLICT(name) DO UPDATE SET envelope=excluded.envelope").bind(key).bind(envelope).execute(db).await?;
        }
    }
    Ok(())
}

pub(super) async fn save(
    store: &Store,
    db: &mut SqliteConnection,
    mut patch: Patch,
) -> Result<Vec<&'static str>, Error> {
    if patch.is_empty() {
        return Ok(Vec::new());
    }
    let mut raw = stored(store, db).await?;
    let old = effective(&raw);
    let enabled = patch
        .get(ENABLED)
        .map_or_else(|| old.flag(ENABLED), |s| s.as_str() == "true");
    // Upstream distinguishes read defaults from write defaults for older admin clients.
    for key in [PKCE, VALIDATE] {
        if !enabled {
            patch.remove(key);
        }
        if !raw.contains_key(key) && std::env::var_os(key.to_ascii_uppercase()).is_none() {
            patch
                .entry(key)
                .or_insert_with(|| Zeroizing::new("false".into()));
        }
    }
    if enabled {
        patch.retain(|key, value| !value.is_empty() && !(*key == SKEW && value.as_str() == "0"));
        if old.text(SKEW) == "0" && !patch.contains_key(SKEW) {
            patch.insert(SKEW, Zeroizing::new("120".into()));
        }
    }
    let mut changed = Vec::new();
    for (key, value) in patch {
        if raw.get(key) != Some(&value) {
            raw.insert(key, value);
            changed.push(key);
        }
    }
    if enabled {
        effective(&raw)
            .validate()
            .map_err(|(admin, _)| Error::OidcInput(admin))?;
    }
    for &key in &changed {
        write(store, db, key, &raw[key]).await?;
    }
    Ok(changed)
}

impl Store {
    pub(crate) async fn oidc_configuration(&self) -> Result<Config, crate::auth::Error> {
        use crate::auth::Error as AuthError;
        let mut tx = self.0.begin().await?;
        let mut cfg = effective(
            &stored(self, &mut tx)
                .await
                .map_err(|_| AuthError::Unavailable)?,
        );
        tx.commit().await?;
        if !cfg.flag(ENABLED) {
            return Err(AuthError::OAuthDisabled);
        }
        cfg.validate()
            .map_err(|(_, login)| AuthError::OAuthConfig(login))?;
        cfg.resolve_endpoints().await?;
        Ok(cfg)
    }

    #[cfg(feature = "legacy-postgres")]
    pub const PRIVATE_OIDC_KEYS: &'static [&'static str] = PRIVATE;

    #[cfg(feature = "legacy-postgres")]
    pub async fn import_oidc_fields(
        &self,
        db: &mut SqliteConnection,
        fields: BTreeMap<String, String>,
    ) -> anyhow::Result<()> {
        use anyhow::{anyhow, ensure};
        let mut current = stored(self, db)
            .await
            .map_err(|_| anyhow!("cannot read target OIDC settings"))?;
        current.remove(ENABLED);
        current.remove(NAME);
        ensure!(
            fields.keys().all(|key| PRIVATE.contains(&key.as_str())),
            "unexpected OIDC setting"
        );
        if !current.is_empty() {
            ensure!(
                fields.len() == current.len()
                    && fields
                        .iter()
                        .all(|(k, v)| current.get(k.as_str()).is_some_and(|got| got.as_str() == v)),
                "target OIDC configuration conflicts with source"
            );
            return Ok(());
        }
        for (key, value) in &fields {
            write(self, db, key, value)
                .await
                .map_err(|_| anyhow!("cannot install OIDC settings"))?;
        }
        let checked = stored(self, db)
            .await
            .map_err(|_| anyhow!("cannot read installed OIDC settings"))?;
        ensure!(
            fields
                .iter()
                .all(|(k, v)| checked.get(k.as_str()).is_some_and(|got| got.as_str() == v)),
            "OIDC configuration readback mismatch"
        );
        Ok(())
    }
}

impl Config {
    async fn resolve_endpoints(&mut self) -> Result<(), crate::auth::Error> {
        use crate::auth::Error::OAuthConfig;
        const AUTHORIZE: &str = "oidc_connect_authorize_url";
        const TOKEN: &str = "oidc_connect_token_url";
        const JWKS: &str = "oidc_connect_jwks_url";
        if self.text(AUTHORIZE).is_empty()
            || self.text(TOKEN).is_empty()
            || self.flag(VALIDATE) && self.text(JWKS).is_empty()
        {
            let discovery = match self.text("oidc_connect_discovery_url") {
                "" => format!(
                    "{}/.well-known/openid-configuration",
                    self.text("oidc_connect_issuer_url").trim_end_matches('/')
                ),
                explicit => explicit.to_owned(),
            };
            let client = reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(15))
                .build()
                .map_err(|_| OAuthConfig("oauth discovery resolve failed"))?;
            let doc = crate::auth::oauth_json_body(
                client.get(discovery).header("accept", "application/json"),
            )
            .await
            .ok_or(OAuthConfig("oauth discovery resolve failed"))?;
            for (key, field) in [
                (AUTHORIZE, "authorization_endpoint"),
                (TOKEN, "token_endpoint"),
                ("oidc_connect_userinfo_url", "userinfo_endpoint"),
                (JWKS, "jwks_uri"),
            ] {
                if self.text(key).is_empty()
                    && let Some(url) = doc[field].as_str().map(str::trim).filter(|s| !s.is_empty())
                {
                    if !Self::absolute(url) {
                        return Err(OAuthConfig("invalid oauth discovery endpoint"));
                    }
                    self.0.insert(key, Zeroizing::new(url.into()));
                }
            }
        }
        if self.text(AUTHORIZE).is_empty() {
            return Err(OAuthConfig("oauth authorize url not configured"));
        }
        if self.text(TOKEN).is_empty() {
            return Err(OAuthConfig("oauth token url not configured"));
        }
        if self.flag(VALIDATE) && self.text(JWKS).is_empty() {
            return Err(OAuthConfig("oauth jwks url not configured"));
        }
        Ok(())
    }
}

#[cfg(all(test, feature = "legacy-postgres"))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn import_preserves_missing_flags_and_rejects_mixed_configurations() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("app.sqlite")).await.unwrap();
        let fields = BTreeMap::from([
            (PKCE.to_string(), "false".to_owned()),
            (SECRET.to_string(), "fixture".to_owned()),
        ]);
        let mut tx = store.0.begin().await.unwrap();
        store
            .import_oidc_fields(&mut tx, fields.clone())
            .await
            .unwrap();
        store
            .import_oidc_fields(&mut tx, fields.clone())
            .await
            .unwrap();
        let mut changed = fields.clone();
        changed.insert(SECRET.into(), "different".into());
        assert!(store.import_oidc_fields(&mut tx, changed).await.is_err());
        let mut extra = fields;
        extra.insert(VALIDATE.into(), "false".into());
        assert!(store.import_oidc_fields(&mut tx, extra).await.is_err());
        let raw = stored(&store, &mut tx).await.ok().unwrap();
        assert_eq!(raw.get(PKCE).unwrap().as_str(), "false");
        assert!(!raw.contains_key(VALIDATE) && !raw.contains_key(ENABLED));
        assert_eq!(raw.get(SECRET).unwrap().as_str(), "fixture");
    }
}
