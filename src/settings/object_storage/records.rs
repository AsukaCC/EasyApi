//! The admin backup page reads metadata; access to the underlying archive has its own step-up check.
mod create;
mod delete;
mod recovery;
mod repo;
mod restore;
mod schedule;
use super::{Kind, S3, s3};
use crate::{
    Store,
    auth::scoped::{AdminCredential, ScopedPermission},
    proxies::{self, Error as Fault},
};
use axum::{
    Router,
    extract::{Path, State},
    http::StatusCode,
    response::{Response, Result},
    routing::get,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::Duration;

#[derive(Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
struct Part {
    index: i64,
    s3_key: String,
    size_bytes: i64,
    #[serde(skip_serializing_if = "String::is_empty")]
    sha256: String,
}
#[derive(Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
struct Archive {
    dates: Option<Vec<String>>,
    retain_count: i64,
}
#[derive(Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
struct Record {
    id: String,
    status: String,
    backup_type: String,
    file_name: String,
    s3_key: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    parts: Vec<Part>,
    size_bytes: i64,
    triggered_by: String,
    started_at: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    error_message: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    finished_at: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    expires_at: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    progress: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    restore_status: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    restore_started_at: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    restore_error: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    restored_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    monthly_archive: Option<Archive>,
}

fn corrupt() -> Fault {
    Fault::ProxyFailure(
        StatusCode::INTERNAL_SERVER_ERROR,
        "BACKUP_RECORDS_CORRUPT",
        "backup records data is corrupted",
    )
}
pub(super) fn routes() -> Router<Store> {
    Router::new()
        .route("/api/v1/admin/backups", get(list).post(create::manual))
        .route(
            "/api/v1/admin/backups/schedule",
            get(schedule::read).put(schedule::edit),
        )
        .route(
            "/api/v1/admin/backups/{id}",
            get(detail).delete(delete::remove),
        )
        .route("/api/v1/admin/backups/{id}/download-url", get(download))
        .route(
            "/api/v1/admin/backups/{id}/restore",
            axum::routing::post(restore::start),
        )
}
async fn list(State(store): State<Store>, actor: AdminCredential) -> Result<Response> {
    let mut tx = store.0.begin().await.map_err(Fault::from)?;
    actor
        .actor_on(&mut tx, ScopedPermission::FullAccess)
        .await?;
    let items = repo::list(&store, &mut tx).await?;
    tx.commit().await.map_err(Fault::from)?;
    Ok(proxies::success(json!({"items":items})))
}
async fn detail(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(id): Path<String>,
) -> Result<Response> {
    let mut tx = store.0.begin().await.map_err(Fault::from)?;
    actor
        .actor_on(&mut tx, ScopedPermission::FullAccess)
        .await?;
    let row = repo::get(&store, &mut tx, &id).await?;
    tx.commit().await.map_err(Fault::from)?;
    Ok(proxies::success(json!(row)))
}
async fn download(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(id): Path<String>,
) -> Result<Response> {
    let mut tx = store.0.begin().await.map_err(Fault::from)?;
    match actor {
        AdminCredential::Unrestricted(claims) => {
            let subject = Store::admin_on(&mut tx, &claims).await?;
            proxies::require_admin_step_up(&mut tx, &subject).await?;
        }
        AdminCredential::Key(_) => {
            actor
                .actor_on(&mut tx, ScopedPermission::FullAccess)
                .await?;
            proxies::guard_machine_step_up(&mut tx).await?;
        }
    }
    let record = repo::get(&store, &mut tx, &id).await?;
    if record.status != "completed" {
        return Err(Fault::ProxyFailure(
            StatusCode::BAD_REQUEST,
            "BACKUP_NOT_COMPLETED",
            "backup is not completed",
        )
        .into());
    }
    let mut config = super::repo::load::<S3>(&store, &mut tx, Kind::Backup)
        .await?
        .ok_or(Fault::ProxyFailure(
            StatusCode::BAD_REQUEST,
            "BACKUP_S3_NOT_CONFIGURED",
            "backup S3 storage is not configured",
        ))?;
    tx.commit().await.map_err(Fault::from)?;
    if config.region.is_empty() {
        config.region = "auto".into();
    }
    if config.bucket.is_empty()
        || config.access_key_id.is_empty()
        || config.secret_access_key.is_empty()
    {
        return Err(Fault::ProxyFailure(
            StatusCode::INTERNAL_SERVER_ERROR,
            "",
            "backup S3 signing configuration is incomplete",
        )
        .into());
    }
    Ok(proxies::success(record.links(&config)?))
}
impl Record {
    fn links(mut self, config: &S3) -> std::result::Result<Value, Fault> {
        let presign = |key: &str| {
            let mut url =
                s3::address(config, &config.region, Some(key)).map_err(|_| Fault::Storage)?;
            let filename = key
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .unwrap_or_default();
            let quoted = serde_json::to_string(filename).map_err(|_| Fault::Storage)?;
            let disposition = format!("attachment; filename={quoted}");
            let encoded = percent_encoding::utf8_percent_encode(
                &disposition,
                percent_encoding::NON_ALPHANUMERIC,
            );
            url.set_query(Some(&format!("response-content-disposition={encoded}")));
            s3::presigned(config, url, Duration::from_secs(3600)).map_err(|_| Fault::Storage)
        };
        if self.parts.is_empty() {
            if self.s3_key.is_empty() {
                return Err(corrupt());
            }
            return Ok(json!({"url":presign(&self.s3_key)?}));
        }
        self.parts.sort_by_key(|p| p.index);
        let mut result = Vec::with_capacity(self.parts.len());
        for (i, p) in self.parts.iter().enumerate() {
            if p.index != i as i64 + 1 || p.s3_key.is_empty() || p.size_bytes <= 0 {
                return Err(corrupt());
            }
            result
                .push(json!({"index":p.index,"size_bytes":p.size_bytes,"url":presign(&p.s3_key)?}));
        }
        Ok(json!({"parts":result}))
    }
}
