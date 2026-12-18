use super::Error;
use crate::Store;
use serde_json::{Map, Value};
use sqlx::SqliteConnection;
use std::collections::BTreeMap;
use zeroize::Zeroizing;

const ENABLED: &str = "dingtalk_connect_enabled";
const ID: &str = "dingtalk_connect_client_id";
const SECRET: &str = "dingtalk_connect_client_secret";
const REDIRECT: &str = "dingtalk_connect_redirect_url";
const POLICY: &str = "dingtalk_connect_corp_restriction_policy";
const BYPASS: &str = "dingtalk_connect_bypass_registration";
const EMAIL: &str = "dingtalk_connect_sync_corp_email";
const NAME: &str = "dingtalk_connect_sync_display_name";
const DEPT: &str = "dingtalk_connect_sync_dept";
const INTERNAL_FLAGS: [&str; 4] = [BYPASS, EMAIL, NAME, DEPT];
const KEYS: &[&str] = &[
    ENABLED,
    ID,
    SECRET,
    REDIRECT,
    POLICY,
    "dingtalk_connect_internal_corp_id",
    BYPASS,
    EMAIL,
    NAME,
    DEPT,
    "dingtalk_connect_sync_corp_email_attr_key",
    "dingtalk_connect_sync_corp_email_attr_name",
    "dingtalk_connect_sync_display_name_attr_key",
    "dingtalk_connect_sync_display_name_attr_name",
    "dingtalk_connect_sync_dept_attr_key",
    "dingtalk_connect_sync_dept_attr_name",
];

pub(super) type Patch = BTreeMap<&'static str, Zeroizing<String>>;

fn flag(key: &str) -> bool {
    key == ENABLED || INTERNAL_FLAGS.contains(&key)
}
fn default_value(key: &str) -> &'static str {
    match key {
        POLICY => "none",
        "dingtalk_connect_sync_corp_email_attr_key" => "dingtalk_email",
        "dingtalk_connect_sync_corp_email_attr_name" => "钉钉企业邮箱",
        "dingtalk_connect_sync_display_name_attr_key" => "dingtalk_name",
        "dingtalk_connect_sync_display_name_attr_name" => "钉钉姓名",
        "dingtalk_connect_sync_dept_attr_key" => "dingtalk_department",
        "dingtalk_connect_sync_dept_attr_name" => "钉钉部门",
        _ => "",
    }
}

pub(super) fn take_changes(body: &mut Map<String, Value>) -> Result<Patch, Error> {
    let mut patch = Patch::new();
    for &key in KEYS {
        let Some(value) = body.remove(key) else {
            continue;
        };
        let value = match value {
            Value::Null => continue,
            Value::Bool(b) if flag(key) => b.to_string(),
            Value::String(s) if !flag(key) => s,
            _ => return Err(Error::BadInput),
        };
        let value = Zeroizing::new(value);
        let text = value.trim();
        if key == SECRET && text.is_empty() {
            continue;
        }
        let text = if key == POLICY && text == "whitelist" {
            "none"
        } else {
            text
        };
        patch.insert(key, Zeroizing::new(text.into()));
    }
    Ok(patch)
}

fn deployment(key: &str, fallback: &str) -> Zeroizing<String> {
    let env = Zeroizing::new(std::env::var(key.to_ascii_uppercase()).unwrap_or_default());
    let value = env.trim();
    Zeroizing::new(if value.is_empty() { fallback } else { value }.to_owned())
}

fn effective_value(raw: Option<&str>, key: &str) -> Zeroizing<String> {
    if key == ENABLED
        && let Some(value) = raw
    {
        return Zeroizing::new((value == "true").to_string());
    }
    let env = deployment(key, default_value(key));
    let stored = raw.map(str::trim).filter(|s| !s.is_empty());
    let value = stored.unwrap_or(&env);
    if flag(key) {
        let on = value.eq_ignore_ascii_case("true")
            || stored.is_none() && matches!(value, "1" | "t" | "T");
        return Zeroizing::new(on.to_string());
    }
    Zeroizing::new(
        if key == POLICY && value == "whitelist" {
            "none"
        } else {
            value
        }
        .to_owned(),
    )
}

fn effective(raw: &Patch) -> Patch {
    let mut cfg: Patch = KEYS
        .iter()
        .map(|&k| (k, effective_value(raw.get(k).map(|v| v.as_str()), k)))
        .collect();
    if cfg[POLICY].as_str() != "internal_only" {
        for key in INTERNAL_FLAGS {
            cfg.insert(key, Zeroizing::new("false".into()));
        }
    }
    cfg
}

async fn stored(store: &Store, db: &mut SqliteConnection) -> Result<Patch, Error> {
    let rows: Vec<(String, Vec<u8>)> =
        sqlx::query_as("SELECT name,envelope FROM dingtalk_connect_settings")
            .fetch_all(db)
            .await?;
    let mut fields = Patch::new();
    for (name, envelope) in rows {
        let key = KEYS
            .iter()
            .copied()
            .find(|&k| k == name)
            .ok_or(Error::Unavailable)?;
        fields.insert(key, open(store, key, &envelope)?);
    }
    Ok(fields)
}

fn open(store: &Store, key: &str, envelope: &[u8]) -> Result<Zeroizing<String>, Error> {
    let bytes = store
        .archive_open(key, envelope)
        .map_err(|_| Error::Unavailable)?;
    Ok(Zeroizing::new(
        std::str::from_utf8(&bytes)
            .map_err(|_| Error::Unavailable)?
            .into(),
    ))
}

async fn stored_enabled(
    store: &Store,
    db: &mut SqliteConnection,
) -> Result<Option<Zeroizing<String>>, Error> {
    let row: Option<Vec<u8>> =
        sqlx::query_scalar("SELECT envelope FROM dingtalk_connect_settings WHERE name=?")
            .bind(ENABLED)
            .fetch_optional(db)
            .await?;
    row.as_deref()
        .map(|bytes| open(store, ENABLED, bytes))
        .transpose()
}

impl Store {
    pub(crate) async fn dingtalk_binding_available(
        &self,
        db: &mut SqliteConnection,
    ) -> Result<bool, crate::auth::Error> {
        let raw = stored_enabled(self, db)
            .await
            .map_err(|_| crate::auth::Error::Unavailable)?;
        Ok(raw
            .as_ref()
            .is_none_or(|v| v.trim().is_empty() || v.as_str() == "true"))
    }
}

pub(super) async fn public_enabled(
    store: &Store,
    db: &mut SqliteConnection,
) -> Result<bool, Error> {
    let raw = stored_enabled(store, db).await?;
    Ok(effective_value(raw.as_ref().map(|v| v.as_str()), ENABLED).as_str() == "true")
}

pub(super) async fn read(
    store: &Store,
    db: &mut SqliteConnection,
) -> Result<Map<String, Value>, Error> {
    let mut output = Map::new();
    for (key, value) in effective(&stored(store, db).await?) {
        if key == SECRET {
            output.insert(
                "dingtalk_connect_client_secret_configured".into(),
                (!value.is_empty()).into(),
            );
        } else {
            output.insert(
                key.into(),
                if flag(key) {
                    (value.as_str() == "true").into()
                } else {
                    value.as_str().into()
                },
            );
        }
    }
    Ok(output)
}

async fn write(
    store: &Store,
    db: &mut SqliteConnection,
    key: &str,
    value: &str,
) -> Result<(), Error> {
    let blob = store
        .archive_seal(key, value.as_bytes())
        .map_err(|_| Error::Unavailable)?;
    sqlx::query("INSERT INTO dingtalk_connect_settings(name,envelope) VALUES(?,?) ON CONFLICT(name) DO UPDATE SET envelope=excluded.envelope")
        .bind(key).bind(blob).execute(db).await?;
    Ok(())
}

fn validate(cfg: &Patch) -> Result<(), Error> {
    for (key, message) in [
        (ID, "DingTalk Client ID is required when enabled"),
        (REDIRECT, "DingTalk Redirect URL is required when enabled"),
        (SECRET, "DingTalk Client Secret is required when enabled"),
    ] {
        if cfg[key].is_empty() {
            return Err(Error::DingtalkInput(message));
        }
    }
    if !super::oidc::Config::absolute(&cfg[REDIRECT]) {
        return Err(Error::DingtalkInput(
            "DingTalk Redirect URL must be an absolute http(s) URL",
        ));
    }
    Ok(())
}

pub(super) async fn save(
    store: &Store,
    db: &mut SqliteConnection,
    patch: &Patch,
) -> Result<Vec<&'static str>, Error> {
    if patch.is_empty() {
        return Ok(vec![]);
    }
    let old = stored(store, db).await?;
    let mut raw = old.clone();
    raw.extend(patch.clone());
    if effective(&raw)[ENABLED].as_str() == "true" {
        for &key in [ID, REDIRECT].iter() {
            if patch.get(key).is_some_and(|v| v.is_empty()) {
                return Err(Error::DingtalkInput(if key == ID {
                    "DingTalk Client ID is required when enabled"
                } else {
                    "DingTalk Redirect URL is required when enabled"
                }));
            }
        }
        if patch.get(POLICY).is_some_and(|v| v.is_empty()) {
            raw.insert(
                POLICY,
                effective_value(old.get(POLICY).map(|v| v.as_str()), POLICY),
            );
        }
        for &key in KEYS {
            if key.contains("_attr_") && raw.get(key).is_some_and(|v| v.is_empty()) {
                raw.insert(key, Zeroizing::new(default_value(key).into()));
            }
        }
        let cfg = effective(&raw);
        validate(&cfg)?;
        if cfg[POLICY].as_str() != "internal_only" {
            for key in INTERNAL_FLAGS {
                raw.insert(key, Zeroizing::new("false".into()));
            }
        }
    }
    let mut changed = Vec::new();
    for (&key, value) in &raw {
        if old.get(key) != Some(value) {
            write(store, db, key, value).await?;
            changed.push(key);
        }
    }
    Ok(changed)
}

pub(super) async fn ensure_attributes(db: &mut SqliteConnection, cfg: &Map<String, Value>) {
    for (sync, kind, description) in [
        (NAME, "text", "钉钉 internal_only 登录时同步的钉钉姓名"),
        (EMAIL, "email", "钉钉 internal_only 登录时同步的企业邮箱"),
        (
            DEPT,
            "text",
            "钉钉 internal_only 登录时同步的完整部门路径（如：公司/研发部）",
        ),
    ] {
        if cfg[sync].as_bool() == Some(true)
            && Store::ensure_sync_attribute(
                db,
                cfg[&format!("{sync}_attr_key")]
                    .as_str()
                    .unwrap_or_default(),
                cfg[&format!("{sync}_attr_name")]
                    .as_str()
                    .unwrap_or_default(),
                kind,
                description,
            )
            .await
            .is_err()
        {
            eprintln!("Unable to synchronize DingTalk attribute definition ({sync})");
        }
    }
}

pub(crate) struct Authorization {
    pub url: reqwest::Url,
    pub client_id: String,
    pub redirect: String,
    pub scopes: String,
    pub secret: Zeroizing<String>,
    pub token_url: String,
    pub info_url: reqwest::Url,
    pub frontend: String,
    pub policy: String,
    pub require_email: bool,
}

impl Store {
    pub(crate) async fn dingtalk_authorization(&self) -> Result<Authorization, crate::auth::Error> {
        let mut db = self.0.acquire().await?;
        use crate::auth::Error as AuthError;
        let cfg = effective(
            &stored(self, &mut db)
                .await
                .map_err(|_| AuthError::Unavailable)?,
        );
        if cfg[ENABLED].as_str() != "true" {
            return Err(AuthError::DingtalkDisabled);
        }
        let url = deployment(
            "dingtalk_connect_authorize_url",
            "https://login.dingtalk.com/oauth2/auth",
        );
        let token = deployment(
            "dingtalk_connect_token_url",
            "https://api.dingtalk.com/v1.0/oauth2/userAccessToken",
        );
        let info = deployment(
            "dingtalk_connect_userinfo_url",
            "https://api.dingtalk.com/v1.0/contact/users/me",
        );
        let front = deployment(
            "dingtalk_connect_frontend_redirect_url",
            "/auth/dingtalk/callback",
        );
        let relative = front.starts_with('/')
            && !front.starts_with("//")
            && !front.contains(['\r', '\n', '\\']);
        for (field, message) in [
            (&cfg[ID], "dingtalk oauth client id not configured"),
            (&cfg[REDIRECT], "dingtalk oauth redirect url not configured"),
        ] {
            if field.is_empty() {
                return Err(AuthError::OAuthConfig(message));
            }
        }
        for (value, message) in [
            (&url, "dingtalk oauth authorize url invalid"),
            (&token, "dingtalk oauth token url invalid"),
            (&info, "dingtalk oauth userinfo url invalid"),
            (&cfg[REDIRECT], "dingtalk oauth redirect url invalid"),
        ] {
            if !super::oidc::Config::absolute(value) {
                return Err(AuthError::OAuthConfig(message));
            }
        }
        if !relative && !super::oidc::Config::absolute(&front) {
            return Err(AuthError::OAuthConfig(
                "dingtalk oauth frontend redirect url invalid",
            ));
        }
        if cfg[SECRET].is_empty() {
            return Err(AuthError::OAuthConfig(
                "dingtalk oauth client secret not configured",
            ));
        }
        if deployment("dingtalk_connect_dingtalk_app_kind", "internal_app").as_str()
            != "internal_app"
        {
            return Err(AuthError::OAuthConfig(
                "dingtalk: dingtalk_app_kind must be internal_app",
            ));
        }
        Ok(Authorization {
            url: reqwest::Url::parse(&url)
                .map_err(|_| AuthError::OAuthConfig("invalid dingtalk authorize url"))?,
            secret: cfg[SECRET].clone(),
            token_url: token.to_string(),
            info_url: reqwest::Url::parse(&info)
                .map_err(|_| AuthError::OAuthConfig("invalid dingtalk userinfo url"))?,
            frontend: front.to_string(),
            policy: cfg[POLICY].to_string(),
            require_email: matches!(
                deployment("dingtalk_connect_require_email", "true").as_str(),
                "1" | "t" | "T" | "true" | "True" | "TRUE"
            ),
            client_id: cfg[ID].to_string(),
            redirect: cfg[REDIRECT].to_string(),
            scopes: deployment("dingtalk_connect_scopes", "openid").to_string(),
        })
    }

    pub(crate) async fn dingtalk_member_signup_allowed(
        &self,
        db: &mut SqliteConnection,
        member_app: &str,
        corp_user_id: &str,
    ) -> Result<bool, crate::auth::Error> {
        if member_app.is_empty() || corp_user_id.is_empty() {
            return Ok(false);
        }
        let cfg = effective(
            &stored(self, db)
                .await
                .map_err(|_| crate::auth::Error::Unavailable)?,
        );
        Ok(cfg[ENABLED].as_str() == "true"
            && cfg[POLICY].as_str() == "internal_only"
            && cfg[BYPASS].as_str() == "true"
            && cfg[ID].as_str() == member_app
            && validate(&cfg).is_ok()
            && deployment("dingtalk_connect_dingtalk_app_kind", "internal_app").as_str()
                == "internal_app")
    }

    #[cfg(feature = "legacy-postgres")]
    pub const DINGTALK_CONNECT_KEYS: &'static [&'static str] = KEYS;

    #[cfg(feature = "legacy-postgres")]
    pub async fn import_dingtalk_fields(
        &self,
        db: &mut SqliteConnection,
        fields: BTreeMap<String, String>,
    ) -> anyhow::Result<()> {
        use anyhow::{anyhow, ensure};
        ensure!(
            fields.keys().all(|k| KEYS.contains(&k.as_str())),
            "unexpected DingTalk setting"
        );
        let raw = stored(self, db)
            .await
            .map_err(|_| anyhow!("cannot read target DingTalk settings"))?;
        let identical = |raw: &Patch| {
            raw.len() == fields.len()
                && fields.iter().all(|(k, v)| {
                    raw.get(k.as_str())
                        .is_some_and(|stored| stored.as_str() == v)
                })
        };
        if !raw.is_empty() {
            ensure!(
                identical(&raw),
                "target DingTalk settings conflict with source"
            );
            return Ok(());
        }
        for (key, value) in &fields {
            write(self, db, key, value)
                .await
                .map_err(|_| anyhow!("cannot install DingTalk setting"))?;
        }
        ensure!(
            identical(
                &stored(self, db)
                    .await
                    .map_err(|_| anyhow!("cannot read installed DingTalk settings"))?
            ),
            "DingTalk settings readback mismatch"
        );
        Ok(())
    }
}

#[cfg(all(test, feature = "legacy-postgres"))]
mod tests {
    use super::*;
    #[tokio::test]
    async fn migration_checks_raw_values_and_key_presence_before_reuse() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("app.sqlite")).await.unwrap();
        let fields = BTreeMap::from([
            (ENABLED.into(), " TRUE ".to_string()),
            (SECRET.into(), "fixture".into()),
            (POLICY.into(), "".into()),
        ]);
        let mut tx = store.0.begin().await.unwrap();
        store
            .import_dingtalk_fields(&mut tx, fields.clone())
            .await
            .unwrap();
        store
            .import_dingtalk_fields(&mut tx, fields.clone())
            .await
            .unwrap();
        let mut missing = fields.clone();
        missing.remove(POLICY);
        assert!(
            store
                .import_dingtalk_fields(&mut tx, missing)
                .await
                .is_err()
        );
        let mut conflict = fields;
        conflict.insert(SECRET.into(), "different".into());
        assert!(
            store
                .import_dingtalk_fields(&mut tx, conflict)
                .await
                .is_err()
        );
        let raw = stored(&store, &mut tx).await.ok().unwrap();
        assert_eq!(raw[SECRET].as_str(), "fixture");
        assert!(!raw.contains_key(ID));
        assert!(!public_enabled(&store, &mut tx).await.ok().unwrap());
    }
}

#[derive(PartialEq)]
pub(crate) struct SyncFields {
    pub email: Option<String>,
    pub name: Option<String>,
    pub dept: Option<String>,
}
impl Store {
    pub(crate) async fn dingtalk_sync_fields(
        &self,
        db: &mut SqliteConnection,
        app: &str,
    ) -> Result<Option<SyncFields>, crate::auth::Error> {
        if app.is_empty() {
            return Ok(None);
        }
        let cfg = effective(
            &stored(self, db)
                .await
                .map_err(|_| crate::auth::Error::Unavailable)?,
        );
        if cfg[ENABLED].as_str() != "true"
            || cfg[POLICY].as_str() != "internal_only"
            || cfg[ID].as_str() != app
        {
            return Ok(None);
        }
        let key = |flag| {
            (cfg[flag].as_str() == "true")
                .then(|| cfg[format!("{flag}_attr_key").as_str()].to_string())
        };
        let fields = SyncFields {
            email: key(EMAIL),
            name: key(NAME),
            dept: key(DEPT),
        };
        Ok(
            (fields.name.is_some() || fields.email.is_some() || fields.dept.is_some())
                .then_some(fields),
        )
    }
}
