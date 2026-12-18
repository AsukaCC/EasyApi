use super::{History, Result, SqliteConnection};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

#[derive(Serialize, Deserialize, PartialEq, FromRow)]
pub(super) struct UnownedCount {
    id: String,
    created_us: i64,
}
impl History for UnownedCount {
    const TABLE: &str = "ops_unowned_count_errors";
    const SOURCE_COUNT: Option<&str> = Some(
        "SELECT count(*) FROM public.ops_error_logs WHERE user_id IS NULL AND is_count_tokens",
    );
    const SOURCE: &str =
        "SELECT id::text,(extract(epoch FROM created_at)*1000000)::bigint created_us
        FROM public.ops_error_logs WHERE user_id IS NULL AND is_count_tokens ORDER BY id";
    async fn install(&self, db: &mut SqliteConnection) -> Result<Self> {
        Ok(sqlx::query_as(
            "INSERT INTO ops_unowned_count_errors(id,created_us) VALUES(?,?) RETURNING *",
        )
        .bind(&self.id)
        .bind(self.created_us)
        .fetch_one(db)
        .await?)
    }
}

#[derive(Serialize, Deserialize, PartialEq, FromRow)]
pub(super) struct Probe {
    id: String,
    monitor_id: String,
    model: String,
    status: String,
    latency_ms: Option<i64>,
    ping_latency_ms: Option<i64>,
    message: String,
    checked_us: i64,
    quota: Option<String>,
}
impl History for Probe {
    const TABLE: &str = "channel_monitor_histories";
    const SOURCE:&str="SELECT id::text,monitor_id::text,model,status,latency_ms::bigint,ping_latency_ms::bigint,message,
        (extract(epoch FROM checked_at)*1000000)::bigint checked_us,quota::text AS quota FROM public.channel_monitor_histories ORDER BY id";
    fn sanitize(&mut self, stage: &super::Stage) -> Result<()> {
        self.quota = self
            .quota
            .as_deref()
            .map(super::probe_quota::project)
            .transpose()?;
        self.message = easyapi::monitor_sample(&self.message);
        self.model = stage.history_model(&self.model);
        Ok(())
    }
    async fn install(&self, db: &mut SqliteConnection) -> Result<Self> {
        Ok(sqlx::query_as("INSERT INTO channel_monitor_histories(id,monitor_id,model,status,latency_ms,ping_latency_ms,message,checked_us,quota)
            VALUES(?,?,?,?,?,?,?,?,?) RETURNING *").bind(&self.id).bind(&self.monitor_id).bind(&self.model).bind(&self.status)
            .bind(self.latency_ms).bind(self.ping_latency_ms).bind(&self.message).bind(self.checked_us).bind(&self.quota).fetch_one(db).await?)
    }
}

#[derive(Serialize, Deserialize, PartialEq, FromRow)]
pub(super) struct Daily {
    id: String,
    monitor_id: String,
    model: String,
    day_us: i64,
    total_checks: i64,
    ok_count: i64,
    operational_count: i64,
    degraded_count: i64,
    failed_count: i64,
    error_count: i64,
    sum_latency_ms: i64,
    count_latency: i64,
    sum_ping_latency_ms: i64,
    count_ping_latency: i64,
    computed_us: i64,
}
impl History for Daily {
    const TABLE: &str = "channel_monitor_daily_rollups";
    const SOURCE:&str="SELECT id::text,monitor_id::text,model,
        (extract(epoch FROM (bucket_date::timestamp AT TIME ZONE 'UTC'))*1000000)::bigint day_us,
        total_checks::bigint,ok_count::bigint,operational_count::bigint,degraded_count::bigint,failed_count::bigint,error_count::bigint,
        sum_latency_ms::bigint,count_latency::bigint,sum_ping_latency_ms::bigint,count_ping_latency::bigint,
        (extract(epoch FROM computed_at)*1000000)::bigint computed_us FROM public.channel_monitor_daily_rollups ORDER BY id";
    fn sanitize(&mut self, stage: &super::Stage) -> Result<()> {
        self.model = stage.history_model(&self.model);
        Ok(())
    }
    async fn install(&self, db: &mut SqliteConnection) -> Result<Self> {
        Ok(sqlx::query_as("INSERT INTO channel_monitor_daily_rollups(id,monitor_id,model,day_us,total_checks,ok_count,
            operational_count,degraded_count,failed_count,error_count,sum_latency_ms,count_latency,sum_ping_latency_ms,count_ping_latency,computed_us)
            VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?) RETURNING *").bind(&self.id).bind(&self.monitor_id).bind(&self.model).bind(self.day_us)
            .bind(self.total_checks).bind(self.ok_count).bind(self.operational_count).bind(self.degraded_count).bind(self.failed_count).bind(self.error_count)
            .bind(self.sum_latency_ms).bind(self.count_latency).bind(self.sum_ping_latency_ms).bind(self.count_ping_latency).bind(self.computed_us).fetch_one(db).await?)
    }
}

#[derive(Serialize, Deserialize, PartialEq, FromRow)]
pub(super) struct Watermark {
    id: i64,
    day_us: Option<i64>,
    updated_us: i64,
}
impl History for Watermark {
    const TABLE: &str = "channel_monitor_aggregation_watermark";
    const SOURCE:&str="SELECT id::bigint,(extract(epoch FROM (last_aggregated_date::timestamp AT TIME ZONE 'UTC'))*1000000)::bigint day_us,
        (extract(epoch FROM updated_at)*1000000)::bigint updated_us FROM public.channel_monitor_aggregation_watermark ORDER BY id";
    async fn install(&self, db: &mut SqliteConnection) -> Result<Self> {
        Ok(sqlx::query_as("INSERT INTO channel_monitor_aggregation_watermark(id,day_us,updated_us) VALUES(?,?,?) RETURNING *")
            .bind(self.id).bind(self.day_us).bind(self.updated_us).fetch_one(db).await?)
    }
}
