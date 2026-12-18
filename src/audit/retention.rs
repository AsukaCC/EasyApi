use crate::Store;
use sqlx::SqliteConnection;
use tokio::time::{Duration, Instant, MissedTickBehavior, interval_at, timeout};

const DAY_US: i64 = 86_400_000_000;
impl Store {
    pub const AUDIT_RETENTION_SETTING: &'static str = "audit_log_retention_days";
}

pub(crate) async fn days(db: &mut SqliteConnection) -> Result<i64, sqlx::Error> {
    let value: Option<String> = sqlx::query_scalar("SELECT value FROM audit_settings WHERE name=?")
        .bind(Store::AUDIT_RETENTION_SETTING)
        .fetch_optional(db)
        .await?;
    Ok(value
        .and_then(|raw| raw.trim().parse::<i64>().ok())
        .unwrap_or(180)
        .max(0))
}

pub(crate) async fn save_days(db: &mut SqliteConnection, days: i64) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO audit_settings(name,value) VALUES(?,?) ON CONFLICT(name) DO UPDATE SET value=excluded.value WHERE value<>excluded.value")
        .bind(Store::AUDIT_RETENTION_SETTING).bind(days.to_string()).execute(db).await?;
    Ok(())
}

async fn prune(store: &Store, now_us: i64) -> Result<u64, sqlx::Error> {
    let days = days(&mut *store.0.acquire().await?).await?;
    if days == 0 {
        return Ok(0);
    }
    let cutoff = (i128::from(now_us) - i128::from(days) * i128::from(DAY_US))
        .max(i128::from(i64::MIN)) as i64;
    let mut total = 0;
    loop {
        let deleted=sqlx::query("DELETE FROM audit_logs WHERE id IN (SELECT id FROM audit_logs WHERE created_us < ? ORDER BY created_us,id LIMIT 5000)")
            .bind(cutoff).execute(&store.0).await?.rows_affected();
        total += deleted;
        if deleted == 0 {
            return Ok(total);
        }
    }
}

pub async fn run(store: &Store) {
    let mut ticks = interval_at(
        Instant::now() + Duration::from_secs(300),
        Duration::from_secs(86_400),
    );
    ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        ticks.tick().await;
        let now =
            chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
        if !matches!(
            timeout(Duration::from_secs(600), prune(store, now)).await,
            Ok(Ok(_))
        ) {
            eprintln!("Audit retention cleanup deferred");
        }
    }
}

#[cfg(test)]
mod tests;
