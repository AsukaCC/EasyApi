// Only the routing dimensions and counters needed for raw operations metrics leave PostgreSQL.
use super::{History, Result, SqliteConnection};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

#[derive(Serialize, Deserialize, PartialEq, FromRow)]
pub(super) struct RequestError {
    id: String,
    created_us: i64,
    group_id: Option<String>,
    platform: Option<String>,
    status_code: Option<i64>,
    upstream_status_code: Option<i64>,
    business_limited: bool,
    provider: bool,
    switches: i64,
}
impl History for RequestError {
    const TABLE: &str = "ops_imported_errors";
    const SOURCE_COUNT: Option<&str> =
        Some("SELECT count(*) FROM public.ops_error_logs WHERE NOT is_count_tokens");
    const SOURCE: &str = "SELECT id::text, (extract(epoch FROM created_at)*1000000)::bigint AS created_us,
        group_id::text,platform,status_code::bigint,upstream_status_code::bigint,is_business_limited AS business_limited,
        coalesce(error_owner='provider',false) AS provider,
        (SELECT count(*) FROM jsonb_array_elements(coalesce(nullif(upstream_errors,'null'::jsonb),'[]'::jsonb)) ev
            WHERE split_part(ev->>'kind',':',1) IN ('failover','retry_exhausted_failover','failover_on_400')) AS switches
        FROM public.ops_error_logs WHERE NOT is_count_tokens ORDER BY id";
    async fn install(&self, db: &mut SqliteConnection) -> Result<Self> {
        Ok(sqlx::query_as("INSERT INTO ops_imported_errors(id,created_us,group_id,platform,status_code,upstream_status_code,business_limited,provider,switches)
            VALUES(?,?,?,?,?,?,?,?,?) RETURNING *")
        .bind(&self.id)
        .bind(self.created_us)
        .bind(&self.group_id)
        .bind(&self.platform)
            .bind(self.status_code)
        .bind(self.upstream_status_code)
        .bind(self.business_limited)
        .bind(self.provider)
            .bind(self.switches)
        .fetch_one(db).await?)
    }
}
