mod probes;
mod prune;
use super::{
    Section,
    advanced::Advanced,
    jobs::{heartbeat, now_us},
    read_raw, system_logs,
};
use crate::Store;
use crate::cron as schedule;
use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use sqlx::{Sqlite, SqliteConnection, Transaction};
use std::time::Duration;

const DAY: i64 = 86_400_000_000;
const MINUTE: i64 = 60_000_000;
const JOB: &str = "ops_cleanup";
const TTL: i64 = 30 * MINUTE;
struct Settings {
    enabled: bool,
    schedule: String,
    error_days: i64,
    log_days: i64,
    minute_days: i64,
    hour_days: i64,
}
impl Settings {
    async fn read(store: &Store, db: &mut SqliteConnection) -> Result<Self, sqlx::Error> {
        let base = &store.8.ops.cleanup;
        let raw = read_raw(db, Section::Advanced.key()).await?;
        let log = read_raw(db, system_logs::CONFIG_KEY).await?;
        let mut settings = Self {
            enabled: base.enabled.unwrap_or(true),
            schedule: base.schedule.clone().unwrap_or_else(|| "0 2 * * *".into()),
            error_days: base.error_log_retention_days.unwrap_or(30),
            log_days: system_logs::retention_days(store, log.as_deref()),
            minute_days: base.minute_metrics_retention_days.unwrap_or(30),
            hour_days: base.hourly_metrics_retention_days.unwrap_or(30),
        };
        if let Some(over) = raw
            .as_deref()
            .and_then(|s| Advanced::cleanup_overlay(s, settings.enabled))
        {
            settings.enabled = over.cleanup_enabled;
            if !over.cleanup_schedule.trim().is_empty() {
                settings.schedule = over.cleanup_schedule;
            }
            for (dst, value) in [
                (&mut settings.error_days, over.error_log_retention_days),
                (
                    &mut settings.minute_days,
                    over.minute_metrics_retention_days,
                ),
                (&mut settings.hour_days, over.hourly_metrics_retention_days),
            ] {
                if value >= 0 {
                    *dst = value;
                }
            }
        }
        Ok(settings)
    }
    fn due(&self, zone: Tz, time: DateTime<Utc>) -> Result<bool, sqlx::Error> {
        if !self.enabled {
            return Ok(false);
        }
        schedule::due(&self.schedule, zone, time)
            .ok_or_else(|| sqlx::Error::Protocol("invalid ops cleanup schedule".into()))
    }
}

struct Run<'a> {
    store: &'a Store,
    owner: String,
    started: i64,
}
impl Run<'_> {
    async fn writer(&self) -> Result<Transaction<'static, Sqlite>, sqlx::Error> {
        let mut tx = self.store.0.begin_with("BEGIN IMMEDIATE").await?;
        let owns:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM ops_evaluator_leases WHERE name=? AND owner=? AND expires_us>?)")
            .bind(JOB).bind(&self.owner).bind(now_us()).fetch_one(&mut *tx).await?;
        if !owns {
            return Err(sqlx::Error::Protocol("cleanup lease expired".into()));
        }
        Ok(tx)
    }
    async fn execute(&self, s: &Settings) -> Result<String, sqlx::Error> {
        let errors = self.prune_errors(s.error_days).await?;
        let ingress = self
            .prune("ops_ingress_reject_aggregates", "bucket_us", s.error_days)
            .await?;
        let alerts = self
            .prune("ops_alert_events", "created_us", s.error_days)
            .await?;
        let logs = self
            .prune("ops_system_logs", "created_us", s.log_days)
            .await?;
        let audits = self
            .prune("ops_system_log_cleanup_audits", "created_us", s.log_days)
            .await?;
        let metrics = self
            .prune("ops_system_metrics", "created_us", s.minute_days)
            .await?;
        let hourly = self
            .prune("ops_metrics_hourly", "bucket_us", s.hour_days)
            .await?;
        let daily = self
            .prune("ops_metrics_daily", "bucket_us", s.hour_days)
            .await?;
        self.maintain_probes().await;
        Ok(format!(
            "error_logs={errors} ingress_rejects={ingress} alert_events={alerts} system_logs={logs} log_audits={audits} system_metrics={metrics} hourly_preagg={hourly} daily_preagg={daily}"
        ))
    }
}

async fn tick(store: &Store, zone: Tz, minute: i64) -> Result<(), sqlx::Error> {
    let at = DateTime::from_timestamp_micros(minute)
        .ok_or_else(|| sqlx::Error::Protocol("invalid schedule time".into()))?;
    let mut read = store.0.begin().await?;
    let due = Settings::read(store, &mut read).await?.due(zone, at)?;
    read.commit().await?;
    if !due {
        return Ok(());
    }
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let settings = Settings::read(store, &mut tx).await?;
    if !settings.due(zone, at)? {
        return Ok(());
    }
    let start = now_us();
    let owner = uuid::Uuid::now_v7().to_string();
    let lease=sqlx::query("INSERT INTO ops_evaluator_leases(name,owner,expires_us) VALUES(?,?,?)
        ON CONFLICT(name) DO UPDATE SET owner=excluded.owner,expires_us=excluded.expires_us WHERE expires_us<=?")
        .bind(JOB).bind(&owner).bind(start+TTL).bind(start).execute(&mut *tx).await?;
    if lease.rows_affected() == 0 {
        return Ok(());
    }
    let claimed = sqlx::query(
        "INSERT INTO ops_cleanup_schedule_state VALUES(1,?) ON CONFLICT(singleton) DO UPDATE SET
        last_slot_us=excluded.last_slot_us WHERE last_slot_us<excluded.last_slot_us",
    )
    .bind(minute)
    .execute(&mut *tx)
    .await?;
    if claimed.rows_affected() == 0 {
        return Ok(());
    }
    tx.commit().await?;
    let run = Run {
        store,
        owner,
        started: start,
    };
    let result = tokio::time::timeout(Duration::from_secs(1800), run.execute(&settings)).await;
    let (error, summary) = match result {
        Ok(Ok(summary)) => (None, Some(summary)),
        _ => (Some("ops cleanup incomplete"), None),
    };
    let ended = now_us();
    let saved = heartbeat(store, JOB, start, ended, error, summary).await;
    sqlx::query("DELETE FROM ops_evaluator_leases WHERE name=? AND owner=?")
        .bind(JOB)
        .bind(&run.owner)
        .execute(&store.0)
        .await?;
    if error.is_some() {
        store.log_warning("ops.cleanup", "Ops cleanup incomplete");
    }
    saved
}

impl Store {
    pub async fn run_ops_cleanup(&self, zone: Tz) {
        if self.8.ops.enabled == Some(false) {
            return;
        }
        loop {
            let now = now_us();
            let next = (now.div_euclid(MINUTE) + 1) * MINUTE;
            tokio::time::sleep(Duration::from_micros((next - now) as u64)).await;
            let slot = now_us().div_euclid(MINUTE) * MINUTE;
            if tick(self, zone, slot).await.is_err() {
                self.log_warning("ops.cleanup", "Ops cleanup scheduling deferred");
            }
        }
    }
}

#[cfg(test)]
mod tests;
