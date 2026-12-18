use super::super::{Error, Result, ok, repo};
use crate::{
    Store,
    auth::scoped::{AdminCredential, ScopedPermission},
    groups::point_number,
};
use axum::{
    extract::{Path, State},
    response::Response,
};
use chrono_tz::Tz;
use futures_util::TryStreamExt;
use serde_json::{Value, json};
use sqlx::SqliteConnection;

pub(super) async fn read(
    State((store, _)): State<(Store, Tz)>,
    Path(id): Path<String>,
    credential: AdminCredential,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    credential
        .actor_on(&mut tx, ScopedPermission::FullAccess)
        .await?;
    let id = uuid::Uuid::parse_str(id.trim())
        .map_err(|_| Error::Http(400, "", "Invalid group ID"))?
        .to_string();
    let data = statistics(&mut tx, &id).await?;
    tx.commit().await?;
    Ok(ok(data))
}

async fn statistics(db: &mut SqliteConnection, id: &str) -> Result<Value> {
    let (keys, active): (i64, i64) = sqlx::query_as(
        "SELECT count(k.id),count(k.id) FILTER (WHERE k.status='active')
         FROM groups g LEFT JOIN personal_keys k ON k.group_id=g.id AND k.deleted_at IS NULL
         WHERE g.id=? AND g.deleted_at IS NULL GROUP BY g.id",
    )
    .bind(id)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(Error::Http(404, "GROUP_NOT_FOUND", "group not found"))?;
    let archive = repo::archived(db).await?;
    let mut rows = sqlx::query_as::<_, (bool, String)>(
        "SELECT archived,base_cost FROM personal_usage_history WHERE archived<=? AND group_id=?",
    )
    .bind(archive)
    .bind(id)
    .fetch(db);
    let mut requests = 0_i64;
    let mut total = 0_i128;
    while let Some((source, cost)) = rows.try_next().await? {
        requests += 1;
        total = total
            .checked_add(repo::cost_e10(&cost, source)?)
            .ok_or(Error::Storage)?;
    }
    Ok(json!({"total_api_keys":keys,"active_api_keys":active,
        "total_requests":requests,"total_cost":point_number(total,10)}))
}
