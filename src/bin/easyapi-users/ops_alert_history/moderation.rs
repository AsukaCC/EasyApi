use super::{History, Result, SqliteConnection, Stage};
use anyhow::{Context, ensure};
use easyapi::moderation_excerpt;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::FromRow;

#[derive(FromRow, Deserialize, Serialize, PartialEq)]
pub(super) struct Log {
    id: String,
    user_id: Option<String>,
    group_id: Option<String>,
    endpoint: String,
    action: String,
    flagged: bool,
    auto_banned: bool,
    created_us: i64,
    detail: String,
}

impl Log {
    fn project(&mut self) -> Result<()> {
        let mut detail: Value = serde_json::from_str(&self.detail)?;
        let fields = detail
            .as_object_mut()
            .context("invalid moderation log detail")?;
        // The Go response omits absent references, timings and engine metadata.
        for key in [
            "user_id",
            "api_key_id",
            "group_id",
            "queue_delay_ms",
            "upstream_latency_ms",
            "engine_meta",
        ] {
            if fields.get(key).is_some_and(Value::is_null) {
                fields.remove(key);
            }
        }
        for key in [
            "api_key_name",
            "group_name",
            "provider",
            "model",
            "mode",
            "highest_category",
            "matched_keyword",
            "input_excerpt",
            "error",
            "request_id",
            "user_email",
        ] {
            if let Some(text) = fields.get(key).and_then(Value::as_str) {
                if (key == "request_id" && uuid::Uuid::parse_str(text).is_ok())
                    || (key == "user_email" && email_address::EmailAddress::is_valid(text))
                {
                    continue;
                }
                fields.insert(key.into(), json!(moderation_excerpt(text)));
            }
        }
        for key in ["threshold_snapshot", "category_scores"] {
            if let Some(scores) = fields.get_mut(key).filter(|v| !v.is_null()) {
                let scores = scores
                    .as_object_mut()
                    .context("invalid moderation scores")?;
                let mut public = serde_json::Map::new();
                for (name, score) in std::mem::take(scores) {
                    ensure!(score.is_number(), "invalid moderation score");
                    ensure!(
                        public.insert(moderation_excerpt(&name), score).is_none(),
                        "moderation score names collide after redaction"
                    );
                }
                *scores = public;
            }
        }
        if let Some(meta) = fields.get_mut("engine_meta") {
            let fields = meta
                .as_object_mut()
                .context("invalid moderation engine metadata")?;
            fields.retain(|k, _| {
                matches!(
                    k.as_str(),
                    "engine" | "model" | "rules_version" | "skipped_images"
                )
            });
            for key in ["engine", "model", "rules_version"] {
                let text = fields.get(key).and_then(Value::as_str).unwrap_or("");
                fields.insert(key.into(), json!(moderation_excerpt(text)));
            }
            let skipped = fields
                .get("skipped_images")
                .and_then(Value::as_i64)
                .unwrap_or_default();
            fields.insert("skipped_images".into(), json!(skipped));
        }
        self.endpoint = moderation_excerpt(&self.endpoint);
        self.action = moderation_excerpt(&self.action);
        fields.insert("endpoint".into(), json!(self.endpoint));
        fields.insert("action".into(), json!(self.action));
        fields.insert(
            "created_at".into(),
            json!(
                chrono::DateTime::from_timestamp_micros(self.created_us)
                    .context("invalid historical moderation time")?
            ),
        );
        self.detail = serde_json::to_string(&detail)?;
        Ok(())
    }
}

impl History for Log {
    const TABLE: &str = "content_moderation_logs";
    // Project only fields returned by the pinned handler, including nullable references.
    const SOURCE: &str = "SELECT id::text,user_id::text,group_id::text,endpoint,action,flagged,auto_banned,
      (extract(epoch FROM created_at)*1000000)::bigint created_us,
      jsonb_build_object('id',id::text,'request_id',request_id,'user_id',user_id::text,
      'user_email',user_email,'api_key_id',api_key_id::text,'api_key_name',api_key_name,
      'group_id',group_id::text,'group_name',group_name,'provider',provider,'model',model,'mode',mode,
      'flagged',flagged,'highest_category',highest_category,'highest_score',highest_score,
      'matched_keyword',matched_keyword,'category_scores',category_scores,'threshold_snapshot',threshold_snapshot,
      'input_excerpt',input_excerpt,'upstream_latency_ms',upstream_latency_ms,'error',error,
      'violation_count',violation_count,'auto_banned',auto_banned,'email_sent',email_sent,
      'queue_delay_ms',queue_delay_ms,'engine_meta',engine_meta)::text detail
      FROM public.content_moderation_logs ORDER BY id";
    fn sanitize(&mut self, _: &Stage) -> Result<()> {
        self.project()
    }
    async fn install(&self, db: &mut SqliteConnection) -> Result<Self> {
        Ok(sqlx::query_as(
            "INSERT INTO content_moderation_logs
            (id,user_id,group_id,endpoint,action,flagged,auto_banned,created_us,detail)
            VALUES(?,?,?,?,?,?,?,?,?) RETURNING *",
        )
        .bind(&self.id)
        .bind(&self.user_id)
        .bind(&self.group_id)
        .bind(&self.endpoint)
        .bind(&self.action)
        .bind(self.flagged)
        .bind(self.auto_banned)
        .bind(self.created_us)
        .bind(&self.detail)
        .fetch_one(db)
        .await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_keeps_ban_results_and_removes_private_excerpts() -> Result<()> {
        let mut log = Log {id:"fixture".into(),user_id:None,group_id:None,endpoint:"/v1/messages".into(),
            action:"block".into(),flagged:true,auto_banned:true,created_us:1,
            detail:json!({"group_id":null,"input_excerpt":"authorization: synthetic",
                "engine_meta":{"engine":"typesafe","unused":"fixture"},"email_sent":true,"violation_count":7}).to_string()};
        log.project()?;
        let detail: Value = serde_json::from_str(&log.detail)?;
        assert_eq!(detail["input_excerpt"], "[redacted]");
        assert!(detail.get("group_id").is_none() && detail["engine_meta"].get("unused").is_none());
        assert_eq!(detail["email_sent"], true);
        assert_eq!(detail["violation_count"], 7);
        Ok(())
    }
}
