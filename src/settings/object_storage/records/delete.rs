use super::{
    AdminCredential, Fault, Kind, Path, Record, Response, Result, S3, State, StatusCode, Store,
    proxies, repo,
};
use axum::{extract::RawQuery, http::Method};
use serde_json::json;
use sqlx::SqliteConnection;
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

fn conflict(code: &'static str, msg: &'static str) -> Fault {
    Fault::ProxyFailure(StatusCode::CONFLICT, code, msg)
}
fn storage_error() -> Fault {
    Fault::ProxyFailure(
        StatusCode::INTERNAL_SERVER_ERROR,
        "",
        "could not delete backup objects",
    )
}
impl Record {
    fn removable(&self, archive: bool) -> std::result::Result<(), Fault> {
        if self.status == "running" {
            return Err(conflict(
                "BACKUP_IN_PROGRESS",
                "a backup is already in progress",
            ));
        }
        if self.monthly_archive.is_some() && !archive {
            return Err(conflict(
                "BACKUP_ARCHIVE_PROTECTED",
                "explicit confirmation is required to delete an archived backup",
            ));
        }
        if self.restore_status == "running" {
            return Err(conflict(
                "RESTORE_IN_PROGRESS",
                "a restore is already in progress",
            ));
        }
        Ok(())
    }
    pub(super) fn object_keys(mut self) -> Vec<String> {
        self.parts.sort_by_key(|p| p.index);
        let mut seen = HashSet::new();
        std::iter::once(self.s3_key)
            .chain(self.parts.into_iter().map(|p| p.s3_key))
            .filter(|key| !key.is_empty() && seen.insert(key.clone()))
            .collect()
    }
}

pub(super) async fn remove(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(id): Path<String>,
    RawQuery(query): RawQuery,
) -> Result<Response> {
    let archive = form_urlencoded::parse(query.as_deref().unwrap_or_default().as_bytes())
        .find(|(key, _)| key == "delete_archived")
        .is_some_and(|(_, v)| v == "true");
    let owner = uuid::Uuid::new_v4().to_string();
    let started = Instant::now();
    loop {
        let mut tx = store
            .0
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(Fault::from)?;
        if let Err(response) = super::super::repo::authorize(&mut tx, &actor, &Method::DELETE).await
        {
            return Ok(response);
        }
        let record = repo::get(&store, &mut tx, &id).await?;
        record.removable(archive)?;
        if claim(&mut tx, &id, &owner).await? {
            let keys = record.object_keys();
            let config = if keys.is_empty() {
                None
            } else {
                super::super::repo::load::<S3>(&store, &mut tx, Kind::Backup)
                    .await?
                    .filter(|s| {
                        !s.bucket.is_empty()
                            && !s.access_key_id.is_empty()
                            && !s.secret_access_key.is_empty()
                    })
            };
            if let Some(config) = config {
                tx.commit().await.map_err(Fault::from)?;
                // Keep the reservation and object-store cleanup together if the HTTP client disconnects.
                tokio::spawn(cleanup(store, id, owner, config, keys))
                    .await
                    .map_err(|_| Fault::Storage)??;
            } else {
                erase(&mut tx, &id, &owner).await?;
                tx.commit().await.map_err(Fault::from)?;
            }
            return Ok(proxies::success(json!({"deleted":true})));
        }
        tx.rollback().await.map_err(Fault::from)?;
        if started.elapsed() >= Duration::from_secs(10) {
            return Err(Fault::ProxyFailure(
                StatusCode::INTERNAL_SERVER_ERROR,
                "",
                "lock backup records: timed out",
            )
            .into());
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

pub(super) async fn claim(
    db: &mut SqliteConnection,
    id: &str,
    owner: &str,
) -> std::result::Result<bool, Fault> {
    let n=sqlx::query("INSERT INTO backup_deletions(record_id,owner,expires_at) VALUES(?,?,unixepoch()+2100)
        ON CONFLICT(record_id) DO UPDATE SET owner=excluded.owner,expires_at=excluded.expires_at WHERE backup_deletions.expires_at<=unixepoch()")
        .bind(id).bind(owner).execute(db).await?;
    Ok(n.rows_affected() == 1)
}
async fn erase(db: &mut SqliteConnection, id: &str, owner: &str) -> std::result::Result<(), Fault> {
    let n=sqlx::query("DELETE FROM backup_records WHERE id=? AND EXISTS(SELECT 1 FROM backup_deletions WHERE record_id=backup_records.id AND owner=? AND expires_at>unixepoch())")
        .bind(id).bind(owner).execute(db).await?;
    if n.rows_affected() != 1 {
        return Err(Fault::Storage);
    }
    Ok(())
}
pub(super) async fn cleanup(
    store: Store,
    id: String,
    owner: String,
    mut cfg: S3,
    keys: Vec<String>,
) -> std::result::Result<(), Fault> {
    if cfg.region.is_empty() {
        cfg.region = "auto".into();
    }
    let deleted = tokio::time::timeout(Duration::from_secs(1800), delete_objects(&cfg, keys)).await;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    if matches!(deleted, Ok(Ok(()))) {
        erase(&mut tx, &id, &owner).await?;
        tx.commit().await?;
        return Ok(());
    }
    sqlx::query("DELETE FROM backup_deletions WHERE record_id=? AND owner=?")
        .bind(id)
        .bind(owner)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Err(storage_error())
}
pub(super) async fn delete_objects(cfg: &S3, keys: Vec<String>) -> std::result::Result<(), Fault> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|_| storage_error())?;
    let mut failed = false;
    for key in keys {
        let result = match super::s3::address(cfg, &cfg.region, Some(&key)) {
            Ok(url) => super::s3::send(&client, cfg, &cfg.region, &url, Method::DELETE, None)
                .await
                .map(|_| ()),
            Err(e) => Err(e),
        };
        failed |= result.is_err();
    }
    if failed {
        return Err(storage_error());
    }
    Ok(())
}
