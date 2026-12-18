use super::{Changes, Error};
use crate::Store;
use serde::Serialize;
use sqlx::SqliteConnection;

const ENABLED: &str = "model_plaza_enabled";
const VISIBLE: &str = "model_plaza_user_visible";
const AUTH: &str = "model_plaza_require_auth";
const DESCRIPTION: &str = "model_plaza_description";

impl Store {
    pub const MODEL_PLAZA_KEYS: [&'static str; 4] = [ENABLED, VISIBLE, AUTH, DESCRIPTION];
}

#[derive(Default, Serialize)]
pub(crate) struct Settings {
    #[serde(skip)]
    enabled_key_present: bool,
    pub(crate) model_plaza_enabled: bool,
    pub(crate) model_plaza_user_visible: bool,
    pub(crate) model_plaza_require_auth: bool,
    pub(crate) model_plaza_description: String,
}

pub(crate) async fn read(db: &mut SqliteConnection) -> Result<Settings, sqlx::Error> {
    let mut cfg = Settings::default();
    let mut visible = None;
    let rows: Vec<(String, String)> = sqlx::query_as("SELECT name,value FROM model_plaza_settings")
        .fetch_all(db)
        .await?;
    for (name, raw) in rows {
        match name.as_str() {
            ENABLED => {
                cfg.enabled_key_present = true;
                cfg.model_plaza_enabled = raw == "true";
            }
            VISIBLE if !raw.trim().is_empty() => visible = Some(raw == "true"),
            AUTH => cfg.model_plaza_require_auth = raw == "true",
            DESCRIPTION => cfg.model_plaza_description = raw,
            _ => {}
        }
    }
    cfg.model_plaza_user_visible = cfg.model_plaza_enabled && visible.unwrap_or(true);
    Ok(cfg)
}

pub(super) async fn save(
    db: &mut SqliteConnection,
    before: &Settings,
    patch: &Changes,
) -> Result<Vec<&'static str>, Error> {
    let enabled = patch
        .model_plaza_enabled
        .unwrap_or(before.model_plaza_enabled);
    if !enabled && patch.model_plaza_user_visible == Some(true) {
        return Err(Error::Visibility);
    }
    let mut fields = Vec::new();
    if let Some(enabled) = patch.model_plaza_enabled {
        if enabled && !before.enabled_key_present && patch.model_plaza_user_visible.is_none() {
            // Fresh upstream instances seed visibility=false. Preserve an imported explicit
            // preference, and the enabled-key-only format of pre-visibility installations.
            sqlx::query("INSERT INTO model_plaza_settings(name,value) VALUES(?,?) ON CONFLICT(name) DO NOTHING")
                .bind(VISIBLE).bind("false").execute(&mut *db).await?;
        }
        put(db, ENABLED, if enabled { "true" } else { "false" }).await?;
        if enabled != before.model_plaza_enabled {
            fields.push(ENABLED);
        }
    }
    let visibility = match patch.model_plaza_enabled {
        Some(false) => Some(false),
        _ => patch.model_plaza_user_visible,
    };
    if let Some(visible) = visibility {
        put(db, VISIBLE, if visible { "true" } else { "false" }).await?;
        if visible != before.model_plaza_user_visible {
            fields.push(VISIBLE);
        }
    }
    if let Some(required) = patch.model_plaza_require_auth {
        put(db, AUTH, if required { "true" } else { "false" }).await?;
        if required != before.model_plaza_require_auth {
            fields.push(AUTH);
        }
    }
    if let Some(raw) = &patch.model_plaza_description
        && raw != &before.model_plaza_description
    {
        put(db, DESCRIPTION, raw).await?;
        fields.push(DESCRIPTION);
    }
    Ok(fields)
}

async fn put(db: &mut SqliteConnection, key: &str, value: &str) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO model_plaza_settings(name,value) VALUES(?,?) ON CONFLICT(name) DO UPDATE SET value=excluded.value").bind(key).bind(value).execute(db).await?;
    Ok(())
}
