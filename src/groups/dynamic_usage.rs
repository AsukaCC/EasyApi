use super::dto::positive;
use super::{Error, Result, dto::Config, dto::Discount, fixed::number, rates::window_key, success};
use crate::{
    Store,
    auth::scoped::{AdminCredential, ScopedPermission},
    decimal::Decimal,
};
use axum::{
    extract::{Path, State},
    response::Response,
};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::time::SystemTime;

pub(super) async fn read(
    State(store): State<Store>,
    Path(id): Path<String>,
    credential: AdminCredential,
) -> axum::response::Result<Response> {
    let mut tx = store.0.begin().await.map_err(Error::from)?;
    credential
        .actor_on(&mut tx, ScopedPermission::FullAccess)
        .await?;
    let id = uuid::Uuid::parse_str(id.trim()).map_err(|_| Error::BadId)?;
    let rows = summaries(&mut tx, &id.to_string(), SystemTime::now().into()).await?;
    tx.commit().await.map_err(Error::from)?;
    Ok(success(json!(rows)))
}

async fn summaries(db: &mut SqliteConnection, id: &str, now: DateTime<Utc>) -> Result<Vec<Value>> {
    let (config,native):(String,bool)=sqlx::query_as("SELECT g.config,i.native_dispatch FROM managed_groups g CROSS JOIN installation i WHERE g.id=? AND g.deleted_at IS NULL")
        .bind(id).fetch_optional(db).await?.ok_or(Error::GroupNotFound)?;
    let config: Config = serde_json::from_str(&config)?;
    config
        .dynamic_rate_rules
        .iter()
        .map(|rule| {
            if !native && rule.levels.is_none() {
                return Err(Error::Data);
            }
            summary(rule, now)
        })
        .collect()
}

fn summary(rule: &Discount, now: DateTime<Utc>) -> Result<Value> {
    let window = rule.window();
    let status = match window {
        _ if rule.uses_daily_window() || rule.levels.as_ref().is_some_and(|v| !v.is_empty()) => {
            "legacy"
        }
        None => "invalid",
        Some((s, _)) if now < s => "not_started",
        Some((_, e)) if now < e => "active",
        _ => "expired",
    };
    let (start, end) = window
        .map(|(s, e)| (window_key(s), window_key(e)))
        .unwrap_or_default();
    let coefficient = [&rule.discount_coefficient, &rule.multiplier]
        .into_iter()
        .find(|v| positive(v))
        .cloned()
        .unwrap_or_else(|| 1.into());
    let quota = rule
        .personal_quota()
        .map(|n| {
            Decimal::magnitude(n)
                .and_then(|d| d.units(8))
                .ok_or(Error::Data)
        })
        .transpose()?
        .unwrap_or(0);
    let mut result = json!({"rule_id":rule.id,"rule_name":rule.name,"status":status,"start_at":start,"end_at":end,
        "discount_coefficient":coefficient,"personal_quota_amount":number(quota,8),"shared_quota_amount":0,
        "shared_used_amount":0,"shared_remaining_amount":null,"usage_scope":"per_user"});
    if !rule.model.is_empty() {
        result["model"] = json!(rule.model);
    }
    Ok(result)
}
