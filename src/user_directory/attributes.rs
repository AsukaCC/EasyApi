use super::{Error, ListParams, Result, Store, success};
use axum::{
    Json,
    extract::{RawQuery, State, rejection::JsonRejection},
    http::HeaderMap,
    response::Response,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Row, SqliteConnection};
use std::collections::BTreeMap;
pub(super) mod manage;
mod pattern;
pub(super) mod values;

pub(super) async fn require_source(db: &mut SqliteConnection) -> Result<()> {
    let valid: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM installation i LEFT JOIN legacy_usage_manifest h USING(singleton) LEFT JOIN legacy_attribute_manifest a USING(singleton) WHERE i.singleton=1 AND ((i.native_dispatch=1 AND h.source_id IS NULL AND a.source_id IS NULL) OR (i.native_dispatch=0 AND h.source_id=a.source_id)))").fetch_one(db).await?;
    if valid { Ok(()) } else { Err(Error::Data) }
}

// PostgreSQL wraps the input in '%' before interpreting LIKE wildcards and escapes.
pub(crate) fn ilike_pattern(value: &str) -> String {
    let mut pattern = String::from(r"(?is)\A");
    let mut chars = "%"
        .chars()
        .chain(value.chars())
        .chain("%".chars())
        .peekable();
    while let Some(c) = chars.next() {
        match c {
            '%' => {
                pattern.push_str(".*");
                while chars.next_if_eq(&'%').is_some() {}
            }
            '_' => pattern.push('.'),
            c => {
                let c = if c == '\\' {
                    chars.next().unwrap_or('\\')
                } else {
                    c
                };
                pattern.push_str(&regex::escape(&c.to_string()));
            }
        }
    }
    pattern.push_str(r"\z");
    pattern
}

fn stamp(us: i64) -> Result<String> {
    chrono::DateTime::from_timestamp_micros(us)
        .map(|t| t.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
        .ok_or(Error::Data)
}

fn json_field(s: Option<String>) -> Result<Value> {
    s.map(|v| serde_json::from_str(&v).map_err(|_| Error::Data))
        .transpose()
        .map(|v| v.unwrap_or(Value::Null))
}

pub(super) async fn definitions(
    State(store): State<Store>,
    RawQuery(raw): RawQuery,
    h: HeaderMap,
) -> Result<Response> {
    let claims = store.admin_claims(&h)?;
    let mut tx = store.0.begin().await?;
    Store::admin_on(&mut tx, &claims).await?;
    require_source(&mut tx).await?;
    let enabled = ListParams::parse(raw.as_deref().unwrap_or("")).raw("enabled") == "true";
    let mut out = Vec::new();
    for r in sqlx::query("SELECT * FROM user_attribute_definitions WHERE deleted_us IS NULL AND (NOT ? OR enabled=1) ORDER BY display_order,id").bind(enabled).fetch_all(&mut *tx).await? {
        out.push(definition(&r)?);
    }
    tx.commit().await?;
    Ok(success(json!(out)))
}

fn definition(r: &sqlx::sqlite::SqliteRow) -> Result<Value> {
    let raw = json_field(r.try_get("options")?)?;
    let mut options = Vec::new();
    for option in raw.as_array().into_iter().flatten() {
        options.push(json!({"label": option["label"].as_str().unwrap_or_default(), "value": option["value"].as_str().unwrap_or_default()}));
    }
    let raw = json_field(r.try_get("validation")?)?;
    let mut validation = serde_json::Map::new();
    for k in ["min_length", "max_length", "min", "max"] {
        if let Some(v) = raw[k].as_i64() {
            validation.insert(k.into(), json!(v));
        }
    }
    for k in ["pattern", "message"] {
        if let Some(v) = raw[k].as_str() {
            validation.insert(k.into(), json!(v));
        }
    }
    let mut item = json!({"options":options,"validation":validation,"display_order":r.try_get::<i64,_>("display_order")?,"created_at":stamp(r.try_get("created_us")?)?,"updated_at":stamp(r.try_get("updated_us")?)?});
    for k in ["id", "key", "name", "type", "description", "placeholder"] {
        item[k] = json!(r.try_get::<Option<String>, _>(k)?.unwrap_or_default());
    }
    for k in ["enabled", "required"] {
        item[k] = json!(r.try_get::<bool, _>(k)?);
    }
    Ok(item)
}

#[derive(Deserialize)]
pub(super) struct Batch {
    user_ids: Vec<String>,
}

pub(super) async fn batch(
    State(store): State<Store>,
    h: HeaderMap,
    body: std::result::Result<Json<Batch>, JsonRejection>,
) -> Result<Response> {
    let claims = store.admin_claims(&h)?;
    let mut tx = store.0.begin().await?;
    Store::admin_on(&mut tx, &claims).await?;
    let ids = body.map_err(|_| Error::BadUpdate)?.0.user_ids;
    require_source(&mut tx).await?;
    let rows: Vec<(String,String,Option<String>)> = sqlx::query_as("SELECT user_id,attribute_id,value FROM user_attribute_values WHERE user_id IN (SELECT value FROM json_each(?) WHERE value<>'')").bind(json!(ids).to_string()).fetch_all(&mut *tx).await?;
    let mut attributes = BTreeMap::new();
    for (user, id, value) in rows {
        attributes
            .entry(user)
            .or_insert_with(BTreeMap::new)
            .insert(id, value.unwrap_or_default());
    }
    tx.commit().await?;
    Ok(success(json!({"attributes":attributes})))
}
