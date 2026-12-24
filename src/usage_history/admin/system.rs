//! Direct tests have no personal owner or API key. Join them only in admin reports.
use crate::{
    groups::point_number,
    usage_history::{Error, Result, repo::cost_e10},
};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::collections::HashMap;

#[derive(sqlx::FromRow)]
struct TestRow {
    id: String,
    actor_id: String,
    request_id: String,
    purpose: String,
    account_id: Option<String>,
    name: Option<String>,
    group_id: Option<String>,
    model: String,
    upstream_model: Option<String>,
    response_model: Option<String>,
    effort: Option<String>,
    endpoint: String,
    upstream_path: Option<String>,
    stream: bool,
    measured_us: i64,
    outcome: String,
    duration_ms: Option<i64>,
    first_token_ms: Option<i64>,
    input_tokens: i64,
    output_tokens: i64,
    cache_create: i64,
    cache_read: i64,
    base_cost: String,
    rate_e4: i64,
}

impl TestRow {
    fn dto(self, restricted: bool) -> Result<Value> {
        let at = DateTime::<Utc>::from_timestamp_micros(self.measured_us).ok_or(Error::Storage)?;
        let base = cost_e10(&self.base_cost, false)?;
        let upstream = self.upstream_model.as_ref().unwrap_or(&self.model);
        let mismatch = self
            .response_model
            .as_ref()
            .map(|v| !upstream.eq_ignore_ascii_case(v));
        let mut v = json!({
            "id":self.id,"user_id":self.actor_id,"api_key_id":null,"account_id":self.account_id,
            "request_id":self.request_id,"model":self.model,"group_id":self.group_id,
            "inbound_endpoint":self.endpoint,"upstream_endpoint":self.upstream_path,
            "upstream_model":self.upstream_model,"upstream_response_model":self.response_model,
            "upstream_model_mismatch":mismatch,"reasoning_effort":self.effort,
            "created_at":at.to_rfc3339_opts(chrono::SecondsFormat::AutoSi,true),
            "input_tokens":self.input_tokens,"output_tokens":self.output_tokens,
            "cache_read_tokens":self.cache_read,"cache_creation_tokens":self.cache_create,
            "duration_ms":self.duration_ms,"first_token_ms":self.first_token_ms,
            "request_type":"test","system_test":true,"test_purpose":self.purpose,"test_outcome":self.outcome,
            "stream":self.stream,"openai_ws_mode":false,"billing_type":null,"billing_mode":"system",
            "rate_multiplier":0,"total_cost":point_number(base,10),"actual_cost":0,
            "account_rate_multiplier":point_number(self.rate_e4.into(),4),"account_stats_cost":point_number(base,10),
            "account_billed_points":point_number(base.checked_mul(self.rate_e4.into()).ok_or(Error::Storage)?,14)
        });
        if let Some((session, _)) = self
            .request_id
            .strip_prefix("fingerprint:")
            .and_then(|x| x.rsplit_once(':'))
        {
            v["session_id"] = session.into();
        }
        if !restricted {
            v["user"] =
                json!({"id":self.actor_id,"username":"System test","role":"system","email":""});
            if let Some(name) = self.name {
                v["account"] = json!({"id":self.account_id,"name":name});
            }
        }
        Ok(v)
    }
}

pub(super) async fn append(
    db: &mut SqliteConnection,
    ids: &[&str],
    restricted: bool,
    records: &mut HashMap<String, Value>,
) -> Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let rows = sqlx::query_as::<_, TestRow>(
        "SELECT t.*,a.name FROM system_test_requests t
        LEFT JOIN upstream_accounts a ON a.id=t.account_id AND a.deleted_at IS NULL
        WHERE t.id IN (SELECT value FROM json_each(?)) AND t.measured_us IS NOT NULL",
    )
    .bind(json!(ids).to_string())
    .fetch_all(db)
    .await?;
    for row in rows {
        records.insert(row.id.clone(), row.dto(restricted)?);
    }
    Ok(())
}
