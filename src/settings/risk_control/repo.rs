use super::{Fault, config::Config, invalid};
use crate::Store;
use sqlx::SqliteConnection;
use zeroize::Zeroizing;
const PURPOSE: &[u8] = b"content_moderation_config";

pub(in crate::settings) async fn enabled(db: &mut SqliteConnection) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT risk_control_enabled FROM panel_settings WHERE singleton=1")
        .fetch_one(db)
        .await
}
pub(super) async fn load(store: &Store, db: &mut SqliteConnection) -> Result<Config, Fault> {
    let blob: Option<Vec<u8>> =
        sqlx::query_scalar("SELECT envelope FROM content_moderation_config WHERE singleton=1")
            .fetch_optional(db)
            .await?;
    let Some(blob) = blob else {
        return Ok(Config::default());
    };
    decode(store, &blob)
}

// The flag and profile must describe the same snapshot. A disabled deployment
// avoids both a second query and the cost of decrypting the engine credentials.
pub(super) async fn runtime(store: &Store) -> Result<Option<Config>, Fault> {
    let blob: Option<Vec<u8>> = sqlx::query_scalar(
        "SELECT c.envelope FROM panel_settings s JOIN content_moderation_config c USING(singleton)
         WHERE s.singleton=1 AND s.risk_control_enabled=1",
    )
    .fetch_optional(&store.0)
    .await?;
    blob.as_deref()
        .map(|value| decode(store, value))
        .transpose()
}

fn decode(store: &Store, blob: &[u8]) -> Result<Config, Fault> {
    let bytes =
        super::super::smtp::open_setting(store, PURPOSE, blob).map_err(|_| Fault::Storage)?;
    serde_json::from_slice(&bytes).map_err(|_| Fault::Storage)
}
pub(super) async fn save(
    store: &Store,
    db: &mut SqliteConnection,
    config: &Config,
) -> Result<(), Fault> {
    let plaintext = Zeroizing::new(serde_json::to_string(config).map_err(|_| Fault::Storage)?);
    let blob =
        super::super::smtp::seal_setting(store, PURPOSE, &plaintext).map_err(|_| Fault::Storage)?;
    sqlx::query("INSERT INTO content_moderation_config(singleton,envelope) VALUES(1,?) ON CONFLICT(singleton) DO UPDATE SET envelope=excluded.envelope").bind(blob).execute(db).await?;
    Ok(())
}
pub(super) async fn validate_refs(
    db: &mut SqliteConnection,
    proxies: &[String],
    groups: &[String],
) -> Result<(), Fault> {
    for id in proxies {
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM current_upstream_proxies WHERE id=?)")
                .bind(id)
                .fetch_one(&mut *db)
                .await?;
        if !exists {
            return Err(invalid(
                "INVALID_CONTENT_MODERATION_PROXY",
                "代理服务器不存在",
            ));
        }
    }
    if !groups.is_empty() {
        let missing:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM json_each(?) j WHERE NOT EXISTS(SELECT 1 FROM groups g WHERE g.id=j.value AND g.deleted_at IS NULL))")
            .bind(serde_json::to_string(groups).map_err(|_|Fault::Storage)?).fetch_one(db).await?;
        if missing {
            return Err(invalid(
                "INVALID_CONTENT_MODERATION_GROUP",
                "审计分组不存在",
            ));
        }
    }
    Ok(())
}

pub(super) async fn hash_count(db: &mut SqliteConnection) -> Result<i64, Fault> {
    Ok(
        sqlx::query_scalar("SELECT count(*) FROM content_moderation_hashes")
            .fetch_one(db)
            .await?,
    )
}
pub(super) async fn delete_hashes(
    db: &mut SqliteConnection,
    hash: Option<&str>,
) -> Result<u64, Fault> {
    let result = match hash {
        Some(hash) => {
            sqlx::query("DELETE FROM content_moderation_hashes WHERE input_hash=?")
                .bind(hash)
                .execute(db)
                .await?
        }
        None => {
            sqlx::query("DELETE FROM content_moderation_hashes")
                .execute(db)
                .await?
        }
    };
    Ok(result.rows_affected())
}

pub(super) async fn contains_hash(store: &Store, hash: &str) -> Result<bool, Fault> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM content_moderation_hashes WHERE input_hash=?)",
    )
    .bind(hash)
    .fetch_one(&store.0)
    .await?)
}
