use super::{Query, repo};
use crate::{
    Store,
    auth::scoped::{AdminCredential, ScopedPermission},
    usage_history::{
        Error, Result, batch_keys,
        filters::{Params, dashboard_dates, dashboard_range, midnight},
        ok,
    },
    user_directory::snapshot::{self, Snapshots},
};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{RawQuery, State, rejection::JsonRejection},
    response::Response,
    routing::{get, post},
};
use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use futures_util::TryStreamExt;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::{cmp::Reverse, collections::BTreeMap, time::Instant};

pub(super) fn routes() -> Router<(Store, Tz)> {
    let trends = Snapshots::default();
    let batches = Snapshots::default();
    Router::new()
        .route(
            "/api/v1/admin/dashboard/api-keys-trend",
            get(move |s, a, q| trend(s, a, q, trends.clone())),
        )
        .route(
            "/api/v1/admin/dashboard/api-keys-usage",
            post(move |s, a, b| batch(s, a, b, batches.clone())),
        )
}

fn save(cache: &Snapshots, key: [u8; 32], data: Value) -> Result<Response> {
    let bytes = Bytes::from(
        serde_json::to_vec(&json!({"code":0,"message":"success","data":data}))
            .map_err(|_| Error::Storage)?,
    );
    cache.insert(key, bytes.clone(), Instant::now());
    Ok(snapshot::response(bytes, "miss"))
}

struct Trend<'a> {
    start: i64,
    end: i64,
    gran: &'a str,
    role: &'static str,
    limit: i64,
}

impl Trend<'_> {
    async fn points(
        &self,
        db: &mut SqliteConnection,
        archive: bool,
        site: Tz,
    ) -> Result<Vec<Value>> {
        let role = match self.role {
            "regular" => {
                " AND EXISTS(SELECT 1 FROM users u WHERE u.id=m.user_id AND u.role<>'admin')"
            }
            "admin" => " AND EXISTS(SELECT 1 FROM users u WHERE u.id=m.user_id AND u.role='admin')",
            _ => "",
        };
        let tokens = "m.input_tokens+m.output_tokens+m.cache_create+m.cache_read";
        let where_time = "m.measured_us>=?1 AND m.measured_us<?2 AND m.archived<=?4";
        let sql = format!("WITH top_keys AS (
            SELECT m.key_id FROM personal_usage_history m WHERE {where_time}{role} GROUP BY m.key_id
            ORDER BY sum({tokens}) DESC,m.key_id LIMIT ?3)
            SELECT m.key_id,coalesce(k.name,''),m.measured_us,{tokens}
            FROM top_keys t JOIN personal_usage_history m ON m.key_id=t.key_id LEFT JOIN personal_keys k ON k.id=m.key_id
            WHERE {where_time}{role}");
        let mut rows = sqlx::query_as::<_, (String, String, i64, i64)>(&sql)
            .bind(self.start)
            .bind(self.end)
            .bind(self.limit)
            .bind(archive)
            .fetch(db);
        let format = match self.gran {
            "hour" => "%Y-%m-%d %H:00",
            "week" => "%G-%V",
            "month" => "%Y-%m",
            _ => "%Y-%m-%d",
        };
        let mut buckets: BTreeMap<(String, String), (String, i64, i64)> = BTreeMap::new();
        while let Some((id, name, us, tokens)) = rows.try_next().await? {
            // Upstream TO_CHAR uses the PostgreSQL session timezone, independently of the range timezone.
            let date = DateTime::from_timestamp_micros(us)
                .ok_or(Error::Storage)?
                .with_timezone(&site)
                .format(format)
                .to_string();
            let (_, requests, total) = buckets.entry((date, id)).or_insert((name, 0, 0));
            *requests += 1;
            *total = total.checked_add(tokens).ok_or(Error::Storage)?;
        }
        let mut rows: Vec<_> = buckets
            .into_iter()
            .map(|((date, id), (name, requests, tokens))| {
                (date, Reverse(tokens), id, name, requests)
            })
            .collect();
        rows.sort_unstable();
        Ok(rows
            .into_iter()
            .map(|(date, Reverse(tokens), id, name, requests)| {
                json!({
                    "date": date,
                    "api_key_id": id,
                    "key_name": name,
                    "requests": requests,
                    "tokens": tokens
                })
            })
            .collect())
    }
}

async fn trend(
    State((s, site)): State<(Store, Tz)>,
    actor: AdminCredential,
    RawQuery(raw): RawQuery,
    cache: Snapshots,
) -> Result<Response> {
    let mut tx = s.0.begin().await?;
    actor
        .actor_on(&mut tx, ScopedPermission::DashboardRead)
        .await?;
    let p = Params::parse(raw.as_deref().unwrap_or(""));
    let zone = p.raw("timezone").parse().unwrap_or(site);
    let (start, end) = dashboard_range(&p, zone);
    let trend = Trend {
        start,
        end,
        gran: p.get("granularity").unwrap_or("day"),
        role: Query::role(&p, false)?,
        limit: p.raw("limit").parse().ok().filter(|n| *n > 0).unwrap_or(5),
    };
    let archive = repo::source(&mut tx).await?;
    let key = snapshot::key(
        start,
        &[
            end.to_string(),
            zone.to_string(),
            trend.role.into(),
            trend.gran.into(),
            trend.limit.to_string(),
        ],
    );
    if let Some(bytes) = cache.get(key, Instant::now()) {
        tx.commit().await?;
        return Ok(snapshot::response(bytes, "hit"));
    }
    let points = trend
        .points(&mut tx, archive, site)
        .await
        .map_err(|_| Error::Http(500, "", "Failed to get API key usage trend"))?;
    tx.commit().await?;
    let mut data = dashboard_dates(start, end, zone)?;
    data["trend"] = json!(points);
    data["granularity"] = json!(trend.gran);
    save(&cache, key, data)
}

#[derive(Deserialize)]
struct Batch {
    api_key_ids: Option<Vec<Option<String>>>,
}

async fn batch(
    State((s, zone)): State<(Store, Tz)>,
    actor: AdminCredential,
    body: std::result::Result<Json<Batch>, JsonRejection>,
    cache: Snapshots,
) -> Result<Response> {
    let mut tx = s.0.begin().await?;
    actor
        .actor_on(&mut tx, ScopedPermission::DashboardRead)
        .await?;
    let Json(batch) =
        body.map_err(|_| Error::Http(400, "", "Invalid request: invalid JSON body"))?;
    let ids = batch.api_key_ids.ok_or(Error::Http(
        400, "",
        "Invalid request: Key: 'BatchAPIKeysUsageRequest.APIKeyIDs' Error:Field validation for 'APIKeyIDs' failed on the 'required' tag",
    ))?;
    let mut ids: Vec<_> = ids
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .collect();
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() {
        return Ok(ok(json!({"stats":{}})));
    }
    let failed = || Error::Http(500, "", "Failed to get API key usage stats");
    if ids.iter().any(|s| crate::store::storage_uuid(s).is_none()) {
        return Err(failed());
    }
    let archive = repo::source(&mut tx).await?;
    let now: DateTime<Utc> = std::time::SystemTime::now().into();
    let key = snapshot::key(midnight(now.with_timezone(&zone).date_naive(), zone), &ids);
    if let Some(bytes) = cache.get(key, Instant::now()) {
        tx.commit().await?;
        return Ok(snapshot::response(bytes, "hit"));
    }
    // The source initializes results with original ID strings; canonical database IDs only
    // fill exactly matching map keys. Archived or absent keys can therefore have zero rows.
    let stats = batch_keys::totals(&mut tx, None, ids, 0, zone, archive, now)
        .await
        .map_err(|_| failed())?;
    tx.commit().await?;
    save(&cache, key, json!({"stats":stats}))
}
