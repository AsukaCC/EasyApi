//! Statistics cards share a short-lived result across equivalent queries.
//! Manual refresh reads current data and leaves the shared result intact.
use super::query_cache::{QueryCache, filter_key};
use super::{Query, repo, stats};
use crate::{
    Store,
    auth::scoped::{AdminCredential, ScopedPermission},
    usage_history::{Error, Result, filters::Params, ok},
};
use axum::{
    Router,
    body::Bytes,
    extract::{RawQuery, State},
    http::HeaderValue,
    response::Response,
    routing::get,
};
use chrono_tz::Tz;
use std::{sync::Arc, time::Instant};

pub(super) fn routes() -> Router<(Store, Tz)> {
    let cache = Arc::new(QueryCache::default());
    let mut routes = Router::new();
    for (path, forced) in [
        ("/api/v1/admin/usage/stats", false),
        ("/api/v1/admin/accounts/admin-usage/stats", true),
    ] {
        let cache = cache.clone();
        routes = routes.route(
            path,
            get(move |s, p, h| read(s, p, h, forced, cache.clone())),
        );
    }
    routes
}

async fn read(
    State((store, zone)): State<(Store, Tz)>,
    RawQuery(raw): RawQuery,
    credential: AdminCredential,
    forced: bool,
    cache: Arc<QueryCache>,
) -> Result<Response> {
    let p = Params::parse(raw.as_deref().unwrap_or(""));
    let parsed = Query::parse(&p, zone, forced, true);
    // A diagnostic run can add several samples in a few seconds. Keep the
    // system-only totals aligned with the uncached receipt list.
    let bypass = p.flag("nocache", false) || parsed.as_ref().is_ok_and(|q| q.role == "system");
    let key = parsed.as_ref().ok().filter(|_| !bypass).map(filter_key);
    // Queue duplicate reads outside SQLite. Authorization still runs for every caller,
    // including waiters, and takes precedence over invalid query parameters.
    let _guard = match key {
        Some(k) => Some(cache.load_lock(k).lock_owned().await),
        None => None,
    };
    let mut tx = store.0.begin().await?;
    let permission = if forced {
        ScopedPermission::FullAccess
    } else {
        ScopedPermission::UsageRead
    };
    credential.actor_on(&mut tx, permission).await?;
    let mut q = parsed?;
    repo::check(&mut tx, &mut q).await?;
    let (data, status) = if let Some(k) = key
        && let Some(bytes) = cache.results.get(k, Instant::now())
    {
        tx.commit().await?;
        (
            serde_json::from_slice(&bytes).map_err(|_| Error::Storage)?,
            "hit",
        )
    } else {
        let data = stats::read(&mut tx, &q).await?;
        tx.commit().await?;
        if let Some(k) = key {
            let bytes = Bytes::from(serde_json::to_vec(&data).map_err(|_| Error::Storage)?);
            cache.results.insert(k, bytes, Instant::now());
        }
        (data, if bypass { "bypass" } else { "miss" })
    };
    let mut response = ok(data);
    response
        .headers_mut()
        .insert("x-usage-stats-cache", HeaderValue::from_static(status));
    Ok(response)
}
