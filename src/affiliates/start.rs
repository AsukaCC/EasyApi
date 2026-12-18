use super::{CreatedRun, EligibleRelations, snapshot};
use crate::{
    Store,
    auth::{
        Error,
        scoped::{KeyCredential, ScopedPermission, active_creator},
    },
};
use axum::{
    Extension, Json,
    extract::{State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
pub(super) struct Input {
    confirm: bool,
    preview_token: String,
}

fn conflict(reason: &str, message: &str) -> Response {
    (
        StatusCode::CONFLICT,
        Json(json!({"code":409,"message":message,"reason":reason})),
    )
        .into_response()
}

pub(super) async fn submit(
    State(store): State<Store>,
    Extension(workers): Extension<super::worker::Workers>,
    headers: HeaderMap,
    key: Option<Extension<KeyCredential>>,
    body: Result<Json<Input>, JsonRejection>,
) -> Result<Response, Error> {
    let Some(Json(input)) = body
        .ok()
        .filter(|input| input.confirm && !input.preview_token.is_empty())
    else {
        return Ok((StatusCode::BAD_REQUEST,Json(json!({"code":400,"message":"preview_token and explicit confirmation are required"}))).into_response());
    };
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let owner = if let Some(Extension(key)) = key {
        let (owner, policy) = key.verify(&mut tx).await?;
        if !active_creator(&mut tx, &owner).await? {
            return Err(Error::InvalidAdminKey);
        }
        ScopedPermission::FullAccess.authorize(&policy)?;
        owner
    } else {
        Store::admin_on(&mut tx, &store.admin_claims(&headers)?)
            .await?
            .id
    };
    if !crate::admin_compliance::accepted_on(&mut tx, &owner).await? {
        return Ok(crate::admin_compliance::locked());
    }
    let enabled: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM wallet_recharge_policy WHERE affiliate_enabled=1)",
    )
    .fetch_one(&mut *tx)
    .await?;
    if !enabled {
        return Ok(conflict(
            "FEATURE_DISABLED",
            "affiliate feature must be enabled before backfill",
        ));
    }
    let preview = snapshot(&mut tx).await?;
    if input.preview_token != preview.token {
        return Ok(conflict(
            "AFFILIATE_BACKFILL_PREVIEW_STALE",
            "affiliate reward backfill preview is stale",
        ));
    }
    let active:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM affiliate_reward_backfill_runs WHERE status IN ('pending','running'))").fetch_one(&mut *tx).await?;
    if active {
        return Ok(conflict(
            "AFFILIATE_BACKFILL_RUNNING",
            "an affiliate reward backfill is already running",
        ));
    }
    let id = uuid::Uuid::now_v7().to_string();
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
    sqlx::query("INSERT INTO affiliate_reward_backfill_runs(id,preview_token,inviter_points,inviter_validity_days,invitee_points,invitee_validity_days,eligible_relations,created_by,created_us,updated_us) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?9)")
        .bind(&id).bind(&preview.token).bind(preview.inviter.text()).bind(preview.inviter_days)
        .bind(preview.invitee.text()).bind(preview.invitee_days).bind(preview.count).bind(owner)
        .bind(now.timestamp_micros()).execute(&mut *tx).await?;
    let data = super::progress::read(&mut tx, &id)
        .await?
        .ok_or(Error::Unavailable)?;
    tx.commit().await?;
    workers.resume(store, id.clone()).await;
    let mut response = Json(json!({"code":0,"message":"success","data":data})).into_response();
    response.extensions_mut().insert(CreatedRun(id));
    response
        .extensions_mut()
        .insert(EligibleRelations(preview.count));
    Ok(response)
}
