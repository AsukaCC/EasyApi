//! Global one-minute system snapshots used by the dashboard alert rules.
mod resources;
use super::jobs::{heartbeat, now_us};
use super::requests::{self, Counts, MINUTE};
use super::{Store, panel::Panel};
use serde_json::json;
use std::time::Duration;
use tokio::time::timeout;
use uuid::Uuid;

async fn queue_depth(store: &Store, now: i64) -> Result<i64, sqlx::Error> {
    let waiting: std::collections::HashMap<_, _> = store
        .2
        .accounts
        .occupancy()
        .into_iter()
        .filter(|(_, load)| load.waiting > 0)
        .map(|(id, load)| (id, load.waiting))
        .collect();
    if waiting.is_empty() {
        return Ok(0);
    }
    sqlx::query_scalar("SELECT coalesce(sum(w.value),0) FROM json_each(?1) w
        JOIN upstream_account_data d ON d.account_id=w.key JOIN upstream_accounts a ON a.id=d.account_id
        WHERE a.deleted_at IS NULL AND d.status='active' AND d.schedulable AND d.fingerprint_cooldown_until_us IS NULL
        AND (NOT d.auto_pause OR d.expires_at IS NULL OR d.expires_at>?2)
        AND (d.temp_unschedulable_until IS NULL OR d.temp_unschedulable_until<=?2)
        AND (d.overload_until IS NULL OR d.overload_until<=?2)
        AND (d.rate_limit_reset_at IS NULL OR d.rate_limit_reset_at<=?2)")
        .bind(json!(waiting).to_string())
        .bind(now)
        .fetch_one(&store.0).await
}

async fn record(store: &Store, start: i64, stats: resources::Resources) -> Result<(), sqlx::Error> {
    let depth = timeout(
        Duration::from_secs(2),
        queue_depth(store, start / 1_000_000),
    )
    .await
    .ok()
    .and_then(Result::ok);
    let minute = start.div_euclid(MINUTE) * MINUTE;
    let mut read = store.0.begin().await?;
    let counts = Counts::read(&mut read, minute, 1, "", None).await?;
    let [duration, ttft] = if counts.is_some() {
        requests::latency(&mut read, minute).await?
    } else {
        Default::default()
    };
    read.commit().await?;
    let counts = counts.as_ref();
    let classified = counts.filter(|counts| counts.classified());
    let rate = |n: i64| (n as f64 / 60. * 10.).round() / 10.;
    let idle = store.0.num_idle() as i64;
    let active = (i64::from(store.0.size()) - idle).max(0);
    // One writer records each global minute. Preserve all historical IDs during migration.
    sqlx::query("INSERT INTO ops_system_metrics(id,created_us,window_minutes,cpu_usage_percent,memory_used_mb,memory_total_mb,memory_usage_percent,
        concurrency_queue_depth,db_ok,db_conn_active,db_conn_idle,
        success_count,error_count_total,business_limited_count,error_count_sla,upstream_error_count_excl_429_529,upstream_429_count,upstream_529_count,
        token_consumed,account_switch_count,qps,tps,
        duration_p50_ms,duration_p90_ms,duration_p95_ms,duration_p99_ms,duration_avg_ms,duration_max_ms,
        ttft_p50_ms,ttft_p90_ms,ttft_p95_ms,ttft_p99_ms,ttft_avg_ms,ttft_max_ms)
        SELECT ?1,?2,1,?3,?4,?5,?6,?7,1,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,
        ?21,?22,?23,?24,?25,?26,?27,?28,?29,?30,?31,?32 WHERE NOT EXISTS(SELECT 1 FROM ops_system_metrics
            WHERE window_minutes=1 AND platform IS NULL AND group_id IS NULL AND created_us=?2)")
        .bind(Uuid::now_v7().to_string())
        .bind(minute)
        .bind(stats.cpu)
        .bind(stats.used_mb)
        .bind(stats.total_mb)
        .bind(stats.memory)
        .bind(depth)
        .bind(active)
        .bind(idle)
        .bind(counts.map(|c|c.success))
        .bind(counts.map(|c|c.error_total))
        .bind(classified.map(|c| c.limited))
        .bind(classified.map(|c| c.error_sla))
        .bind(classified.map(|c| c.provider))
        .bind(classified.map(|c| c.provider_429))
        .bind(classified.map(|c| c.provider_529))
        .bind(counts.map(|c|c.tokens))
        .bind(classified.map(|c| c.switches))
        .bind(counts.map(|c|rate(c.success+c.error_total)))
        .bind(counts.map(|c|rate(c.tokens)))
        .bind(duration.percentiles[0])
        .bind(duration.percentiles[1])
        .bind(duration.percentiles[2])
        .bind(duration.percentiles[3])
        .bind(duration.average)
        .bind(duration.maximum)
        .bind(ttft.percentiles[0])
        .bind(ttft.percentiles[1])
        .bind(ttft.percentiles[2])
        .bind(ttft.percentiles[3])
        .bind(ttft.average)
        .bind(ttft.maximum)
        .execute(&store.0).await?;
    Ok(())
}

impl Store {
    pub async fn run_ops_metrics(&self) {
        if self.8.ops.enabled == Some(false) {
            return;
        }
        let mut sampler = resources::Sampler::default();
        loop {
            let settings = async { Panel::read(&mut *self.0.acquire().await?).await }.await;
            let mut interval = 60;
            if let Ok(panel) = settings {
                interval = panel.ops_metrics_interval_seconds as u64;
                if panel.ops_monitoring_enabled {
                    let start = now_us();
                    let sampled =
                        tokio::task::spawn_blocking(move || (sampler.sample(), sampler)).await;
                    let success = match sampled {
                        Ok((stats, next)) => {
                            sampler = next;
                            matches!(
                                timeout(Duration::from_secs(10), record(self, start, stats)).await,
                                Ok(Ok(()))
                            )
                        }
                        Err(_) => {
                            sampler = resources::Sampler::default();
                            false
                        }
                    };
                    let error = (!success).then_some("system metrics collection incomplete");
                    if heartbeat(self, "ops_metrics_collector", start, now_us(), error, None)
                        .await
                        .is_err()
                    {
                        self.log_warning("ops.metrics", "Ops metrics heartbeat deferred");
                    }
                }
            }
            tokio::time::sleep(Duration::from_secs(interval)).await;
        }
    }
}

#[derive(Default, sqlx::FromRow)]
pub(super) struct Global {
    pub cpu_usage_percent: Option<f64>,
    pub memory_usage_percent: Option<f64>,
    pub concurrency_queue_depth: Option<i64>,
}
impl Global {
    pub async fn latest(store: &Store) -> Result<Option<Self>, sqlx::Error> {
        sqlx::query_as(
            "SELECT cpu_usage_percent,memory_usage_percent,concurrency_queue_depth
            FROM ops_system_metrics WHERE window_minutes=1 AND platform IS NULL AND group_id IS NULL
            ORDER BY created_us DESC,id DESC LIMIT 1",
        )
        .fetch_optional(&store.0)
        .await
    }
}
