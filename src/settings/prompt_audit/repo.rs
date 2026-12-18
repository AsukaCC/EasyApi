use super::{Fault, config::Config};
use sqlx::SqliteConnection;

pub(super) async fn load(db: &mut SqliteConnection) -> Result<Config, Fault> {
    let raw: Option<String> =
        sqlx::query_scalar("SELECT config FROM prompt_audit_config WHERE singleton=1")
            .fetch_optional(db)
            .await?;
    raw.map_or_else(
        || Ok(Config::default()),
        |text| {
            serde_json::from_str(&text).map_err(|_| {
                Fault::ProxyFailure(
                    axum::http::StatusCode::SERVICE_UNAVAILABLE,
                    "prompt_audit_config_unavailable",
                    "提示词审计配置暂不可用",
                )
            })
        },
    )
}
pub(super) async fn save(db: &mut SqliteConnection, cfg: &Config) -> Result<(), Fault> {
    let raw = serde_json::to_string(cfg).map_err(|_| Fault::Storage)?;
    sqlx::query("INSERT INTO prompt_audit_config(singleton,config) VALUES(1,?) ON CONFLICT(singleton) DO UPDATE SET config=excluded.config").bind(raw).execute(db).await?;
    Ok(())
}

pub(super) async fn active_config(store: &crate::Store) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT c.config FROM panel_settings p JOIN prompt_audit_config c USING(singleton)
        WHERE p.singleton=1 AND p.risk_control_enabled AND json_extract(c.config,'$.enabled')",
    )
    .fetch_optional(&store.0)
    .await
}

pub(super) async fn queue_stats(
    db: &mut SqliteConnection,
) -> Result<serde_json::Value, sqlx::Error> {
    let rows: Vec<(String, i64)> =
        sqlx::query_as("SELECT status,count(*) FROM prompt_audit_jobs GROUP BY status")
            .fetch_all(db)
            .await?;
    let mut counts = serde_json::json!({"staging":0,"queued":0,"processing":0,"retry":0,"done":0,"failed":0,"active":0});
    let mut active = 0;
    for (status, n) in rows {
        if counts.get(&status).is_some() && status != "active" {
            if matches!(
                status.as_str(),
                "staging" | "queued" | "processing" | "retry"
            ) {
                active += n;
            }
            counts[status] = n.into();
        }
    }
    counts["active"] = active.into();
    Ok(counts)
}

pub(super) async fn payload_available(db: &mut SqliteConnection) -> bool {
    sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM prompt_audit_payloads)")
        .fetch_one(db)
        .await
        .is_ok()
}

#[derive(serde::Deserialize, Default)]
#[serde(default)]
pub(super) struct Intent {
    pub config_version: i64,
    pub enabled: bool,
    pub blocking_enabled: bool,
}
pub(super) async fn intent(db: &mut SqliteConnection) -> Result<Intent, Fault> {
    let raw: Option<String> =
        sqlx::query_scalar("SELECT config FROM prompt_audit_config WHERE singleton=1")
            .fetch_optional(db)
            .await?;
    Ok(raw
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default())
}
