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
#[cfg(feature = "legacy-postgres")]
mod import;

const AAD: &str = "wechat_connect_settings";
// The historical envelope is also used by the payment authorization flow.
// Only the MP credentials are editable. Other modes are inert legacy import data.
const PAYMENT_FIELDS: &[&str] = &[
    "wechat_connect_mp_enabled",
    "wechat_connect_mp_app_id",
    "wechat_connect_mp_app_secret",
];
#[cfg(feature = "legacy-postgres")]
const NAMES: &[&str] = &[
    "wechat_connect_enabled",
    "wechat_connect_open_enabled",
    "wechat_connect_mp_enabled",
    "wechat_connect_mobile_enabled",
    "wechat_connect_app_id",
    "wechat_connect_app_secret",
    "wechat_connect_open_app_id",
    "wechat_connect_open_app_secret",
    "wechat_connect_mp_app_id",
    "wechat_connect_mp_app_secret",
    "wechat_connect_mobile_app_id",
    "wechat_connect_mobile_app_secret",
    "wechat_connect_mode",
    "wechat_connect_scopes",
    "wechat_connect_redirect_url",
    "wechat_connect_frontend_redirect_url",
];
pub(super) type Patch = BTreeMap<&'static str, Zeroizing<String>>;
type Fields = BTreeMap<String, String>;

impl Store {
    pub(crate) async fn wechat_payment_app(
        &self,
        db: &mut SqliteConnection,
    ) -> Result<Option<String>, sqlx::Error> {
        Ok(self
            .wechat_payment_credentials(db)
            .await?
            .map(|(app, _)| app))
    }
    pub(crate) async fn wechat_payment_credentials(
        &self,
        db: &mut SqliteConnection,
    ) -> Result<Option<(String, Zeroizing<String>)>, sqlx::Error> {
        let fields = load(self, db)
            .await
            .map_err(|_| sqlx::Error::Protocol("WeChat settings unavailable".into()))?;
        Ok((get(&fields, "wechat_connect_enabled") == "true"
            && get(&fields, "wechat_connect_mp_enabled") == "true"
            && !get(&fields, "wechat_connect_mp_app_id").is_empty()
            && !get(&fields, "wechat_connect_mp_app_secret").is_empty())
        .then(|| {
            (
                get(&fields, "wechat_connect_mp_app_id").to_owned(),
                Zeroizing::new(get(&fields, "wechat_connect_mp_app_secret").to_owned()),
            )
        }))
    }
}

pub(super) fn take_changes(body: &mut Map<String, Value>) -> Result<Patch, Error> {
    let mut patch = Patch::new();
    for &name in PAYMENT_FIELDS {
        let Some(value) = body.remove(name) else {
            continue;
        };
        let raw = match value {
            Value::Null => continue,
            Value::Bool(b) if name.ends_with("_enabled") => b.to_string(),
            Value::String(s) if !name.ends_with("_enabled") => s,
            _ => return Err(Error::BadInput),
        };
        let raw = Zeroizing::new(raw);
        if name.ends_with("_secret") && raw.trim().is_empty() {
            continue;
        }
        patch.insert(name, Zeroizing::new(raw.trim().into()));
    }
    Ok(patch)
}

async fn load(store: &Store, db: &mut SqliteConnection) -> Result<Fields, Error> {
    let blob: Option<Vec<u8>> =
        sqlx::query_scalar("SELECT envelope FROM wechat_connect_settings WHERE singleton=1")
            .fetch_optional(db)
            .await?;
    let Some(blob) = blob else {
        return Ok(Fields::new());
    };
    let (nonce, msg) = blob.split_at_checked(24).ok_or(Error::Unavailable)?;
    let bytes = Zeroizing::new(
        store
            .1
            .email_oauth
            .decrypt(
                XNonce::from_slice(nonce),
                Payload {
                    aad: AAD.as_bytes(),
                    msg,
                },
            )
            .map_err(|_| Error::Unavailable)?,
    );
    serde_json::from_slice(&bytes).map_err(|_| Error::Unavailable)
}

fn get<'a>(fields: &'a Fields, name: &str) -> &'a str {
    fields.get(name).map(String::as_str).unwrap_or("")
}

#[cfg(feature = "legacy-postgres")]
fn fill(fields: &mut Fields, name: &str, default: &str) {
    if get(fields, name).is_empty() {
        fields.insert(name.into(), default.into());
    }
}

pub(super) async fn read(
    store: &Store,
    db: &mut SqliteConnection,
) -> Result<Map<String, Value>, Error> {
    let fields = load(store, db).await?;
    let enabled = get(&fields, "wechat_connect_enabled") == "true"
        && get(&fields, "wechat_connect_mp_enabled") == "true";
    Ok(Map::from_iter([
        ("wechat_connect_mp_enabled".into(), enabled.into()),
        (
            "wechat_connect_mp_app_id".into(),
            get(&fields, "wechat_connect_mp_app_id").into(),
        ),
        (
            "wechat_connect_mp_app_secret_configured".into(),
            (!get(&fields, "wechat_connect_mp_app_secret").is_empty()).into(),
        ),
    ]))
}

pub(super) async fn save(
    store: &Store,
    db: &mut SqliteConnection,
    patch: &Patch,
) -> Result<Vec<&'static str>, Error> {
    if patch.is_empty() {
        return Ok(vec![]);
    }
    let mut fields = load(store, db).await?;
    let mut changed = Vec::new();
    for (&name, value) in patch {
        if name == "wechat_connect_mp_enabled"
            && value.as_str() == "true"
            && get(&fields, "wechat_connect_enabled") != "true"
        {
            fields.insert("wechat_connect_enabled".into(), "true".into());
            changed.push(name);
        }
        if get(&fields, name) != value.as_str() {
            fields.insert(name.into(), value.to_string());
            if !changed.contains(&name) {
                changed.push(name);
            }
        }
    }
    if !changed.is_empty() {
        if get(&fields, "wechat_connect_mp_enabled") == "true"
            && get(&fields, "wechat_connect_enabled") == "true"
            && (get(&fields, "wechat_connect_mp_app_id").is_empty()
                || get(&fields, "wechat_connect_mp_app_secret").is_empty())
        {
            return Err(Error::BadInput);
        }
        let plain = Zeroizing::new(serde_json::to_string(&fields).map_err(|_| Error::Unavailable)?);
        let blob = super::email_oauth::seal(store, AAD, &plain)?;
        sqlx::query("INSERT INTO wechat_connect_settings(singleton,envelope) VALUES(1,?) ON CONFLICT(singleton) DO UPDATE SET envelope=excluded.envelope").bind(blob).execute(db).await?;
    }
    Ok(changed)
}
