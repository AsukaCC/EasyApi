mod retention;
mod worker;
use super::{AdminCredential, Fault, Response, Result, ScopedPermission, State, Store, proxies};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Monthly {
    enabled: bool,
    days: Option<Vec<i64>>,
    include_month_end: bool,
    retain_count: i64,
}
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub(super) struct Schedule {
    enabled: bool,
    cron_expr: String,
    pub(super) retain_days: i64,
    retain_count: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    monthly_archive: Option<Monthly>,
}

pub(super) async fn read(State(store): State<Store>, actor: AdminCredential) -> Result<Response> {
    let mut tx = store.0.begin().await.map_err(Fault::from)?;
    actor
        .actor_on(&mut tx, ScopedPermission::FullAccess)
        .await?;
    let config = load(&mut tx).await?;
    tx.commit().await.map_err(Fault::from)?;
    Ok(proxies::success(json!(config)))
}

async fn load(db: &mut sqlx::SqliteConnection) -> std::result::Result<Schedule, Fault> {
    let raw: Option<String> =
        sqlx::query_scalar("SELECT config FROM backup_schedule WHERE singleton=1")
            .fetch_optional(db)
            .await?;
    match raw {
        Some(raw) => serde_json::from_str(&raw).map_err(|_| {
            Fault::ProxyFailure(
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                "BACKUP_SCHEDULE_CORRUPT",
                "backup schedule data is corrupted",
            )
        }),
        None => Ok(Schedule {
            retain_days: 14,
            retain_count: 10,
            ..Default::default()
        }),
    }
}
#[cfg(feature = "legacy-postgres")]
impl Store {
    pub fn project_backup_schedule(raw: &str) -> anyhow::Result<String> {
        let schedule =
            parse(raw.as_bytes()).map_err(|_| anyhow::anyhow!("invalid source backup schedule"))?;
        Ok(serde_json::to_string(&schedule)?)
    }
}

impl Schedule {
    fn validate(&mut self) -> std::result::Result<(), Fault> {
        use axum::http::StatusCode;
        let invalid = |code, message| Fault::ProxyFailure(StatusCode::BAD_REQUEST, code, message);
        if self.retain_days < 0 || self.retain_count < 0 {
            return Err(invalid(
                "INVALID_BACKUP_RETENTION",
                "backup retention must not be negative",
            ));
        }
        if let Some(rule) = self.monthly_archive.as_mut() {
            let dates = rule.days.get_or_insert_with(Vec::new);
            if rule.retain_count < 0 || dates.len() > 31 {
                return Err(invalid(
                    "INVALID_MONTHLY_ARCHIVE",
                    "invalid archive retention or dates",
                ));
            }
            if dates.iter().any(|d| !(1..=31).contains(d)) {
                return Err(invalid(
                    "INVALID_MONTHLY_ARCHIVE",
                    "archive dates must be between 1 and 31",
                ));
            }
            dates.sort_unstable();
            dates.dedup();
            if rule.enabled && dates.is_empty() && !rule.include_month_end {
                return Err(invalid(
                    "INVALID_MONTHLY_ARCHIVE",
                    "select at least one archive date",
                ));
            }
        }
        if self.enabled && self.cron_expr.is_empty() {
            return Err(invalid(
                "INVALID_CRON",
                "cron expression is required when schedule is enabled",
            ));
        }
        if !self.cron_expr.is_empty()
            && crate::cron::Schedule::parse(&self.cron_expr, chrono_tz::UTC).is_none()
        {
            return Err(invalid("INVALID_CRON", "invalid cron expression"));
        }
        Ok(())
    }
}

fn parse(raw: &[u8]) -> serde_json::Result<Schedule> {
    let mut value: serde_json::Value = serde_json::from_slice(raw)?;
    if let Some(config) = value.as_object_mut() {
        config.retain(|_, v| !v.is_null());
        if let Some(rule) = config
            .get_mut("monthly_archive")
            .and_then(serde_json::Value::as_object_mut)
        {
            rule.retain(|_, v| !v.is_null());
        }
    }
    Ok(serde_json::from_value::<Option<Schedule>>(value)?.unwrap_or_default())
}

pub(super) async fn edit(
    State(store): State<Store>,
    actor: AdminCredential,
    body: std::result::Result<axum::body::Bytes, axum::extract::rejection::BytesRejection>,
) -> Result<Response> {
    let mut tx = store
        .0
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(Fault::from)?;
    if let Err(response) = super::super::repo::access(&mut tx, &actor, true, false).await {
        return Ok(response);
    }
    let mut schedule = parse(&proxies::body_bytes(body)?)
        .map_err(|_| Fault::Bad("Invalid request: invalid backup schedule"))?;
    schedule.validate()?;
    persist(&mut tx, &schedule).await?;
    tx.commit().await.map_err(Fault::from)?;
    Ok(proxies::success(json!(schedule)))
}

async fn persist(
    db: &mut sqlx::SqliteConnection,
    schedule: &Schedule,
) -> std::result::Result<(), Fault> {
    let config = serde_json::to_string(schedule).map_err(|_| Fault::Storage)?;
    sqlx::query("INSERT INTO backup_schedule(singleton,config) VALUES(1,?) ON CONFLICT(singleton) DO UPDATE SET config=excluded.config")
        .bind(config).execute(db).await?;
    Ok(())
}
