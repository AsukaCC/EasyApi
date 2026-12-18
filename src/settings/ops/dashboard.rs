macro_rules! scoped {
    ($file:literal) => {
        concat!(
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/src/settings/ops/request_mode.sql"
            )),
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/src/settings/ops/request_scope.sql"
            )),
            include_str!($file)
        )
    };
}

mod charts;
mod filter;
use crate::auth::scoped::ScopedPermission::OpsRead;
pub(super) use filter::{time_range, time_range_default};
mod overview;
mod snapshot;
#[cfg(test)]
mod tests;
mod token_stats;
use super::{Store, authorize};
use crate::user_directory::snapshot::Snapshots;
use crate::{
    auth::{Error, scoped::AdminCredential},
    settings::{cooldown::bad, ok},
};
use axum::{
    Extension, Json, Router,
    extract::{RawQuery, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{DateTime, Utc};
use filter::Filter;
use serde_json::json;

#[derive(Clone, Copy, PartialEq)]
enum Chart {
    Overview,
    Snapshot,
    Throughput,
    Errors,
    Distribution,
    Latency,
}

pub(super) fn routes() -> Router<Store> {
    let mut router = Router::new();
    for (path, chart) in [
        ("/api/v1/admin/ops/dashboard/overview", Chart::Overview),
        ("/api/v1/admin/ops/dashboard/snapshot-v2", Chart::Snapshot),
        (
            "/api/v1/admin/ops/dashboard/throughput-trend",
            Chart::Throughput,
        ),
        ("/api/v1/admin/ops/dashboard/error-trend", Chart::Errors),
        (
            "/api/v1/admin/ops/dashboard/error-distribution",
            Chart::Distribution,
        ),
        (
            "/api/v1/admin/ops/dashboard/latency-histogram",
            Chart::Latency,
        ),
    ] {
        router = router.route(path, get(read).layer(Extension(chart)));
    }
    router
        .route(
            "/api/v1/admin/ops/dashboard/openai-token-stats",
            get(token_stats::read),
        )
        .layer(Extension(Snapshots::default()))
}

async fn read(
    Extension(chart): Extension<Chart>,
    Extension(cache): Extension<Snapshots>,
    headers: HeaderMap,
    State(store): State<Store>,
    credential: AdminCredential,
    RawQuery(raw): RawQuery,
) -> Result<Response, Error> {
    let mut tx = store.0.begin().await?;
    if let Err(resp) = authorize(&store, &credential, &mut tx, OpsRead, false).await? {
        return Ok(resp);
    }
    let now = DateTime::<Utc>::from(std::time::SystemTime::now());
    let filter = match Filter::parse(raw.as_deref().unwrap_or(""), now) {
        Ok(filter) => filter,
        Err(message) => return Ok(bad(message)),
    };
    charts::require_source(&mut tx, chart != Chart::Latency).await?;
    let data = match chart {
        Chart::Snapshot | Chart::Overview => {
            let mode = overview::requested_mode(raw.as_deref().unwrap_or(""));
            let key = (chart == Chart::Snapshot).then(|| snapshot::key(&filter, mode));
            if let Some(key) = key
                && let Some(hit) = snapshot::hit(&cache, key, &headers)?
            {
                tx.commit().await?;
                return Ok(hit);
            }
            let Some(overview) = overview::read(&mut tx, &store, &filter, mode, now).await? else {
                return Ok((
                    StatusCode::CONFLICT,
                    Json(json!({"code":409,"reason":"OPS_PREAGG_NOT_READY",
                    "message":"Pre-aggregated ops metrics are not populated yet"})),
                )
                    .into_response());
            };
            if let Some(key) = key {
                let throughput = charts::throughput(&mut tx, &filter).await?;
                let errors = charts::errors(&mut tx, &filter).await?;
                tx.commit().await?;
                let generated = DateTime::<Utc>::from(std::time::SystemTime::now())
                    .to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
                return snapshot::save(
                    &cache,
                    key,
                    json!({"generated_at":generated,"overview":overview,"throughput_trend":throughput,"error_trend":errors}),
                );
            }
            overview
        }
        Chart::Throughput => charts::throughput(&mut tx, &filter).await?,
        Chart::Errors => charts::errors(&mut tx, &filter).await?,
        Chart::Distribution => charts::distribution(&mut tx, &filter).await?,
        Chart::Latency => charts::latency(&mut tx, &filter).await?,
    };
    tx.commit().await?;
    Ok(ok(data).into_response())
}
