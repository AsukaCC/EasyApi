//! Aggregate stable UTC windows on the service worker. Stage expensive reads in
//! a connection-local table before taking the SQLite writer lock to publish.
use super::{
    jobs::{heartbeat, now_us},
    monitoring,
};
use crate::Store;
use chrono::{DateTime, SecondsFormat};
use sqlx::{Connection, SqliteConnection};
use std::time::Duration;
use tokio::time::{MissedTickBehavior, interval, timeout};
use uuid::Uuid;

const HOUR: i64 = 3_600_000_000;
const DAY: i64 = 24 * HOUR;
const COLUMNS: &str = "bucket_us,platform,group_id,success_count,error_count_total,business_limited_count,error_count_sla,
    upstream_error_count_excl_429_529,upstream_429_count,upstream_529_count,token_consumed,ttft_sample_count,
    duration_p50_ms,duration_p90_ms,duration_p95_ms,duration_p99_ms,duration_avg_ms,duration_max_ms,
    ttft_p50_ms,ttft_p90_ms,ttft_p95_ms,ttft_p99_ms,ttft_avg_ms,ttft_max_ms,computed_us,created_us";
#[derive(Clone, Copy, PartialEq)]
enum Period {
    Hourly,
    Daily,
}
impl Period {
    fn table(self) -> &'static str {
        match self {
            Self::Hourly => "ops_metrics_hourly",
            Self::Daily => "ops_metrics_daily",
        }
    }
    fn job(self) -> &'static str {
        match self {
            Self::Hourly => "ops_preaggregation_hourly",
            Self::Daily => "ops_preaggregation_daily",
        }
    }
    fn window(self, now: i64, latest: Option<i64>) -> Option<(i64, i64)> {
        let (step, overlap, delay) = match self {
            Self::Hourly => (HOUR, 2 * HOUR, 300_000_000),
            Self::Daily => (DAY, 2 * DAY, 0),
        };
        let end = (now - delay).div_euclid(step) * step;
        let start = latest
            .map(|n| n.saturating_sub(overlap))
            .unwrap_or(i64::MIN)
            .max(end - HOUR)
            .div_euclid(step)
            * step;
        (start < end).then_some((start, end))
    }
    async fn collect(
        self,
        store: &Store,
        owner: &str,
        started: i64,
    ) -> Result<Option<String>, sqlx::Error> {
        let mut db = store.0.acquire().await?;
        let mut read = db.begin().await?;
        let latest: Option<i64> =
            sqlx::query_scalar(&format!("SELECT max(bucket_us) FROM {}", self.table()))
                .fetch_one(&mut *read)
                .await?;
        let Some((start, end)) = self.window(started, latest) else {
            return Ok(None);
        };
        sqlx::query(&format!("CREATE TEMP TABLE IF NOT EXISTS ops_rollup_stage AS SELECT {COLUMNS} FROM ops_metrics_hourly WHERE 0")).execute(&mut *read).await?;
        sqlx::query("DELETE FROM temp.ops_rollup_stage")
            .execute(&mut *read)
            .await?;
        let stage = "INSERT INTO temp.ops_rollup_stage ";
        match self {
            Self::Hourly => {
                let complete: bool = sqlx::query_scalar(concat!(
                    include_str!("request_mode.sql"),
                    include_str!("request_scope.sql"),
                    " SELECT EXISTS(SELECT 1 FROM mode WHERE errors_ready)
                      AND NOT EXISTS(SELECT 1 FROM errors WHERE limited IS NULL OR provider IS NULL)"
                ))
                .bind(start)
                .bind(end)
                .bind("")
                .bind(None::<String>)
                .fetch_one(&mut *read)
                .await?;
                if !complete {
                    return Err(sqlx::Error::Protocol(
                        "hourly classification unavailable".into(),
                    ));
                }
                let sql = format!(
                    "{stage}{}",
                    concat!(
                        include_str!("request_mode.sql"),
                        include_str!("request_scope.sql"),
                        include_str!("aggregation/hourly.sql")
                    )
                );
                sqlx::query(&sql)
                    .bind(start)
                    .bind(end)
                    .bind("")
                    .bind(None::<String>)
                    .bind(started)
                    .execute(&mut *read)
                    .await?;
            }
            Self::Daily => {
                let sql = format!("{stage}{}", include_str!("aggregation/daily.sql"));
                sqlx::query(&sql)
                    .bind(start)
                    .bind(end)
                    .bind(started)
                    .execute(&mut *read)
                    .await?;
            }
        }
        read.commit().await?;
        let mut write = db.begin_with("BEGIN IMMEDIATE").await?;
        let owned:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM ops_evaluator_leases WHERE name=? AND owner=? AND expires_us>?)")
            .bind(self.job()).bind(owner).bind(now_us()).fetch_one(&mut *write).await?;
        if !owned || !monitoring(&mut write).await? {
            return Ok(None);
        }
        let updates = COLUMNS
            .split(',')
            .map(str::trim)
            .filter(|name| !matches!(*name, "bucket_us" | "platform" | "group_id" | "created_us"))
            .map(|name| format!("{name}=excluded.{name}"))
            .collect::<Vec<_>>()
            .join(",");
        let sql=format!("INSERT INTO {} ({COLUMNS}) SELECT {COLUMNS} FROM temp.ops_rollup_stage WHERE 1
            ON CONFLICT(bucket_us,coalesce(platform,''),coalesce(group_id,'00000000-0000-0000-0000-000000000000'))
            DO UPDATE SET {updates}",self.table());
        sqlx::query(&sql).execute(&mut *write).await?;
        sqlx::query("DELETE FROM temp.ops_rollup_stage")
            .execute(&mut *write)
            .await?;
        write.commit().await?;
        let stamp = |us| {
            DateTime::from_timestamp_micros(us)
                .unwrap()
                .to_rfc3339_opts(SecondsFormat::Secs, true)
        };
        Ok(Some(format!("window={}..{}", stamp(start), stamp(end))))
    }
    async fn tick(self, store: &Store, owner: &str) -> Result<(), sqlx::Error> {
        let started = now_us();
        let (ttl, limit) = match self {
            Self::Hourly => (900, 300),
            Self::Daily => (600, 120),
        };
        {
            let mut db = store.0.acquire().await?;
            if !monitoring(&mut db).await? || !ready(&mut db).await? {
                return Ok(());
            }
            let lease=sqlx::query("INSERT INTO ops_evaluator_leases(name,owner,expires_us) VALUES(?1,?2,?3)
                ON CONFLICT(name) DO UPDATE SET owner=excluded.owner,expires_us=excluded.expires_us WHERE expires_us<=?4")
                .bind(self.job()).bind(owner).bind(started+ttl*1_000_000).bind(started).execute(&mut *db).await?;
            if lease.rows_affected() == 0 {
                return Ok(());
            }
        }
        let result = timeout(
            Duration::from_secs(limit),
            self.collect(store, owner, started),
        )
        .await;
        let ended = now_us();
        sqlx::query("DELETE FROM ops_evaluator_leases WHERE name=? AND owner=?")
            .bind(self.job())
            .bind(owner)
            .execute(&store.0)
            .await?;
        match result {
            Ok(Ok(None)) => Ok(()),
            Ok(Ok(summary)) => heartbeat(store, self.job(), started, ended, None, summary).await,
            _ => {
                heartbeat(
                    store,
                    self.job(),
                    started,
                    ended,
                    Some("ops aggregation incomplete"),
                    None,
                )
                .await
            }
        }
    }
    async fn run(self, store: &Store) {
        let owner = Uuid::now_v7().to_string();
        let seconds = match self {
            Self::Hourly => 600,
            Self::Daily => 3600,
        };
        let mut ticks = interval(Duration::from_secs(seconds));
        ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            ticks.tick().await;
            if self.tick(store, &owner).await.is_err() {
                store.log_warning("ops.aggregation", "Ops aggregation deferred");
            }
        }
    }
}
async fn ready(db: &mut SqliteConnection) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(concat!(
        include_str!("request_mode.sql"),
        " SELECT EXISTS(SELECT 1 FROM mode WHERE errors_ready)"
    ))
    .fetch_one(db)
    .await
}
impl Store {
    pub async fn run_ops_aggregation(&self) {
        if self.8.ops.enabled == Some(false) || self.8.ops.aggregation.enabled == Some(false) {
            return;
        }
        tokio::join!(Period::Hourly.run(self), Period::Daily.run(self));
    }
}

#[cfg(test)]
mod tests {
    use super::{DAY, HOUR, Period};

    #[test]
    fn stable_utc_windows_respect_safety_delay_and_future_buckets() {
        let midnight = 7 * DAY;
        assert_eq!(
            Period::Hourly.window(midnight + 299_000_000, None),
            Some((midnight - 2 * HOUR, midnight - HOUR))
        );
        assert_eq!(
            Period::Hourly.window(midnight + 300_000_000, None),
            Some((midnight - HOUR, midnight))
        );
        assert_eq!(
            Period::Daily.window(midnight + 10 * HOUR, Some(midnight - DAY)),
            Some((midnight - DAY, midnight))
        );
        assert_eq!(
            Period::Daily.window(midnight, Some(midnight + 2 * DAY)),
            None
        );
    }
}
