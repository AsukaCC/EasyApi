//! Admin backup and async image storage configuration share the S3 transport and keep separate secrets.
mod artifacts;
mod config;
pub(crate) use artifacts::Artifacts;
mod records;
mod repo;
mod s3;

use crate::{
    Store,
    auth::scoped::AdminCredential,
    proxies::{self, Error as Fault},
};
use axum::{
    Extension, Router,
    body::Bytes,
    extract::{State, rejection::BytesRejection},
    http::Method,
    response::Response,
    routing::{get, post},
};
pub(crate) use config::Image;
use config::S3;
use serde_json::json;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Backup,
    Image,
}
impl Kind {
    fn key(self) -> &'static str {
        match self {
            Self::Backup => "backup_s3_config",
            Self::Image => "image_storage_config",
        }
    }
}

pub(super) fn routes() -> Router<Store> {
    Router::new()
        .merge(records::routes())
        .route(
            "/api/v1/admin/backups/s3-config",
            get(read).put(write).layer(Extension(Kind::Backup)),
        )
        .route(
            "/api/v1/admin/backups/s3-config/test",
            post(write).layer(Extension(Kind::Backup)),
        )
        .route(
            "/api/v1/admin/backups/image-storage",
            get(read).put(write).layer(Extension(Kind::Image)),
        )
        .route(
            "/api/v1/admin/backups/image-storage/test",
            post(write).layer(Extension(Kind::Image)),
        )
}

async fn read(
    State(store): State<Store>,
    actor: AdminCredential,
    Extension(kind): Extension<Kind>,
) -> Result<Response, Fault> {
    let mut tx = store.0.begin().await?;
    if let Err(response) = repo::authorize(&mut tx, &actor, &Method::GET).await {
        return Ok(response);
    }
    let data = match kind {
        Kind::Backup => {
            let mut cfg: S3 = repo::load(&store, &mut tx, kind).await?.unwrap_or_default();
            cfg.secret_access_key.clear();
            json!(cfg)
        }
        Kind::Image => {
            let mut cfg = repo::load::<Image>(&store, &mut tx, kind)
                .await?
                .unwrap_or_else(|| store.8.image_storage.clone());
            let configured = if cfg.reuse_backup_s3 {
                repo::load::<S3>(&store, &mut tx, Kind::Backup)
                    .await?
                    .is_some_and(|b| !b.secret_access_key.is_empty())
            } else {
                !cfg.s3.secret_access_key.is_empty()
            };
            cfg.s3.secret_access_key.clear();
            json!({"config":cfg,"secret_configured":configured})
        }
    };
    tx.commit().await?;
    Ok(proxies::success(data))
}

async fn write(
    State(store): State<Store>,
    actor: AdminCredential,
    Extension(kind): Extension<Kind>,
    method: Method,
    body: Result<Bytes, BytesRejection>,
) -> Result<Response, Fault> {
    let saving = method == Method::PUT;
    let mut tx = if saving {
        store.0.begin_with("BEGIN IMMEDIATE").await?
    } else {
        store.0.begin().await?
    };
    if let Err(response) = repo::authorize(&mut tx, &actor, &method).await {
        return Ok(response);
    }
    let body = proxies::body_bytes(body)?;
    let invalid = |_| Fault::Bad("Invalid request: invalid object storage configuration");
    let mut fields =
        serde_json::from_slice::<Option<serde_json::Map<String, serde_json::Value>>>(&body)
            .map_err(invalid)?
            .unwrap_or_default();
    fields.retain(|_, v| !v.is_null());
    let body = serde_json::Value::Object(fields);
    let settings = match kind {
        Kind::Backup => {
            let mut cfg: S3 = serde_json::from_value(body).map_err(invalid)?;
            if cfg.secret_access_key.is_empty()
                && let Some(old) = repo::load::<S3>(&store, &mut tx, kind).await?
            {
                cfg.secret_access_key = old.secret_access_key;
            }
            if saving {
                repo::save(&store, &mut tx, kind, &cfg).await?;
                tx.commit().await?;
                cfg.secret_access_key.clear();
                return Ok(proxies::success(json!(cfg)));
            }
            cfg
        }
        Kind::Image => {
            let mut cfg: Image = serde_json::from_value(body).map_err(invalid)?;
            cfg.normalize();
            if cfg.reuse_backup_s3 {
                cfg.clear_inherited();
            } else if cfg.s3.secret_access_key.is_empty()
                && let Some(old) = repo::load::<Image>(&store, &mut tx, kind).await?
            {
                cfg.s3.secret_access_key = old.s3.secret_access_key;
            }
            if saving {
                repo::save(&store, &mut tx, kind, &cfg).await?;
                tx.commit().await?;
                cfg.s3.secret_access_key.clear();
                return Ok(proxies::success(json!(cfg)));
            }
            if cfg.reuse_backup_s3 {
                let Some(backup) = repo::load(&store, &mut tx, Kind::Backup).await? else {
                    return Ok(probe_result(Err("image storage is set to reuse the backup S3 configuration, but no backup S3 configuration exists".into())));
                };
                cfg.inherit(backup);
            }
            cfg.s3
        }
    };
    tx.commit().await?;
    use crate::system_tests::{Outcome, Purpose, Request};
    let ticket = Request::new(match kind {
        Kind::Backup => Purpose::Storage,
        Kind::Image => Purpose::ImageStorage,
    })
    .start(&store)
    .await?;
    let result = s3::check(&settings, kind).await;
    ticket
        .finish(&store, Outcome::from_success(result.is_ok()))
        .await?;
    Ok(probe_result(result))
}

fn probe_result(result: Result<(), String>) -> Response {
    proxies::success(match result {
        Ok(()) => json!({"ok":true,"message":"connection successful"}),
        Err(message) => json!({"ok":false,"message":message}),
    })
}
