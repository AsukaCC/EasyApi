use super::{History, Result, SqliteConnection};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

#[derive(Serialize, Deserialize, PartialEq, FromRow)]
pub(super) struct Resolution {
    id: String,
    resolved: bool,
    resolved_us: Option<i64>,
    resolved_by: Option<String>,
}

impl History for Resolution {
    const TABLE: &str = "ops_error_resolutions";
    const SOURCE_COUNT: Option<&str> = Some(
        "SELECT count(*) FROM public.ops_error_logs
        WHERE resolved OR resolved_at IS NOT NULL OR resolved_by_user_id IS NOT NULL",
    );
    const SOURCE: &str =
        "SELECT id::text, resolved, (extract(epoch FROM resolved_at)*1000000)::bigint resolved_us,
        resolved_by_user_id::text resolved_by FROM public.ops_error_logs
        WHERE resolved OR resolved_at IS NOT NULL OR resolved_by_user_id IS NOT NULL ORDER BY id";

    async fn install(&self, db: &mut SqliteConnection) -> Result<Self> {
        Ok(sqlx::query_as("INSERT INTO ops_error_resolutions(id,resolved,resolved_us,resolved_by)
            SELECT ?1,?2,?3,?4 WHERE EXISTS(SELECT 1 FROM ops_error_identities WHERE id=?1) RETURNING *")
            .bind(&self.id).bind(self.resolved).bind(self.resolved_us).bind(&self.resolved_by)
            .fetch_one(db).await?)
    }
}
