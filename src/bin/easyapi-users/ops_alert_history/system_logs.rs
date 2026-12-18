use super::{History, Result, SqliteConnection};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::FromRow;

#[derive(Serialize, Deserialize, PartialEq, FromRow)]
pub(super) struct Log {
    id: String,
    created_us: i64,
    host: Option<String>,
    level: String,
    component: String,
    message: String,
    request_id: Option<String>,
    client_request_id: Option<String>,
    user_id: Option<String>,
    api_key_id: Option<String>,
    account_id: Option<String>,
    platform: Option<String>,
    model: Option<String>,
    extra: String,
}

// Only structured display fields enter the encrypted staging stream. Arbitrary
// provider payloads and administrator search expressions may contain secrets.
fn fields(raw: &str, names: &[&str]) -> String {
    let mut out = json!({});
    if let Ok(Value::Object(map)) = serde_json::from_str(raw) {
        for &name in names {
            if let Some(v) = map.get(name) {
                out[name] = match v {
                    Value::String(s) => json!(easyapi::ops_log_redact::field(name, s)),
                    Value::Bool(_) | Value::Number(_) | Value::Null => v.clone(),
                    _ => json!("[redacted]"),
                };
            }
        }
    }
    out.to_string()
}
impl History for Log {
    const TABLE: &str = "ops_system_logs";
    const SOURCE:&str="SELECT id::text,(extract(epoch FROM created_at)*1000000)::bigint AS created_us,host,level,component,left(message,600) AS message,
        request_id,client_request_id,user_id::text,api_key_id::text,account_id::text,platform,model,extra::text
        FROM public.ops_system_logs ORDER BY id";
    fn sanitize(&mut self, _stage: &super::Stage) -> Result<()> {
        self.level = easyapi::ops_log_redact::field("level", &self.level);
        self.component = easyapi::ops_log_redact::field("component", &self.component);
        self.message = easyapi::monitor_sample(&self.message);
        for (name, field) in [
            ("host", &mut self.host),
            ("request_id", &mut self.request_id),
            ("client_request_id", &mut self.client_request_id),
            ("platform", &mut self.platform),
            ("model", &mut self.model),
        ] {
            if let Some(v) = field {
                *v = easyapi::ops_log_redact::field(name, v)
            }
        }
        let mut extra =
            serde_json::from_str(&self.extra).unwrap_or_else(|_| json!({"detail":"[redacted]"}));
        easyapi::ops_log_redact::redact_extra(&mut extra);
        self.extra = extra.to_string();
        Ok(())
    }
    async fn install(&self, db: &mut SqliteConnection) -> Result<Self> {
        Ok(sqlx::query_as("INSERT INTO ops_system_logs(id,created_us,host,level,component,message,request_id,client_request_id,
                user_id,api_key_id,account_id,platform,model,extra) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?) RETURNING *")
            .bind(&self.id).bind(self.created_us).bind(&self.host).bind(&self.level).bind(&self.component).bind(&self.message)
            .bind(&self.request_id).bind(&self.client_request_id).bind(&self.user_id).bind(&self.api_key_id).bind(&self.account_id)
            .bind(&self.platform).bind(&self.model).bind(&self.extra).fetch_one(db).await?)
    }
}
#[derive(Serialize, Deserialize, PartialEq, FromRow)]
pub(super) struct CleanupAudit {
    id: String,
    created_us: i64,
    operator_id: String,
    conditions: String,
    deleted_rows: i64,
}
impl History for CleanupAudit {
    const TABLE: &str = "ops_system_log_cleanup_audits";
    const SOURCE:&str="SELECT id::text,(extract(epoch FROM created_at)*1000000)::bigint AS created_us,operator_id::text,
        conditions::text,deleted_rows FROM public.ops_system_log_cleanup_audits ORDER BY id";
    fn sanitize(&mut self, _stage: &super::Stage) -> Result<()> {
        self.conditions = fields(
            &self.conditions,
            &[
                "host",
                "level",
                "component",
                "request_id",
                "client_request_id",
                "user_id",
                "api_key_id",
                "account_id",
                "platform",
                "model",
                "query",
                "start_time",
                "end_time",
            ],
        );
        Ok(())
    }
    async fn install(&self, db: &mut SqliteConnection) -> Result<Self> {
        Ok(sqlx::query_as("INSERT INTO ops_system_log_cleanup_audits(id,created_us,operator_id,conditions,deleted_rows)
            VALUES(?,?,?,?,?) RETURNING *").bind(&self.id).bind(self.created_us).bind(&self.operator_id).bind(&self.conditions)
            .bind(self.deleted_rows).fetch_one(db).await?)
    }
}
