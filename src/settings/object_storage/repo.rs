use super::{Fault, Kind};
use crate::Store;
use serde::{Serialize, de::DeserializeOwned};
use sqlx::SqliteConnection;
use zeroize::Zeroizing;

pub(super) async fn authorize(
    db: &mut SqliteConnection,
    actor: &crate::auth::scoped::AdminCredential,
    method: &axum::http::Method,
) -> Result<(), axum::response::Response> {
    use axum::http::Method;
    access(db, actor, *method != Method::GET, *method == Method::PUT).await
}

pub(in crate::settings) use super::super::scoped_keys::admin_access as access;

pub(super) async fn load<T: DeserializeOwned>(
    store: &Store,
    db: &mut SqliteConnection,
    kind: Kind,
) -> Result<Option<T>, Fault> {
    let name = kind.key();
    let blob: Option<Vec<u8>> =
        sqlx::query_scalar("SELECT envelope FROM object_storage_settings WHERE purpose=?")
            .bind(name)
            .fetch_optional(db)
            .await?;
    let Some(blob) = blob else {
        return Ok(None);
    };
    let plaintext = super::super::smtp::open_setting(store, name.as_bytes(), &blob)
        .map_err(|_| Fault::Storage)?;
    Ok(Some(
        serde_json::from_slice(&plaintext).map_err(|_| Fault::Storage)?,
    ))
}

pub(super) async fn save<T: Serialize>(
    store: &Store,
    db: &mut SqliteConnection,
    kind: Kind,
    config: &T,
) -> Result<(), Fault> {
    let name = kind.key();
    let json = Zeroizing::new(serde_json::to_string(config).map_err(|_| Fault::Storage)?);
    let blob = super::super::smtp::seal_setting(store, name.as_bytes(), &json)
        .map_err(|_| Fault::Storage)?;
    sqlx::query("INSERT INTO object_storage_settings(purpose,envelope) VALUES(?,?) ON CONFLICT(purpose) DO UPDATE SET envelope=excluded.envelope")
        .bind(name).bind(blob).execute(db).await?;
    Ok(())
}
