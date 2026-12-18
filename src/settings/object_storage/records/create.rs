use super::super::repo as settings;
use super::{AdminCredential, Fault, Kind, Record, Response, S3, State, StatusCode, Store, repo};
use axum::{Json, body::Bytes, extract::rejection::BytesRejection, response::IntoResponse};
use chrono::{DateTime, Days, SecondsFormat, Utc};
use serde::Deserialize;
use serde_json::json;
use sqlx::SqliteConnection;
use std::time::{Duration, SystemTime};
mod archive;

fn now() -> DateTime<Utc> {
    SystemTime::now().into()
}
fn stamp(time: DateTime<Utc>) -> String {
    time.to_rfc3339_opts(SecondsFormat::Secs, true)
}

#[derive(Deserialize, Default)]
struct Request {
    expire_days: Option<i64>,
}

pub(super) async fn manual(
    State(store): State<Store>,
    actor: AdminCredential,
    body: Result<Bytes, BytesRejection>,
) -> Result<Response, Fault> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    // Creation has the same compliance and step-up policy as saving S3 credentials.
    if let Err(response) = settings::access(&mut tx, &actor, true, true).await {
        return Ok(response);
    }
    let bytes = crate::proxies::body_bytes(body)?;
    let days = serde_json::from_slice::<Request>(&bytes)
        .unwrap_or_default()
        .expire_days
        .unwrap_or(14);
    let (config, record, root) = reserve(&store, &mut tx, days, "manual").await?;
    let response = (
        StatusCode::ACCEPTED,
        Json(json!({"code":0,"message":"accepted","data":record})),
    )
        .into_response();
    // A client disconnect during COMMIT must not detach the reservation from its worker.
    tokio::spawn(async move {
        tx.commit().await?;
        tokio::spawn(worker(store, config, record, root, None));
        Ok::<_, sqlx::Error>(())
    })
    .await
    .map_err(|_| Fault::Storage)??;
    Ok(response)
}

pub(super) async fn reserve(
    store: &Store,
    db: &mut SqliteConnection,
    days: i64,
    trigger: &str,
) -> Result<(S3, Record, String), Fault> {
    super::recovery::expire_creation(store, db).await?;
    let busy: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM backup_creation)")
        .fetch_one(&mut *db)
        .await?;
    if busy {
        return Err(Fault::ProxyFailure(
            StatusCode::CONFLICT,
            "BACKUP_IN_PROGRESS",
            "a backup is already in progress",
        ));
    }
    let mut config = settings::load::<S3>(store, db, Kind::Backup)
        .await?
        .filter(|c| {
            !c.bucket.is_empty() && !c.access_key_id.is_empty() && !c.secret_access_key.is_empty()
        })
        .ok_or(Fault::ProxyFailure(
            StatusCode::BAD_REQUEST,
            "BACKUP_S3_NOT_CONFIGURED",
            "backup S3 storage is not configured",
        ))?;
    if config.region.is_empty() {
        config.region = "auto".into();
    }
    let started = now();
    let expires = if days > 0 {
        stamp(
            started
                .checked_add_days(Days::new(days as u64))
                .ok_or(Fault::Bad("expire_days is out of range"))?,
        )
    } else {
        String::new()
    };
    let (id, object_id) = loop {
        let object_id = uuid::Uuid::new_v4().simple().to_string();
        let id = object_id[..8].to_owned();
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM backup_records WHERE id=?)")
                .bind(&id)
                .fetch_one(&mut *db)
                .await?;
        if !exists {
            break (id, object_id);
        }
    };
    let name = format!(
        "easyapi_{}_{}.sqlite.gz",
        started.format("%Y%m%d_%H%M%S"),
        object_id
    );
    let prefix = config.prefix.trim_end_matches('/');
    let root = format!(
        "{}/{}",
        if prefix.is_empty() { "backups" } else { prefix },
        started.format("%Y/%m/%d")
    );
    let record = Record {
        id,
        status: "running".into(),
        progress: "pending".into(),
        started_at: stamp(started),
        expires_at: expires,
        s3_key: format!("{root}/{name}"),
        file_name: name,
        backup_type: "sqlite".into(),
        triggered_by: trigger.into(),
        ..Default::default()
    };
    sqlx::query("INSERT INTO backup_records(id,envelope) VALUES(?,?)")
        .bind(&record.id)
        .bind(repo::envelope(store, &record)?)
        .execute(&mut *db)
        .await?;
    sqlx::query(
        "INSERT INTO backup_creation(singleton,record_id,expires_at) VALUES(1,?,unixepoch()+2100)",
    )
    .bind(&record.id)
    .execute(&mut *db)
    .await?;
    Ok((config, record, root))
}

async fn save(store: &Store, record: &Record) -> Result<(), Fault> {
    let mut db = store.0.acquire().await?;
    repo::update(store, &mut db, record).await
}

pub(super) async fn worker(
    store: Store,
    cfg: S3,
    mut record: Record,
    root: String,
    scheduled: Option<(super::schedule::Schedule, chrono_tz::Tz)>,
) {
    let result = tokio::time::timeout(
        Duration::from_secs(1800),
        archive::execute(&store, &cfg, &mut record, &root),
    )
    .await;
    let failure = match result {
        Ok(Ok(())) => None,
        Ok(Err(reason)) => Some(reason),
        Err(_) => Some("database backup timed out"),
    };
    if failure.is_some() && record.progress == "uploading" {
        let keys = record.clone().object_keys();
        let _ = tokio::time::timeout(
            Duration::from_secs(60),
            super::delete::delete_objects(&cfg, keys),
        )
        .await;
    }
    if finish(&store, &mut record, failure, scheduled.as_ref())
        .await
        .is_err()
    {
        store.log_warning("backup.create", "Could not finalize database backup record");
    } else if failure.is_none()
        && let Some((plan, _)) = scheduled
        && plan.cleanup(&store, &cfg).await.is_err()
    {
        store.log_warning(
            "backup.retention",
            "Could not finish backup retention cleanup",
        );
    }
}

async fn finish(
    store: &Store,
    record: &mut Record,
    failure: Option<&str>,
    scheduled: Option<&(super::schedule::Schedule, chrono_tz::Tz)>,
) -> Result<(), Fault> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    if let Some((schedule, zone)) = scheduled
        && failure.is_none()
    {
        schedule.assign_archive(&mut tx, record, *zone).await?;
    }
    finalize(store, &mut tx, record, failure).await?;
    tx.commit().await?;
    Ok(())
}
async fn finalize(
    store: &Store,
    db: &mut SqliteConnection,
    record: &mut Record,
    failure: Option<&str>,
) -> Result<(), Fault> {
    record.status = if failure.is_some() {
        "failed"
    } else {
        "completed"
    }
    .into();
    record.progress.clear();
    record.finished_at = stamp(now());
    record.error_message = failure.unwrap_or_default().into();
    repo::update(store, db, record).await?;
    sqlx::query("DELETE FROM backup_creation WHERE record_id=?")
        .bind(&record.id)
        .execute(db)
        .await?;
    Ok(())
}
