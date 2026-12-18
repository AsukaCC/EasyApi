use super::{
    Error, Result, account_id, bulk_groups, crypto, dto::PrivateFields, list, record_change,
};
use crate::{Store, auth::Admin, proxies};
use axum::{
    body::Bytes,
    extract::{Path, State, rejection::BytesRejection},
    http::StatusCode,
    response::Response,
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize, Default)]
struct Options {
    name: Option<String>,
    priority: Option<i64>,
    concurrency: Option<i64>,
    group_ids: Option<Vec<String>>,
}

pub(super) async fn create(
    State(store): State<Store>,
    Admin(who): Admin,
    Path(raw): Path<String>,
    body: std::result::Result<Bytes, BytesRejection>,
) -> Result<Response> {
    let parent_id = account_id(&raw)?;
    let bytes = proxies::body_bytes(body)?;
    let options = serde_json::from_slice::<Option<Options>>(&bytes)
        .map_err(|e| {
            Error::Bad(if bytes.iter().all(u8::is_ascii_whitespace) {
                "Invalid request: EOF"
            } else if e.is_eof() {
                "Invalid request: unexpected EOF"
            } else {
                "Invalid request"
            })
        })?
        .unwrap_or_default();
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    proxies::authorize_write(&mut tx, &who).await?;
    let parent = list::detail(&mut tx, &store, &parent_id).await?;
    if parent["platform"] != "openai" || parent["type"] != "oauth" {
        return Err(Error::ProxyFailure(
            StatusCode::BAD_REQUEST,
            "SPARK_SHADOW_INVALID_PARENT",
            "spark shadow requires an OpenAI OAuth parent account",
        ));
    }
    if !parent["parent_account_id"].is_null() {
        return Err(Error::ProxyFailure(
            StatusCode::BAD_REQUEST,
            "SPARK_SHADOW_PARENT_IS_SHADOW",
            "spark shadow parent must be a real account, not another spark shadow",
        ));
    }
    let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM managed_upstream_accounts WHERE parent_account_id=? AND deleted_at IS NULL)")
        .bind(&parent_id).fetch_one(&mut *tx).await?;
    if exists {
        return Err(Error::ProxyFailure(
            StatusCode::CONFLICT,
            "SPARK_SHADOW_ALREADY_EXISTS",
            "parent account already has a spark shadow account",
        ));
    }
    let mut groups = options.group_ids.unwrap_or_default();
    if !groups.is_empty() {
        bulk_groups::validate(&mut tx, &groups).await?;
    } else {
        groups = serde_json::from_value(parent["group_ids"].clone()).map_err(|_| Error::Storage)?;
        if groups.is_empty() {
            groups = sqlx::query_scalar("SELECT id FROM groups WHERE platform='openai' AND name='openai-default' AND deleted_at IS NULL AND status='active' ORDER BY sort_order,id LIMIT 1")
                .fetch_all(&mut *tx).await?;
        }
    }
    let requested = options.name.as_deref().unwrap_or("").trim();
    let name = if requested.is_empty() {
        format!("{} (Spark)", parent["name"].as_str().ok_or(Error::Storage)?)
    } else {
        requested.to_owned()
    };
    let name: String = name.chars().take(100).collect();
    let inherit = |n: Option<i64>, field: &str| {
        n.filter(|v| *v > 0)
            .or_else(|| parent[field].as_i64())
            .ok_or(Error::Storage)
    };
    let concurrency = inherit(options.concurrency, "concurrency")?;
    let priority = inherit(options.priority, "priority")?;
    let id = uuid::Uuid::now_v7().to_string();
    let model = "gpt-5.3-codex-spark";
    let mapping = json!({(model):model});
    let mut extra = serde_json::Map::new();
    extra.insert(
        "openai_long_context_billing_enabled".into(),
        (parent["extra"]["openai_long_context_billing_enabled"] == true).into(),
    );
    let cap = super::protection::enable_generic(&mut extra, concurrency);
    let fields = PrivateFields {
        credentials: [("model_mapping".to_owned(), mapping)]
            .into_iter()
            .collect(),
        extra: Some(extra.clone()),
        notes: None,
        error_message: String::new(),
        temp_unschedulable_reason: String::new(),
    };
    let sealed = crypto::seal(&store.1, &id, &fields)?;
    let tag = crypto::tag(
        &store.1,
        b"credentials",
        &serde_json::to_vec(&fields.credentials).map_err(|_| Error::Storage)?,
    );
    sqlx::query("INSERT INTO upstream_accounts(id,name,platform,account_type,parent_account_id,quota_dimension,proxy_id) VALUES(?,?,'openai','oauth',?,'spark',?)")
        .bind(&id).bind(&name).bind(parent_id).bind(parent["proxy_id"].as_str()).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,auto_pause,subscription_tier) VALUES(?1,?2,?3,?1,0,?4,?5,10000,0,?6)")
        .bind(&id).bind(sealed).bind(tag).bind(cap).bind(priority).bind(parent["subscription_tier"].as_str()).execute(&mut *tx).await?;
    record_change(&mut tx, &id).await?;
    if !groups.is_empty() {
        let group_json = json!(groups).to_string();
        sqlx::query("INSERT INTO upstream_account_groups(account_id,group_id,priority) SELECT ?,value,key+1 FROM json_each(?)")
            .bind(&id).bind(&group_json).execute(&mut *tx).await?;
        sqlx::query("INSERT INTO account_scheduler_events(event_type,account_id,payload) VALUES('account_groups_changed',?,?)")
            .bind(&id).bind(json!({"group_ids":groups}).to_string()).execute(&mut *tx).await?;
    }
    let mut result = list::detail(&mut tx, &store, &id).await?;
    let obj = result.as_object_mut().ok_or(Error::Storage)?;
    obj.retain(|k, _| !k.starts_with("parent_") || k == "parent_account_id");
    for key in ["current_concurrency", "groups", "proxy"] {
        obj.remove(key);
    }
    if groups.is_empty() {
        obj.remove("group_ids");
    }
    result["extra"] = Value::Object(extra);
    result["anti_degradation"] = json!(true);
    result["protection_scope"] = json!("generic_v1");
    result["protection_mode"] = json!("generic");
    result["protection_policy_version"] = json!(0);
    result["session_window_start"] = Value::Null;
    result["session_window_end"] = Value::Null;
    result["session_window_status"] = json!("");
    tx.commit().await?;
    Ok(proxies::success(result))
}
pub(super) const MODEL_FIELDS: [&str; 3] = [
    "model_mapping",
    "compact_model_mapping",
    "model_reasoning_efforts",
];
