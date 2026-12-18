mod create;
mod replay;
mod repo;
mod worker;
use super::{
    AdminCredential, Error, Params, Path, RawQuery, Response, Result, Router, ScopedPermission,
    State, Store, Tz, get, ok, uuid,
};
use axum::routing::post;
use serde_json::json;
pub(super) use worker::{prepare_targets, remove as remove_targets};

pub(super) fn routes() -> Router<(Store, Tz)> {
    Router::new()
        .route(
            "/api/v1/admin/usage/cleanup-tasks",
            get(list).post(create::handle),
        )
        .route(
            "/api/v1/admin/usage/cleanup-tasks/{id}/cancel",
            post(cancel),
        )
}
async fn list(
    State((store, _)): State<(Store, Tz)>,
    RawQuery(raw): RawQuery,
    credential: AdminCredential,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    credential
        .actor_on(&mut tx, ScopedPermission::FullAccess)
        .await?;
    repo::check_source(&mut tx).await?;
    let params = Params::parse(raw.as_deref().unwrap_or_default());
    let (page, size) = crate::usage_history::list_pagination(&params, 1000);
    let data = repo::list(&store, &mut tx, page, size).await?;
    tx.commit().await?;
    Ok(ok(data))
}
async fn cancel(
    State((store, _)): State<(Store, Tz)>,
    Path(id): Path<String>,
    credential: AdminCredential,
) -> Result<Response> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let actor = credential
        .actor_on(&mut tx, ScopedPermission::FullAccess)
        .await?;
    let id = uuid(id.trim(), "Invalid task id")?;
    if !store.8.usage_cleanup.enabled {
        return Err(Error::Http(
            503,
            "USAGE_CLEANUP_DISABLED",
            "usage cleanup is disabled",
        ));
    }
    repo::check_source(&mut tx).await?;
    repo::cancel(&mut tx, &id, &actor).await?;
    tx.commit().await?;
    Ok(ok(json!({"id":id,"status":"canceled"})))
}

use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CleanupFilters {
    start_time: DateTime<FixedOffset>,
    end_time: DateTime<FixedOffset>,
    user_id: Option<String>,
    api_key_id: Option<String>,
    account_id: Option<String>,
    group_id: Option<String>,
    model: Option<String>,
    request_type: Option<i16>,
    stream: Option<bool>,
    billing_type: Option<i8>,
}

impl CleanupFilters {
    fn missing_range(&self) -> bool {
        // Go time.Time.IsZero uses the UTC instant 0001-01-01T00:00:00Z.
        [self.start_time, self.end_time]
            .iter()
            .any(|at| at.timestamp() == -62_135_596_800 && at.timestamp_subsec_nanos() == 0)
    }
}
