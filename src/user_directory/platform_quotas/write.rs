use super::{Error, Result, Store, check_source, check_user, read, success, user_id};
use crate::auth::scoped::{AdminCredential, ScopedPermission};
use axum::{
    Json,
    extract::{Path, State, rejection::JsonRejection},
    response::Response,
};
use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use serde_json::{Number, Value, json};
use sqlx::{Sqlite, Transaction};
use std::collections::BTreeSet;

type Body = std::result::Result<Json<Value>, JsonRejection>;
#[derive(sqlx::FromRow)]
struct PriorLimit {
    platform: String,
    daily_limit_usd: Option<String>,
    weekly_limit_usd: Option<String>,
    monthly_limit_usd: Option<String>,
}
pub(crate) const PLATFORMS: &[&str] = &["openai"];

fn platform(body: &Value) -> Result<&str> {
    let p = body["platform"].as_str().unwrap_or("");
    if !PLATFORMS.contains(&p) {
        return Err(Error::QuotaInput(format!("invalid platform: {p}")));
    }
    Ok(p)
}

fn numeric(value: &Value) -> Result<Option<f64>> {
    let n = match value {
        Value::Null => return Ok(None),
        Value::String(s) if s.trim().is_empty() => return Ok(None),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        Value::Number(n) => n.as_f64(),
        _ => None,
    };
    n.filter(|n| n.is_finite())
        .map(Some)
        .ok_or_else(|| Error::QuotaInput("invalid numeric limit value".into()))
}

fn limit(row: &Value, window: &str) -> Result<Option<String>> {
    let name = format!("{window}_limit_points");
    let legacy = format!("{window}_limit_usd");
    let points = row.get(&name).map(numeric).transpose()?;
    let usd = row.get(&legacy).map(numeric).transpose()?;
    if points.is_some() && usd.is_some() && points != usd {
        return Err(Error::QuotaInput(format!(
            "{name} conflicts with legacy field {legacy}"
        )));
    }
    let Some(n) = points.or(usd).flatten() else {
        return Ok(None);
    };
    if n < 0.0 {
        return Err(Error::QuotaInput(format!("{name} must be >= 0")));
    }
    // Go binds optional limits through float64, then PostgreSQL rounds to NUMERIC(20,10).
    let wire = Number::from_f64(n).ok_or(Error::BatchWrite)?;
    let units = crate::decimal::Decimal::magnitude(&wire)
        .and_then(|v| v.units(10))
        .filter(|n| *n < 10_i128.pow(20))
        .ok_or(Error::BatchWrite)?;
    Ok(Some(crate::groups::point_number(units, 10).to_string()))
}

async fn begin(
    store: &Store,
    credential: &AdminCredential,
    raw: &str,
) -> Result<(Transaction<'static, Sqlite>, String, String)> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let actor = credential
        .actor_on(&mut tx, ScopedPermission::UserQuotasWrite)
        .await?;
    if !crate::admin_compliance::accepted_on(&mut tx, &actor).await? {
        return Err(Error::Compliance);
    }
    let id = user_id(raw)?;
    check_user(&mut tx, &id).await?;
    check_source(&mut tx).await?;
    Ok((tx, id, actor))
}

pub(crate) async fn replace(
    State(store): State<Store>,
    Path(raw): Path<String>,
    credential: AdminCredential,
    body: Body,
    zone: Tz,
) -> Result<Response> {
    let (mut tx, id, actor) = begin(&store, &credential, &raw).await?;
    let Json(body) = body.map_err(|_| Error::BadUpdate)?;
    let rows = body["quotas"].as_array().ok_or(Error::BadUpdate)?;
    if rows.len() > PLATFORMS.len() {
        return Err(Error::QuotaInput(format!(
            "quotas length must be <= {}",
            PLATFORMS.len()
        )));
    }
    let mut keep = BTreeSet::new();
    let mut changes = Vec::new();
    let now = DateTime::<Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    let before = sqlx::query_as::<_,PriorLimit>(
        "SELECT platform,daily_limit_usd,weekly_limit_usd,monthly_limit_usd FROM user_platform_quotas WHERE user_id=? AND deleted_at IS NULL"
    ).bind(&id).fetch_all(&mut *tx).await?;
    for row in rows {
        let p = platform(row)?;
        if !keep.insert(p) {
            return Err(Error::QuotaInput(format!("duplicate platform: {p}")));
        }
        let daily = limit(row, "daily")?;
        let weekly = limit(row, "weekly")?;
        let monthly = limit(row, "monthly")?;
        sqlx::query("INSERT INTO user_platform_quotas(id,user_id,platform,daily_limit_usd,weekly_limit_usd,monthly_limit_usd,
              daily_usage_usd,weekly_usage_usd,monthly_usage_usd,created_at,updated_at)
            VALUES(?,?,?,?,?,?,'0','0','0',?,?)
            ON CONFLICT(user_id,platform) WHERE deleted_at IS NULL DO UPDATE SET daily_limit_usd=excluded.daily_limit_usd,
            weekly_limit_usd=excluded.weekly_limit_usd,monthly_limit_usd=excluded.monthly_limit_usd,updated_at=excluded.updated_at")
            .bind(uuid::Uuid::now_v7().to_string()).bind(&id).bind(p).bind(&daily).bind(&weekly).bind(&monthly).bind(now).bind(now).execute(&mut *tx).await?;
        let mut change = json!({"platform":p,"daily_limit_usd":daily,"weekly_limit_usd":weekly,"monthly_limit_usd":monthly});
        if let Some(prior) = before.iter().find(|prior| prior.platform == p) {
            change["before_daily_limit_usd"] = json!(prior.daily_limit_usd);
            change["before_weekly_limit_usd"] = json!(prior.weekly_limit_usd);
            change["before_monthly_limit_usd"] = json!(prior.monthly_limit_usd);
        }
        changes.push(change);
    }
    for prior in before {
        if !keep.contains(prior.platform.as_str()) {
            sqlx::query("UPDATE user_platform_quotas SET deleted_at=?,updated_at=? WHERE user_id=? AND platform=? AND deleted_at IS NULL")
                .bind(now).bind(now).bind(&id).bind(&prior.platform).execute(&mut *tx).await?;
            changes.push(json!({"platform":prior.platform,"removed":true,"before_daily_limit_usd":prior.daily_limit_usd,"before_weekly_limit_usd":prior.weekly_limit_usd,"before_monthly_limit_usd":prior.monthly_limit_usd}));
        }
    }
    let value = read(&mut tx, &id, zone, true).await?;
    tx.commit().await?;
    eprintln!(
        "{}",
        json!({"event":"admin.quota_updated","actor_admin_id":actor,"target_user_id":id,"changes":changes,"platform_count":keep.len(),"before_snapshot_available":true})
    );
    Ok(success(value))
}

pub(crate) async fn reset(
    State(store): State<Store>,
    Path(raw): Path<String>,
    credential: AdminCredential,
    body: Body,
    zone: Tz,
) -> Result<Response> {
    let (mut tx, id, actor) = begin(&store, &credential, &raw).await?;
    let Json(body) = body.map_err(|_| Error::BadUpdate)?;
    let platform = platform(&body)?;
    let window = body["window"].as_str().unwrap_or("");
    let columns = match window {
        "daily" => "daily_usage_usd='0', daily_window_start=?1",
        "weekly" => "weekly_usage_usd='0', weekly_window_start=?1",
        "monthly" => "monthly_usage_usd='0', monthly_window_start=?1",
        _ => return Err(Error::QuotaInput(format!("invalid window: {window}"))),
    };
    let sql = format!(
        "UPDATE user_platform_quotas SET {columns},updated_at=?1 WHERE user_id=?2 AND platform=?3 AND deleted_at IS NULL"
    );
    let now = DateTime::<Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    if sqlx::query(&sql)
        .bind(now)
        .bind(&id)
        .bind(platform)
        .execute(&mut *tx)
        .await?
        .rows_affected()
        == 0
    {
        return Err(Error::QuotaNotFound);
    }
    let value = read(&mut tx, &id, zone, true).await?;
    tx.commit().await?;
    eprintln!(
        "{}",
        json!({"event":"admin.quota_window_reset","actor_admin_id":actor,"target_user_id":id,"platform":platform,"window":window})
    );
    Ok(success(value))
}
