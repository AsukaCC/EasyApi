use super::{Changes, Error};
use crate::Store;
use serde::Serialize;
use sqlx::SqliteConnection;

const ENABLED: &str = "available_channels_enabled";
const VISIBLE: &str = "available_channels_user_visible";
impl Store {
    pub const AVAILABLE_CHANNEL_KEYS: [&'static str; 2] = [ENABLED, VISIBLE];
}

#[derive(Serialize)]
pub(crate) struct Settings {
    pub(crate) available_channels_enabled: bool,
    pub(crate) available_channels_user_visible: bool,
}
pub(crate) async fn read(db: &mut SqliteConnection) -> Result<Settings, sqlx::Error> {
    let (enabled, visible): (Option<String>, Option<String>) = sqlx::query_as(
        "SELECT (SELECT value FROM available_channel_settings WHERE name=?),
                (SELECT value FROM available_channel_settings WHERE name=?)",
    )
    .bind(ENABLED)
    .bind(VISIBLE)
    .fetch_one(db)
    .await?;
    let enabled = enabled.as_deref() == Some("true");
    Ok(Settings {
        available_channels_enabled: enabled,
        available_channels_user_visible: enabled
            && visible
                .as_deref()
                .filter(|v| !v.trim().is_empty())
                .is_none_or(|v| v == "true"),
    })
}

pub(super) async fn save(
    db: &mut SqliteConnection,
    before: &Settings,
    patch: &Changes,
) -> Result<Vec<&'static str>, Error> {
    if patch.available_channels_enabled.is_none() && patch.available_channels_user_visible.is_none()
    {
        return Ok(Vec::new());
    }
    let enabled = patch
        .available_channels_enabled
        .unwrap_or(before.available_channels_enabled);
    if !enabled && patch.available_channels_user_visible == Some(true) {
        return Err(Error::Visibility);
    }
    let visible = enabled
        && patch
            .available_channels_user_visible
            .unwrap_or(before.available_channels_user_visible);
    let mut changed = Vec::new();
    for (key, value, old) in [
        (ENABLED, enabled, before.available_channels_enabled),
        (VISIBLE, visible, before.available_channels_user_visible),
    ] {
        sqlx::query("INSERT INTO available_channel_settings VALUES(?,?) ON CONFLICT(name) DO UPDATE SET value=excluded.value")
            .bind(key)
            .bind(value.to_string())
            .execute(&mut *db)
            .await?;
        if old != value {
            changed.push(key);
        }
    }
    Ok(changed)
}
