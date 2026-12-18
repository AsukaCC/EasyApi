use super::{Changes, Error};
use crate::Store;
use serde::Serialize;
use sqlx::SqliteConnection;
use std::collections::BTreeMap;

const ENABLED: &str = "channel_monitor_enabled";
const VISIBLE: &str = "channel_monitor_user_visible";
const MODE: &str = "channel_monitor_mode";
const INTERVAL: &str = "channel_monitor_default_interval_seconds";
const THROUGHPUT: &str = "channel_monitor_hide_throughput";
const QUOTA: &str = "channel_monitor_show_quota";
const RANKING: &str = "channel_monitor_hide_user_ranking";
impl Store {
    pub const MONITOR_SETTINGS_KEYS: [&'static str; 7] =
        [ENABLED, VISIBLE, MODE, INTERVAL, THROUGHPUT, QUOTA, RANKING];
}

#[derive(Serialize)]
pub(crate) struct Runtime {
    pub(crate) channel_monitor_enabled: bool,
    channel_monitor_mode: &'static str,
    channel_monitor_default_interval_seconds: i64,
    pub(crate) channel_monitor_hide_throughput: bool,
    channel_monitor_show_quota: bool,
    pub(crate) channel_monitor_hide_user_ranking: bool,
}
#[derive(Serialize)]
pub(crate) struct Settings {
    #[serde(flatten)]
    pub(crate) runtime: Runtime,
    channel_monitor_user_visible: bool,
    #[serde(skip)]
    pub(crate) user_available: bool,
}
impl Settings {
    pub(super) fn public(mut self) -> Runtime {
        self.runtime.channel_monitor_enabled = self.user_available;
        self.runtime
    }
}
fn default_true(raw: &str) -> bool {
    !matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "false" | "0" | "off" | "disabled"
    )
}
fn interval(v: i64) -> i64 {
    if v <= 0 { 0 } else { v.clamp(15, 3600) }
}
pub(crate) async fn read(db: &mut SqliteConnection) -> Result<Settings, sqlx::Error> {
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT name,value FROM channel_monitor_settings")
            .fetch_all(db)
            .await?;
    let values: BTreeMap<_, _> = rows.into_iter().collect();
    let raw = |key: &str| values.get(key).map(String::as_str).unwrap_or("");
    let enabled = default_true(raw(ENABLED));
    let visible = raw(VISIBLE).trim().is_empty() || raw(VISIBLE) == "true";
    Ok(Settings {
        runtime: Runtime {
            channel_monitor_enabled: enabled,
            channel_monitor_mode: "v2",
            channel_monitor_default_interval_seconds: raw(INTERVAL)
                .trim()
                .parse()
                .map(interval)
                .unwrap_or(60),
            channel_monitor_hide_throughput: default_true(raw(THROUGHPUT)),
            channel_monitor_show_quota: raw(QUOTA) == "true",
            channel_monitor_hide_user_ranking: matches!(
                raw(RANKING).trim().to_ascii_lowercase().as_str(),
                "true" | "1" | "on" | "enabled"
            ),
        },
        channel_monitor_user_visible: enabled && visible,
        user_available: (raw(ENABLED).trim().is_empty() || raw(ENABLED) == "true") && visible,
    })
}

pub(super) async fn save(
    db: &mut SqliteConnection,
    before: &Settings,
    patch: &Changes,
) -> Result<Vec<&'static str>, Error> {
    let rt = &before.runtime;
    let enabled = patch
        .channel_monitor_enabled
        .unwrap_or(rt.channel_monitor_enabled);
    if !enabled && patch.channel_monitor_user_visible == Some(true) {
        return Err(Error::Visibility);
    }
    let visible = if patch.channel_monitor_enabled == Some(false) {
        Some(false)
    } else {
        patch.channel_monitor_user_visible
    };
    let mut fields = Vec::new();
    for (name, next, old) in [
        (
            ENABLED,
            patch.channel_monitor_enabled,
            rt.channel_monitor_enabled,
        ),
        (VISIBLE, visible, before.channel_monitor_user_visible),
        (
            THROUGHPUT,
            patch.channel_monitor_hide_throughput,
            rt.channel_monitor_hide_throughput,
        ),
        (
            QUOTA,
            patch.channel_monitor_show_quota,
            rt.channel_monitor_show_quota,
        ),
        (
            RANKING,
            patch.channel_monitor_hide_user_ranking,
            rt.channel_monitor_hide_user_ranking,
        ),
    ] {
        if let Some(v) = next {
            put(db, name, &v.to_string()).await?;
            if old != v {
                fields.push(name);
            }
        }
    }
    if patch.channel_monitor_mode.is_some() {
        put(db, MODE, "v2").await?;
    }
    if let Some(v) = patch
        .channel_monitor_default_interval_seconds
        .map(interval)
        .filter(|v| *v > 0)
    {
        put(db, INTERVAL, &v.to_string()).await?;
        if rt.channel_monitor_default_interval_seconds != v {
            fields.push(INTERVAL);
        }
    }
    Ok(fields)
}
async fn put(db: &mut SqliteConnection, name: &str, value: &str) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO channel_monitor_settings(name,value) VALUES(?,?) ON CONFLICT(name) DO UPDATE SET value=excluded.value")
        .bind(name).bind(value).execute(db).await?;
    Ok(())
}
