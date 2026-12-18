use super::{
    Error, Result,
    filters::{midnight, wall},
    ok, repo,
};
use crate::{Store, groups::point_number};
use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
    http::HeaderMap,
    response::Response,
};
use chrono::{DateTime, Days, Utc};
use chrono_tz::Tz;
use futures_util::TryStreamExt;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::collections::BTreeMap;

#[derive(Deserialize)]
pub(super) struct Batch {
    api_key_ids: Option<Vec<Option<String>>>,
    days: Option<i64>,
}

pub(super) async fn read(
    State((store, zone)): State<(Store, Tz)>,
    headers: HeaderMap,
    body: ResultBody,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    let owner = store.panel_owner_on(&mut tx, &headers).await?;
    let Json(batch) =
        body.map_err(|_| Error::Http(400, "", "Invalid request: invalid JSON body"))?;
    let ids=batch.api_key_ids.ok_or(Error::Http(400,"","Invalid request: Key: 'BatchAPIKeysUsageRequest.APIKeyIDs' Error:Field validation for 'APIKeyIDs' failed on the 'required' tag"))?;
    if ids.is_empty() {
        return Ok(ok(json!({"stats":{}})));
    }
    if ids.len() > 100 {
        return Err(Error::Http(
            400,
            "",
            "Too many API key IDs (maximum 100 allowed)",
        ));
    }
    let days = batch.days.unwrap_or(0);
    if !(0..=90).contains(&days) {
        return Err(Error::Http(400, "", "Invalid days, allowed range is 1-90"));
    }
    let ids = ids
        .iter()
        .map(|id| {
            id.as_deref()
                .and_then(crate::store::storage_uuid)
                .ok_or(Error::Http(500, "", "Internal server error"))
        })
        .collect::<Result<Vec<_>>>()?;
    let owned: Vec<String> = sqlx::query_scalar("SELECT id FROM personal_keys WHERE user_id=? AND deleted_at IS NULL AND id IN (SELECT value FROM json_each(?))")
        .bind(&owner).bind(json!(ids).to_string()).fetch_all(&mut *tx).await?;
    if owned.is_empty() {
        return Ok(ok(json!({"stats":{}})));
    }
    let archive = repo::archived(&mut tx).await?;
    let stats = totals(
        &mut tx,
        Some(&owner),
        owned,
        days,
        zone,
        archive,
        std::time::SystemTime::now().into(),
    )
    .await?;
    tx.commit().await?;
    Ok(ok(json!({"stats":stats})))
}
type ResultBody = std::result::Result<Json<Batch>, JsonRejection>;

#[derive(Default)]
struct Usage {
    requests: i64,
    tokens: i64,
    total: i128,
    today: i128,
}

pub(super) async fn totals(
    db: &mut SqliteConnection,
    owner: Option<&str>,
    ids: Vec<String>,
    days: i64,
    zone: Tz,
    archive: bool,
    now: DateTime<Utc>,
) -> Result<Value> {
    let local = now.with_timezone(&zone).naive_local();
    let today = midnight(local.date(), zone);
    let start = if days == 0 {
        wall(local - Days::new(30), zone)
    } else {
        midnight(local.date() - Days::new((days - 1) as u64), zone)
    };
    let mut query = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
        "SELECT key_id,measured_us,actual_cost,input_tokens,output_tokens,cache_create,cache_read,archived FROM personal_usage_history WHERE archived<=",
    );
    query.push_bind(archive);
    if let Some(owner) = owner {
        query.push(" AND user_id=").push_bind(owner);
    }
    query
        .push(" AND key_id IN (SELECT value FROM json_each(")
        .push_bind(json!(ids).to_string())
        .push(")) AND measured_us>=")
        .push_bind(start.min(today));
    let mut rows = query
        .build_query_as::<(String, i64, String, i64, i64, i64, i64, bool)>()
        .fetch(db);
    let mut stats: BTreeMap<_, _> = ids.into_iter().map(|id| (id, Usage::default())).collect();
    while let Some((id, ts, raw, i, o, c, r, archive)) = rows.try_next().await? {
        let cost = repo::cost_e10(&raw, archive)?;
        let s = stats.get_mut(&id).ok_or(Error::Storage)?;
        if ts >= today {
            s.today = s.today.checked_add(cost).ok_or(Error::Storage)?;
        }
        if (start..now.timestamp_micros()).contains(&ts) {
            s.total = s.total.checked_add(cost).ok_or(Error::Storage)?;
            s.requests += 1;
            s.tokens = [i, o, c, r]
                .into_iter()
                .try_fold(s.tokens, i64::checked_add)
                .ok_or(Error::Storage)?;
        }
    }
    Ok(Value::Object(stats.into_iter().map(|(id,s)|{
        let row=json!({"api_key_id":id,"total_requests":s.requests,"total_tokens":s.tokens,"total_actual_cost":point_number(s.total,10),"today_actual_cost":point_number(s.today,10)});
        (id,row)
    }).collect()))
}
