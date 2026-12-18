use super::{History, Result, SqliteConnection};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

#[derive(Serialize, Deserialize, PartialEq, FromRow)]
pub(super) struct SystemMetrics {
    id: String,
    created_us: i64,
    window_minutes: i64,
    platform: Option<String>,
    group_id: Option<String>,
    success_count: Option<i64>,
    error_count_total: Option<i64>,
    business_limited_count: Option<i64>,
    error_count_sla: Option<i64>,
    upstream_error_count_excl_429_529: Option<i64>,
    upstream_429_count: Option<i64>,
    upstream_529_count: Option<i64>,
    token_consumed: Option<i64>,
    account_switch_count: Option<i64>,
    qps: Option<f64>,
    tps: Option<f64>,
    duration_p50_ms: Option<i64>,
    duration_p90_ms: Option<i64>,
    duration_p95_ms: Option<i64>,
    duration_p99_ms: Option<i64>,
    duration_avg_ms: Option<f64>,
    duration_max_ms: Option<i64>,
    ttft_p50_ms: Option<i64>,
    ttft_p90_ms: Option<i64>,
    ttft_p95_ms: Option<i64>,
    ttft_p99_ms: Option<i64>,
    ttft_avg_ms: Option<f64>,
    ttft_max_ms: Option<i64>,
    cpu_usage_percent: Option<f64>,
    memory_used_mb: Option<i64>,
    memory_total_mb: Option<i64>,
    memory_usage_percent: Option<f64>,
    db_ok: Option<bool>,
    redis_ok: Option<bool>,
    redis_conn_total: Option<i64>,
    redis_conn_idle: Option<i64>,
    db_conn_active: Option<i64>,
    db_conn_idle: Option<i64>,
    db_conn_waiting: Option<i64>,
    goroutine_count: Option<i64>,
    concurrency_queue_depth: Option<i64>,
}
impl History for SystemMetrics {
    const TABLE: &str = "ops_system_metrics";
    const SOURCE: &str = "SELECT
            id::text, (extract(epoch FROM created_at)*1000000)::bigint AS created_us, window_minutes::bigint,
            platform, group_id::text, success_count::bigint, error_count_total::bigint, business_limited_count::bigint,
            error_count_sla::bigint, upstream_error_count_excl_429_529::bigint, upstream_429_count::bigint,
            upstream_529_count::bigint, token_consumed::bigint, account_switch_count::bigint, qps, tps, duration_p50_ms::bigint,
            duration_p90_ms::bigint, duration_p95_ms::bigint, duration_p99_ms::bigint, duration_avg_ms, duration_max_ms::bigint,
            ttft_p50_ms::bigint, ttft_p90_ms::bigint, ttft_p95_ms::bigint, ttft_p99_ms::bigint, ttft_avg_ms,
            ttft_max_ms::bigint, cpu_usage_percent, memory_used_mb::bigint, memory_total_mb::bigint, memory_usage_percent,
            db_ok, redis_ok, redis_conn_total::bigint, redis_conn_idle::bigint, db_conn_active::bigint, db_conn_idle::bigint,
            db_conn_waiting::bigint, goroutine_count::bigint, concurrency_queue_depth::bigint
        FROM public.ops_system_metrics ORDER BY id";
    async fn install(&self, db: &mut SqliteConnection) -> Result<Self> {
        Ok(sqlx::query_as("INSERT INTO ops_system_metrics(
            id, created_us, window_minutes, platform, group_id, success_count, error_count_total, business_limited_count,
            error_count_sla, upstream_error_count_excl_429_529, upstream_429_count, upstream_529_count, token_consumed,
            account_switch_count, qps, tps, duration_p50_ms, duration_p90_ms, duration_p95_ms, duration_p99_ms,
            duration_avg_ms, duration_max_ms, ttft_p50_ms, ttft_p90_ms, ttft_p95_ms, ttft_p99_ms, ttft_avg_ms,
            ttft_max_ms, cpu_usage_percent, memory_used_mb, memory_total_mb, memory_usage_percent, db_ok, redis_ok,
            redis_conn_total, redis_conn_idle, db_conn_active, db_conn_idle, db_conn_waiting, goroutine_count,
            concurrency_queue_depth
        ) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?) RETURNING *")
            .bind(&self.id)
            .bind(self.created_us)
            .bind(self.window_minutes)
            .bind(&self.platform)
            .bind(&self.group_id)
            .bind(self.success_count)
            .bind(self.error_count_total)
            .bind(self.business_limited_count)
            .bind(self.error_count_sla)
            .bind(self.upstream_error_count_excl_429_529)
            .bind(self.upstream_429_count)
            .bind(self.upstream_529_count)
            .bind(self.token_consumed)
            .bind(self.account_switch_count)
            .bind(self.qps)
            .bind(self.tps)
            .bind(self.duration_p50_ms)
            .bind(self.duration_p90_ms)
            .bind(self.duration_p95_ms)
            .bind(self.duration_p99_ms)
            .bind(self.duration_avg_ms)
            .bind(self.duration_max_ms)
            .bind(self.ttft_p50_ms)
            .bind(self.ttft_p90_ms)
            .bind(self.ttft_p95_ms)
            .bind(self.ttft_p99_ms)
            .bind(self.ttft_avg_ms)
            .bind(self.ttft_max_ms)
            .bind(self.cpu_usage_percent)
            .bind(self.memory_used_mb)
            .bind(self.memory_total_mb)
            .bind(self.memory_usage_percent)
            .bind(self.db_ok)
            .bind(self.redis_ok)
            .bind(self.redis_conn_total)
            .bind(self.redis_conn_idle)
            .bind(self.db_conn_active)
            .bind(self.db_conn_idle)
            .bind(self.db_conn_waiting)
            .bind(self.goroutine_count)
            .bind(self.concurrency_queue_depth)
            .fetch_one(db).await?)
    }
}
