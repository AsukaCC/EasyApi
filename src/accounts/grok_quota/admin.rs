use crate::{
    Store,
    accounts::{Error, Result, account_id},
    auth::scoped::{AdminCredential, ScopedPermission},
};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{Response, Result as HttpResult},
};
use sqlx::SqliteConnection;

async fn validate_account(db: &mut SqliteConnection, id: &str) -> Result<()> {
    let (platform, kind): (String, String) = sqlx::query_as(
        "SELECT platform,account_type FROM upstream_accounts WHERE id=? AND deleted_at IS NULL",
    )
    .bind(id)
    .fetch_optional(db)
    .await?
    .ok_or(Error::ProxyFailure(
        StatusCode::NOT_FOUND,
        "GROK_QUOTA_ACCOUNT_NOT_FOUND",
        "account not found",
    ))?;
    if platform != "grok" {
        return Err(Error::ProxyFailure(
            StatusCode::BAD_REQUEST,
            "GROK_QUOTA_INVALID_PLATFORM",
            "account is not a Grok account",
        ));
    }
    if kind != "oauth" {
        return Err(Error::ProxyFailure(
            StatusCode::BAD_REQUEST,
            "GROK_QUOTA_INVALID_TYPE",
            "account is not an OAuth account",
        ));
    }
    Ok(())
}

pub(in crate::accounts) async fn query(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(raw): Path<String>,
) -> HttpResult<Response> {
    let mut tx = store.0.begin().await.map_err(Error::from)?;
    crate::accounts::openai_oauth::authorized(&mut tx, &actor, ScopedPermission::FullAccess)
        .await?;
    let id = account_id(&raw).map_err(|_| Error::Bad("Invalid account ID"))?;
    validate_account(&mut tx, &id).await?;
    tx.commit().await.map_err(Error::from)?;
    let mut response = crate::proxies::success(super::billing::manual(&store, &actor, &id).await?);
    response.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("private, no-store"),
    );
    Ok(response)
}

pub(in crate::accounts) async fn reset(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(raw): Path<String>,
) -> HttpResult<Response> {
    let mut tx = store.0.begin().await.map_err(Error::from)?;
    let who = actor
        .actor_on(&mut tx, ScopedPermission::FullAccess)
        .await?;
    if !crate::admin_compliance::accepted_on(&mut tx, &who)
        .await
        .map_err(Error::from)?
    {
        return Err(crate::admin_compliance::locked().into());
    }
    let id = account_id(&raw).map_err(|_| Error::Bad("Invalid account ID"))?;
    validate_account(&mut tx, &id).await?;
    Err(Error::ProxyFailure(
        StatusCode::NOT_IMPLEMENTED,
        "GROK_QUOTA_RESET_UNSUPPORTED",
        "xAI does not expose a Grok subscription quota reset endpoint for OAuth accounts",
    )
    .into())
}
