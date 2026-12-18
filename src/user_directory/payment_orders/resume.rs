use super::{Error, Record, Result, Store, available, success};
use crate::payment_resume::Claims;
use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
    http::StatusCode,
    response::Response,
};
use serde::Deserialize;
use serde_json::Value;

pub(super) fn issue(store: &Store, doc: &Value) -> Option<String> {
    let url = doc["__archive_v1"]["canonical_return_url"].as_str()?;
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp();
    store.1.payment_resume.issue(&Claims {
        oid: doc["id"].as_str()?.into(),
        uid: doc["user_id"].as_str()?.into(),
        pi: doc["provider_instance_id"].as_str()?.into(),
        pk: doc["provider_key"].as_str()?.into(),
        pt: doc["payment_type"].as_str()?.into(),
        ru: url.into(),
        iat: now,
        exp: now + 86400,
    })
}

#[derive(Deserialize)]
pub(in crate::user_directory) struct Request {
    resume_token: String,
}

pub(in crate::user_directory) async fn resolve(
    State(store): State<Store>,
    zone: chrono_tz::Tz,
    body: std::result::Result<Json<Request>, JsonRejection>,
) -> Result<Response> {
    let bad = || Error::Protected("", "Invalid request: resume_token is required");
    let Json(request) = body.map_err(|_| bad())?;
    if request.resume_token.is_empty() {
        return Err(bad());
    }
    let keys = &store.1.payment_resume;
    if !keys.available() {
        return Err(Error::OrderCreate(
            StatusCode::SERVICE_UNAVAILABLE,
            "PAYMENT_RESUME_NOT_CONFIGURED",
            "payment resume tokens require a configured signing key",
        ));
    }
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp();
    let claims = keys
        .verify(&request.resume_token, now)
        .map_err(|m| Error::Protected("INVALID_RESUME_TOKEN", m))?;
    let mut tx = store.0.begin().await?;
    available(&mut tx).await?;
    let row = sqlx::query_as::<_, Record>("SELECT * FROM current_payment_orders WHERE id=?")
        .bind(&claims.oid)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Error::OrderNotFound)?;
    let doc = row.open_internal(&store)?;
    let snapshot = &doc["__archive_v1"]["provider_snapshot"];
    let provider_field = |field: &str| {
        snapshot[field]
            .as_str()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .or_else(|| doc[field].as_str().map(str::trim))
            .unwrap_or("")
    };
    if (!claims.uid.is_empty() && doc["user_id"] != claims.uid)
        || (!claims.pi.is_empty() && provider_field("provider_instance_id") != claims.pi)
        || (!claims.pk.is_empty()
            && !provider_field("provider_key").eq_ignore_ascii_case(&claims.pk))
        || (!claims.pt.is_empty()
            && crate::payment_config::base_method(doc["payment_type"].as_str().unwrap_or(""))
                != crate::payment_config::base_method(&claims.pt))
    {
        return Err(Error::Protected(
            "INVALID_RESUME_TOKEN",
            "resume token does not match the payment order",
        ));
    }
    let visible = row.result_dto(doc, false)?;
    tx.commit().await?;
    if super::reconcile::refresh(&store, &visible, zone).await? {
        let row = sqlx::query_as::<_, Record>("SELECT * FROM current_payment_orders WHERE id=?")
            .bind(&claims.oid)
            .fetch_optional(&store.0)
            .await?
            .ok_or(Error::OrderNotFound)?;
        return Ok(success(row.result_dto(row.open_internal(&store)?, false)?));
    }
    Ok(success(visible))
}
