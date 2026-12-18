use crate::settings::Changes;
use serde::Serialize;
use sqlx::SqliteConnection;

pub(super) const REALTIME: &str = "ops_realtime_monitoring_enabled";
pub(super) const QUERY_MODE: &str = "ops_query_mode_default";
pub(super) const INTERVAL: &str = "ops_metrics_interval_seconds";

#[derive(Serialize)]
pub(crate) struct Panel {
    pub(crate) ops_monitoring_enabled: bool,
    ops_realtime_monitoring_enabled: bool,
    ops_query_mode_default: &'static str,
    pub(super) ops_metrics_interval_seconds: i64,
}
pub(super) fn enabled(value: &str) -> bool {
    !matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "false" | "0" | "off" | "disabled"
    )
}
pub(super) fn query_mode(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "raw" => "raw",
        "preagg" => "preagg",
        _ => "auto",
    }
}
impl Panel {
    pub(crate) async fn read(db: &mut SqliteConnection) -> Result<Self, sqlx::Error> {
        let (monitor, realtime, mode, interval): (String, String, String, String) = sqlx::query_as(
            "SELECT coalesce((SELECT value FROM ops_settings WHERE name=?),''),
                    coalesce((SELECT value FROM ops_settings WHERE name=?),''),
                    coalesce((SELECT value FROM ops_settings WHERE name=?),''),
                    coalesce((SELECT value FROM ops_settings WHERE name=?),'')",
        )
        .bind(super::MONITORING)
        .bind(REALTIME)
        .bind(QUERY_MODE)
        .bind(INTERVAL)
        .fetch_one(db)
        .await?;
        Ok(Self {
            ops_monitoring_enabled: enabled(&monitor),
            ops_realtime_monitoring_enabled: enabled(&realtime),
            ops_query_mode_default: query_mode(&mode),
            ops_metrics_interval_seconds: interval
                .trim()
                .parse::<i64>()
                .unwrap_or(60)
                .clamp(60, 3600),
        })
    }
    pub(in crate::settings) async fn save(
        &self,
        db: &mut SqliteConnection,
        changes: &Changes,
    ) -> Result<Vec<&'static str>, sqlx::Error> {
        let mut fields = Vec::new();
        for (name, value, previous) in [
            (
                super::MONITORING,
                changes.ops_monitoring_enabled.map(|v| v.to_string()),
                self.ops_monitoring_enabled.to_string(),
            ),
            (
                REALTIME,
                changes
                    .ops_realtime_monitoring_enabled
                    .map(|v| v.to_string()),
                self.ops_realtime_monitoring_enabled.to_string(),
            ),
            (
                QUERY_MODE,
                changes
                    .ops_query_mode_default
                    .as_deref()
                    .map(|v| query_mode(v).to_owned()),
                self.ops_query_mode_default.to_owned(),
            ),
            (
                INTERVAL,
                changes
                    .ops_metrics_interval_seconds
                    .map(|n| n.clamp(60, 3600).to_string()),
                self.ops_metrics_interval_seconds.to_string(),
            ),
        ] {
            if let Some(value) = value {
                super::save(db, name, &value).await?;
                if value != previous {
                    fields.push(name);
                }
            }
        }
        Ok(fields)
    }
}
