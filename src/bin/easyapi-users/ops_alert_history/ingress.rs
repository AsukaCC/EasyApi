use super::{History, Result, SqliteConnection};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

#[derive(Serialize, Deserialize, PartialEq, FromRow)]
pub(super) struct Ingress {
    id: String,
    bucket_us: i64,
    reject_reason: String,
    route_family: String,
    protocol: String,
    client_ip: String,
    user_id: String,
    api_key_id: String,
    request_count: i64,
    first_us: i64,
    last_us: i64,
    created_us: i64,
    updated_us: i64,
}
impl History for Ingress {
    const TABLE: &str = "ops_ingress_reject_aggregates";
    // An unexpected free-text dimension fails source decoding instead of entering the archive.
    const SOURCE:&str="SELECT id::text,(extract(epoch FROM bucket_start)*1000000)::bigint AS bucket_us,
        CASE WHEN reject_reason IN ('unknown','other','query_api_key_deprecated','api_key_required','invalid_api_key',
            'invalid_auth_rate_limited','api_key_auth_overloaded','api_key_disabled','ip_restricted','user_inactive',
            'group_deleted','group_disabled','group_not_allowed','group_unassigned') THEN reject_reason END AS reject_reason,
        CASE WHEN route_family IN ('codex','messages','responses','chat_completions','images','videos','embeddings','models','other')
            THEN route_family END AS route_family,
        CASE WHEN protocol IN ('openai','anthropic','gateway','other') THEN protocol END AS protocol,
        CASE WHEN masklen(client_ip)=CASE WHEN family(client_ip)=4 THEN 32 ELSE 128 END THEN host(client_ip) END AS client_ip,
        user_id::text,api_key_id::text,request_count,(extract(epoch FROM first_seen)*1000000)::bigint AS first_us,
        (extract(epoch FROM last_seen)*1000000)::bigint AS last_us,(extract(epoch FROM created_at)*1000000)::bigint AS created_us,
        (extract(epoch FROM updated_at)*1000000)::bigint AS updated_us FROM public.ops_ingress_reject_aggregates ORDER BY id";
    async fn install(&self, db: &mut SqliteConnection) -> Result<Self> {
        Ok(sqlx::query_as("INSERT INTO ops_ingress_reject_aggregates(id,bucket_us,reject_reason,route_family,protocol,client_ip,
            user_id,api_key_id,request_count,first_us,last_us,created_us,updated_us) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?) RETURNING *")
            .bind(&self.id).bind(self.bucket_us).bind(&self.reject_reason).bind(&self.route_family).bind(&self.protocol)
            .bind(&self.client_ip).bind(&self.user_id).bind(&self.api_key_id).bind(self.request_count).bind(self.first_us)
            .bind(self.last_us).bind(self.created_us).bind(self.updated_us).fetch_one(db).await?)
    }
}
