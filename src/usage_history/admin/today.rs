use super::{
    repo::source,
    stats::{Bucket, Measures},
};
use crate::{
    Store, accounts,
    usage_history::{Error, Result, midnight, ok, repo::table},
    user_directory::snapshot::{self, Snapshots},
};
use axum::{
    Router,
    body::Bytes,
    extract::{Path, State, rejection::BytesRejection},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use futures_util::TryStreamExt;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;
use std::{
    collections::BTreeMap,
    time::{Instant, SystemTime},
};

pub(super) fn routes() -> Router<(Store, Tz)> {
    let cache = Snapshots::default();
    Router::new()
        .route("/api/v1/admin/accounts/{id}/today-stats", get(single))
        .route(
            "/api/v1/admin/accounts/today-stats/batch",
            post(move |s, h, b| batch(s, h, b, cache.clone())),
        )
}
fn start(zone: Tz) -> i64 {
    midnight(
        DateTime::<Utc>::from(SystemTime::now())
            .with_timezone(&zone)
            .date_naive(),
        zone,
    )
}

#[derive(sqlx::FromRow)]
struct Receipt {
    id: String,
    #[sqlx(flatten)]
    amounts: Measures,
}
pub(super) async fn totals(
    db: &mut SqliteConnection,
    ids: &[String],
    start: i64,
    archive: bool,
) -> Result<BTreeMap<String, Value>> {
    let mut sums: BTreeMap<_, _> = ids
        .iter()
        .map(|id| (id.clone(), Bucket::default()))
        .collect();
    for archive in super::repo::sources(archive) {
        let sql = format!(
            "SELECT i.value AS id,m.input_tokens,m.output_tokens,m.cache_create,m.cache_read,m.base_cost,m.actual_cost,{} {} WHERE m.measured_us>=?",
            Measures::price_sql(archive),
            receipts_from(archive)
        );
        let mut rows = sqlx::query_as::<_, Receipt>(&sql)
            .bind(json!(ids).to_string())
            .bind(start)
            .fetch(&mut *db);
        while let Some(row) = rows.try_next().await? {
            let (base, paid) = row.amounts.usage_costs(archive)?;
            let cost = row.amounts.account_cost(base, archive)?;
            sums.get_mut(&row.id)
                .ok_or(Error::Storage)?
                .add(&row.amounts, (base, paid, cost))?;
        }
    }
    Ok(sums
        .into_iter()
        .map(|(id, sum)| (id, sum.window()))
        .collect())
}

// The Grok scheduler uses the same account attribution and token buckets as
// the usage cell. No price decoding is needed for this rolling token count.
pub(crate) async fn account_window_tokens(
    pool: &sqlx::SqlitePool,
    ids: &[String],
    since_us: i64,
) -> Option<BTreeMap<String, i64>> {
    let mut tx = pool.begin().await.ok()?;
    let archive = source(&mut tx).await.ok()?;
    let ids_json = json!(ids).to_string();
    let mut totals = BTreeMap::<String, i64>::new();
    for archived in super::repo::sources(archive) {
        let sql = format!(
            "SELECT i.value, coalesce(SUM(m.input_tokens + m.output_tokens + m.cache_create + m.cache_read),0) {}
             WHERE m.measured_us>=? GROUP BY i.value", receipts_from(archived));
        let rows = sqlx::query_as::<_, (String, i64)>(&sql)
            .bind(&ids_json)
            .bind(since_us)
            .fetch_all(&mut *tx)
            .await
            .ok()?;
        for (id, tokens) in rows {
            let count = totals.entry(id).or_default();
            *count = count.checked_add(tokens)?;
        }
    }
    tx.commit().await.ok()?;
    Some(totals)
}

pub(super) fn receipts_from(archive: bool) -> String {
    let (mapping, account) = if archive {
        (
            "LEFT JOIN account_import_origins b ON b.account_id=i.value",
            "m.doc->>'account_id'=CASE WHEN b.source_id=(SELECT source_id FROM legacy_usage_manifest WHERE singleton=1) THEN b.source_account_id WHEN b.account_id IS NULL AND NOT EXISTS(SELECT 1 FROM upstream_accounts WHERE id=i.value) THEN i.value END",
        )
    } else {
        ("", "m.account_id=i.value")
    };
    format!(
        "FROM json_each(?) i {mapping} JOIN {} m ON {account}",
        table(archive)
    )
}
async fn single(
    State((store, zone)): State<(Store, Tz)>,
    Path(raw): Path<String>,
    headers: HeaderMap,
) -> Result<Response> {
    let claims = store.admin_claims(&headers)?;
    let mut tx = store.0.begin().await?;
    Store::admin_on(&mut tx, &claims).await?;
    let id = accounts::account_id(&raw).map_err(|_| Error::Http(400, "", "Invalid account ID"))?;
    let archive = source(&mut tx).await?;
    let mut values = totals(&mut tx, std::slice::from_ref(&id), start(zone), archive).await?;
    tx.commit().await?;
    Ok(ok(values.remove(&id).ok_or(Error::Storage)?))
}

#[derive(Deserialize)]
struct Batch {
    account_ids: Vec<Option<String>>,
}
async fn batch(
    State((store, zone)): State<(Store, Tz)>,
    headers: HeaderMap,
    body: std::result::Result<Bytes, BytesRejection>,
    cache: Snapshots,
) -> Result<Response> {
    let claims = store.admin_claims(&headers)?;
    let mut tx = store.0.begin().await?;
    Store::admin_on(&mut tx, &claims).await?;
    let body = body.map_err(|err| Error::Http(err.status().as_u16(), "", "Invalid request"))?;
    let input: Batch =
        serde_json::from_slice(&body).map_err(|_| Error::Http(400, "", "Invalid request"))?;
    let mut ids: Vec<_> = input
        .account_ids
        .into_iter()
        .flatten()
        .filter(|id| !id.is_empty())
        .collect();
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() {
        return Ok(ok(json!({"stats":{}})));
    }
    let archive = source(&mut tx).await?;
    let today = start(zone);
    let key = snapshot::key(today, &ids);
    let (bytes, hit) = if let Some(bytes) = cache.get(key, Instant::now()) {
        (bytes, true)
    } else {
        let payload = json!({"stats":totals(&mut tx,&ids,today,archive).await?});
        let bytes = Bytes::from(serde_json::to_vec(&payload).map_err(|_| Error::Storage)?);
        cache.insert(key, bytes.clone(), Instant::now());
        (bytes, false)
    };
    tx.commit().await?;
    let tag = format!("\"{:x}\"", Sha256::digest(&bytes));
    let matched = hit
        && headers
            .get(header::IF_NONE_MATCH)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|s| {
                s.split(',')
                    .map(str::trim)
                    .any(|v| v == "*" || v.strip_prefix("W/").unwrap_or(v) == tag)
            });
    let mut response = if matched {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        let data = serde_json::from_slice(&bytes).map_err(|_| Error::Storage)?;
        let mut res = ok(data);
        res.headers_mut().insert(
            "x-snapshot-cache",
            if hit { "hit" } else { "miss" }.parse().unwrap(),
        );
        res
    };
    response
        .headers_mut()
        .insert(header::ETAG, tag.parse().map_err(|_| Error::Storage)?);
    response
        .headers_mut()
        .insert(header::VARY, "If-None-Match".parse().unwrap());
    Ok(response)
}
