//! A cursor advances in the same SQLite commit as its hour/day projections.
pub(super) mod overview;
mod recompute;
mod retention;
mod rollup;
use super::repo;
use crate::{
    Store,
    auth::scoped::{AdminCredential, ScopedPermission},
    usage_history::{Error, Result, ok},
};
use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
    response::Response,
};
use chrono::{DateTime, Utc};
use chrono_tz::Tz;
pub(super) use recompute::enqueue as recompute_after_cleanup;
use serde::Deserialize;
use sqlx::SqliteConnection;
use std::time::{Duration, Instant, SystemTime};

pub(super) const PATH: &str = "/api/v1/admin/dashboard/aggregation/backfill";
const HOUR: i64 = 3_600_000_000;
const DAY: i64 = 24 * HOUR;
fn instant(us: i64) -> Result<DateTime<Utc>> {
    DateTime::from_timestamp_micros(us).ok_or(Error::Storage)
}
fn now_us() -> i64 {
    DateTime::<Utc>::from(SystemTime::now()).timestamp_micros()
}
fn day_start(us: i64) -> i64 {
    us.div_euclid(DAY).saturating_mul(DAY)
}

async fn scope(db: &mut SqliteConnection, archive: bool, zone: Tz) -> Result<String> {
    if archive {
        let source: String =
            sqlx::query_scalar("SELECT source_id FROM legacy_usage_manifest WHERE singleton=1")
                .fetch_one(db)
                .await?;
        Ok(format!("{zone}/archive/{source}"))
    } else {
        Ok(format!("{zone}/native"))
    }
}
#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct Request {
    start: Option<String>,
    end: Option<String>,
}

pub(super) async fn submit(
    State((store, zone)): State<(Store, Tz)>,
    actor: AdminCredential,
    body: std::result::Result<Json<Option<Request>>, JsonRejection>,
) -> Result<Response> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    actor
        .actor_on(&mut tx, ScopedPermission::FullAccess)
        .await?;
    let request = body
        .map_err(|_| Error::Http(400, "", "Invalid request body"))?
        .0
        .unwrap_or_default();
    let timestamp = |raw: Option<String>, msg| {
        DateTime::parse_from_rfc3339(raw.as_deref().unwrap_or(""))
            .map_err(|_| Error::Http(400, "", msg))
    };
    let start = timestamp(request.start, "Invalid start time")?;
    let end = timestamp(request.end, "Invalid end time")?;
    let cfg = store.8.dashboard_aggregation;
    if !cfg.backfill_enabled {
        return Err(Error::Http(403, "", "Backfill is disabled"));
    }
    if start >= end {
        return Err(Error::Http(500, "", "Failed to trigger backfill"));
    }
    if chrono::TimeDelta::try_days(cfg.backfill_max_days)
        .is_some_and(|max| cfg.backfill_max_days > 0 && end - start > max)
    {
        return Err(Error::Http(400, "", "Backfill range too large"));
    }
    let archive = repo::source(&mut tx).await?;
    let scope = scope(&mut tx, archive, zone).await?;
    let end_us = end.timestamp_micros() + i64::from(end.timestamp_subsec_nanos() % 1000 != 0);
    enqueue(
        &mut tx,
        &scope,
        day_start(start.timestamp_micros()),
        end_us,
        false,
    )
    .await?;
    tx.commit().await?;
    Ok(ok(serde_json::json!({"status":"accepted"})))
}

async fn enqueue(
    db: &mut SqliteConnection,
    scope: &str,
    start: i64,
    end: i64,
    scheduled: bool,
) -> Result<()> {
    sqlx::query("INSERT INTO dashboard_aggregation_jobs(scope,start_us,end_us,cursor_us,scheduled) VALUES(?1,?2,?3,?2,?4) ON CONFLICT DO NOTHING")
        .bind(scope).bind(start).bind(end).bind(scheduled).execute(db).await?;
    Ok(())
}
async fn schedule(store: &Store, zone: Tz, startup: bool) -> Result<()> {
    let cfg = store.8.dashboard_aggregation;
    let mut tx = store.0.begin().await?;
    let archive = repo::source(&mut tx).await?;
    let scope = scope(&mut tx, archive, zone).await?;
    let end = now_us();
    let last: Option<i64> =
        sqlx::query_scalar("SELECT end_us FROM dashboard_watermarks WHERE scope=?")
            .bind(&scope)
            .fetch_optional(&mut *tx)
            .await?;
    let days = |n: i64| end.saturating_sub(n.saturating_mul(DAY));
    let start = match last.filter(|v| *v > 0) {
        None => day_start(days(cfg.retention.usage_logs_days.max(1))),
        Some(_) if startup && cfg.recompute_days > 0 => day_start(days(cfg.recompute_days)),
        Some(last) => last
            .min(end)
            .saturating_sub(cfg.lookback_seconds.saturating_mul(1_000_000)),
    };
    if start < end {
        enqueue(&mut tx, &scope, start, end, true).await?;
    }
    tx.commit().await?;
    Ok(())
}

async fn step(store: &Store, zone: Tz) -> Result<bool> {
    let mut tx = store.0.begin().await?;
    if store.8.dashboard_aggregation.enabled && recompute::pending(&mut tx).await? {
        tx.commit().await?;
        if recompute::step(store, zone).await? {
            return Ok(true);
        }
        tx = store.0.begin().await?;
    }
    if sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM dashboard_usage_retention) OR EXISTS(SELECT 1 FROM dashboard_billing_retention)")
        .fetch_one(&mut *tx)
        .await?
    {
        tx.commit().await?;
        if retention::step(store, zone).await? {
            return Ok(true);
        }
        tx = store.0.begin().await?;
    }
    if !sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM dashboard_aggregation_jobs)")
        .fetch_one(&mut *tx)
        .await?
    {
        return Ok(false);
    }
    let archive = repo::source(&mut tx).await?;
    let scope = scope(&mut tx, archive, zone).await?;
    let Some((id,cursor,end))=sqlx::query_as::<_,(i64,i64,i64)>("SELECT id,cursor_us,end_us FROM dashboard_aggregation_jobs WHERE scope=? ORDER BY id LIMIT 1")
        .bind(&scope).fetch_optional(&mut *tx).await? else {return Ok(false)};
    let next = (day_start(cursor) + DAY).min(end);
    let generation = recompute::generation(&mut tx).await?;
    let stage = rollup::collect(&mut tx, archive, zone, cursor, next).await?;
    tx.commit().await?;

    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    if generation != recompute::generation(&mut tx).await? {
        return Ok(true);
    }
    let claimed = if next == end {
        sqlx::query("DELETE FROM dashboard_aggregation_jobs WHERE id=? AND cursor_us=?")
            .bind(id)
            .bind(cursor)
            .execute(&mut *tx)
            .await?
    } else {
        sqlx::query("UPDATE dashboard_aggregation_jobs SET cursor_us=? WHERE id=? AND cursor_us=?")
            .bind(next)
            .bind(id)
            .bind(cursor)
            .execute(&mut *tx)
            .await?
    };
    if claimed.rows_affected() == 1 {
        stage.publish(&mut tx, &scope, zone).await?;
        if next == end {
            sqlx::query("INSERT INTO dashboard_watermarks(scope,end_us) VALUES(?,?) ON CONFLICT(scope) DO UPDATE SET end_us=excluded.end_us")
                .bind(&scope).bind(end).execute(&mut *tx).await?;
            let cleanup=sqlx::query("UPDATE dashboard_watermarks SET cleanup_us=?1 WHERE scope=?2 AND (cleanup_us IS NULL OR cleanup_us<=?3)")
                .bind(end).bind(&scope).bind(end.saturating_sub(6*HOUR)).execute(&mut *tx).await?;
            if cleanup.rows_affected() == 0 {
                tx.commit().await?;
                return Ok(true);
            }
            let cfg = store.8.dashboard_aggregation.retention;
            let cutoff = |days: i64| end.saturating_sub(days.saturating_mul(DAY));
            retention::enqueue(
                &mut tx,
                &scope,
                cutoff(cfg.usage_logs_days),
                cutoff(cfg.usage_billing_dedup_days),
            )
            .await?;
            for (period, days) in [("hour", cfg.hourly_days), ("day", cfg.daily_days)] {
                sqlx::query(
                    "DELETE FROM dashboard_rollups WHERE scope=? AND period=? AND bucket_us<?",
                )
                .bind(&scope)
                .bind(period)
                .bind(cutoff(days))
                .execute(&mut *tx)
                .await?;
            }
            sqlx::query("DELETE FROM dashboard_day_users WHERE scope=? AND day_us<?")
                .bind(&scope)
                .bind(cutoff(cfg.daily_days))
                .execute(&mut *tx)
                .await?;
            sqlx::query("DELETE FROM dashboard_hour_users WHERE scope=? AND bucket_us<?")
                .bind(&scope)
                .bind(cutoff(cfg.hourly_days))
                .execute(&mut *tx)
                .await?;
        }
    }
    tx.commit().await?;
    Ok(true)
}
impl Store {
    pub async fn run_dashboard_aggregation(&self, zone: Tz) {
        let cfg = self.8.dashboard_aggregation;
        if !cfg.enabled && !cfg.backfill_enabled {
            return;
        }
        let mut previous = None;
        loop {
            if cfg.enabled
                && previous.is_none_or(|at: Instant| {
                    at.elapsed().as_secs() >= cfg.interval_seconds.max(1) as u64
                })
            {
                let result = schedule(self, zone, previous.is_none()).await;
                previous = Some(Instant::now());
                if !matches!(
                    result,
                    Ok(()) | Err(Error::Http(503, "USAGE_HISTORY_INCOMPLETE", _))
                ) {
                    self.log_warning("dashboard.aggregation", "Dashboard scheduling deferred");
                }
            }
            match step(self, zone).await {
                Ok(true) => tokio::task::yield_now().await,
                result => {
                    if result.is_err() {
                        self.log_warning("dashboard.aggregation", "Dashboard rollup deferred");
                    }
                    tokio::time::sleep(Duration::from_secs(if result.is_ok() { 2 } else { 10 }))
                        .await;
                }
            }
        }
    }
}
