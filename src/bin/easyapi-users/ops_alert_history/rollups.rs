use super::{History, Result, SqliteConnection};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

#[derive(Serialize, Deserialize, PartialEq, FromRow)]
pub(super) struct Rollup<const DAILY: bool> {
    id: String,
    bucket_us: i64,
    platform: Option<String>,
    group_id: Option<String>,
    success_count: i64,
    error_count_total: i64,
    business_limited_count: i64,
    error_count_sla: i64,
    upstream_error_count_excl_429_529: i64,
    upstream_429_count: i64,
    upstream_529_count: i64,
    token_consumed: i64,
    ttft_sample_count: i64,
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
    computed_us: i64,
    created_us: i64,
}

macro_rules! source {
    ($bucket:literal,$table:literal) => {
        concat!("SELECT id::text, (extract(epoch FROM ", $bucket, ")*1000000)::bigint AS bucket_us,
            platform, group_id::text, success_count, error_count_total, business_limited_count,
            error_count_sla, upstream_error_count_excl_429_529, upstream_429_count, upstream_529_count,
            token_consumed, ttft_sample_count, duration_p50_ms::bigint, duration_p90_ms::bigint,
            duration_p95_ms::bigint, duration_p99_ms::bigint, duration_avg_ms, duration_max_ms::bigint,
            ttft_p50_ms::bigint, ttft_p90_ms::bigint, ttft_p95_ms::bigint, ttft_p99_ms::bigint, ttft_avg_ms,
            ttft_max_ms::bigint, (extract(epoch FROM computed_at)*1000000)::bigint AS computed_us,
            (extract(epoch FROM created_at)*1000000)::bigint AS created_us
        FROM public.", $table, " ORDER BY id")
    };
}
impl<const DAILY: bool> History for Rollup<DAILY> {
    const TABLE: &str = if DAILY {
        "ops_metrics_daily"
    } else {
        "ops_metrics_hourly"
    };
    const SOURCE: &str = if DAILY {
        source!(
            "(bucket_date::timestamp AT TIME ZONE 'UTC')",
            "ops_metrics_daily"
        )
    } else {
        source!("bucket_start", "ops_metrics_hourly")
    };
    async fn install(&self, db: &mut SqliteConnection) -> Result<Self> {
        let statement = format!("INSERT INTO {} (
            id, bucket_us, platform, group_id, success_count, error_count_total, business_limited_count,
            error_count_sla, upstream_error_count_excl_429_529, upstream_429_count, upstream_529_count,
            token_consumed, ttft_sample_count, duration_p50_ms, duration_p90_ms, duration_p95_ms,
            duration_p99_ms, duration_avg_ms, duration_max_ms, ttft_p50_ms, ttft_p90_ms, ttft_p95_ms,
            ttft_p99_ms, ttft_avg_ms, ttft_max_ms, computed_us, created_us
        ) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?) RETURNING *", Self::TABLE);
        Ok(sqlx::query_as(&statement)
            .bind(&self.id)
            .bind(self.bucket_us)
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
            .bind(self.ttft_sample_count)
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
            .bind(self.computed_us)
            .bind(self.created_us)
            .fetch_one(db)
            .await?)
    }
}
