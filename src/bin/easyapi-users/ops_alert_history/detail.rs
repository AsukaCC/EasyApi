use super::{History, Stage};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{FromRow, SqliteConnection};

#[derive(Serialize, Deserialize, PartialEq, FromRow)]
pub(super) struct Detail {
    id: String,
    created_us: i64,
    user_id: Option<String>,
    key_id: Option<String>,
    group_id: Option<String>,
    account_id: Option<String>,
    client_status: Option<i64>,
    duration_ms: Option<i64>,
    source_account_platform: Option<String>,
    is_count_tokens: bool,
    record: String,
}

impl History for Detail {
    const TABLE: &str = "ops_archived_error_details";
    const SOURCE_COUNT: Option<&str> = Some("SELECT count(*) FROM public.ops_error_logs");
    const SOURCE: &str = include_str!("detail_source.sql");

    fn sanitize(&mut self, stage: &Stage) -> Result<()> {
        let mut value: Value =
            serde_json::from_str(&self.record).context("invalid historical error detail")?;
        let obj = value
            .as_object_mut()
            .context("invalid historical error fields")?;
        for key in ["model", "requested_model", "upstream_model"] {
            if let Some(Value::String(s)) = obj.get_mut(key)
                && !s.is_empty()
            {
                *s = stage.history_model(s);
            }
        }
        // A masked ID must still distinguish independent requests during correlated lookups.
        for key in ["request_id", "client_request_id"] {
            if let Some(Value::String(s)) = obj.get_mut(key) {
                *s = stage.history_request_id(key, s);
            }
        }
        easyapi::ops_log_redact::project_error_detail(obj)?;
        self.record = value.to_string();
        Ok(())
    }

    async fn install(&self, db: &mut SqliteConnection) -> Result<Self> {
        Ok(sqlx::query_as("INSERT INTO ops_archived_error_details(id,created_us,user_id,key_id,group_id,account_id,
            client_status,is_count_tokens,record,error_id,owned_probe,unowned_probe,duration_ms,source_account_platform) VALUES(
            ?1,?2,?3,?4,?5,?6,?7,?8,?9,CASE WHEN NOT ?8 THEN ?1 END,
            CASE WHEN ?8 AND ?3 IS NOT NULL THEN ?1 END, CASE WHEN ?8 AND ?3 IS NULL THEN ?1 END,?10,?11) RETURNING *")
            .bind(&self.id).bind(self.created_us).bind(&self.user_id).bind(&self.key_id).bind(&self.group_id)
            .bind(&self.account_id).bind(self.client_status).bind(self.is_count_tokens).bind(&self.record).bind(self.duration_ms).bind(&self.source_account_platform)
            .fetch_one(db).await?)
    }
}
