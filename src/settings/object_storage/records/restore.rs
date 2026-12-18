//! Restore reservations are durable; remote I/O and bcrypt never hold the SQLite writer.
mod download;
use super::super::repo as settings;
use super::{
    AdminCredential, Fault, Kind, Path, Record, Response, S3, ScopedPermission, State, StatusCode,
    Store, repo,
};
use axum::{
    Json,
    body::Bytes,
    extract::rejection::BytesRejection,
    response::{IntoResponse, Result},
};
use chrono::{DateTime, SecondsFormat, Utc};
use serde::Deserialize;
use serde_json::json;
use sqlx::SqliteConnection;
use std::{
    path::PathBuf,
    time::{Duration, SystemTime},
};
use uuid::Uuid;
use zeroize::Zeroizing;

#[derive(Deserialize)]
struct Proof {
    password: String,
}

fn now() -> String {
    DateTime::<Utc>::from(SystemTime::now()).to_rfc3339_opts(SecondsFormat::Secs, true)
}
fn busy() -> Fault {
    Fault::ProxyFailure(
        StatusCode::CONFLICT,
        "RESTORE_IN_PROGRESS",
        "a restore is already in progress",
    )
}
async fn identity(db: &mut SqliteConnection, actor: &AdminCredential) -> Result<(String, String)> {
    settings::access(db, actor, true, true)
        .await
        .map_err(axum::response::ErrorResponse::from)?;
    let id = actor.actor_on(db, ScopedPermission::FullAccess).await?;
    let hash:String=sqlx::query_scalar("SELECT password_hash FROM users WHERE id=? AND role='admin' AND status='active' AND deleted_at IS NULL").bind(&id).fetch_one(db).await.map_err(Fault::from)?;
    Ok((id, hash))
}

pub(super) async fn start(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(id): Path<String>,
    body: std::result::Result<Bytes, BytesRejection>,
) -> Result<Response> {
    let mut read = store.0.begin().await.map_err(Fault::from)?;
    let initial = identity(&mut read, &actor).await?;
    read.commit().await.map_err(Fault::from)?;
    let body = crate::proxies::body_bytes(body)?;
    let proof = serde_json::from_slice::<Proof>(&body)
        .ok()
        .filter(|p| !p.password.is_empty())
        .ok_or(Fault::Bad("password is required for restore operation"))?;
    let password = Zeroizing::new(proof.password);
    let hash = initial.1.clone();
    static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
    let slot = SLOTS.try_acquire().map_err(|_| Fault::Backoff(1))?;
    let verified = tokio::task::spawn_blocking(move || {
        let _slot = slot;
        password.len() <= 72 && bcrypt::verify(password.as_bytes(), &hash).unwrap_or(false)
    })
    .await
    .map_err(|_| Fault::Storage)?;
    if !verified {
        return Err(Fault::Bad("incorrect admin password").into());
    }
    let mut tx = store
        .0
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(Fault::from)?;
    if identity(&mut tx, &actor).await? != initial {
        return Err(Fault::Bad("incorrect admin password").into());
    }
    let job = Job::reserve(&store, &mut tx, &id).await?;
    let reply = (
        StatusCode::ACCEPTED,
        Json(json!({"code":0,"message":"accepted","data":job.record})),
    )
        .into_response();
    tokio::spawn(async move {
        tx.commit().await?;
        tokio::spawn(job.run(store));
        Ok::<(), sqlx::Error>(())
    })
    .await
    .map_err(|_| Fault::Storage)?
    .map_err(Fault::from)?;
    Ok(reply)
}

struct Job {
    record: Record,
    cfg: S3,
    token: Uuid,
    path: PathBuf,
}
impl Job {
    async fn reserve(
        store: &Store,
        db: &mut SqliteConnection,
        id: &str,
    ) -> std::result::Result<Self, Fault> {
        let occupied: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM backup_restore)")
            .fetch_one(&mut *db)
            .await?;
        if occupied {
            return Err(busy());
        }
        let mut record = repo::get(store, db, id).await?;
        if record.status != "completed" {
            return Err(Fault::ProxyFailure(
                StatusCode::BAD_REQUEST,
                "BACKUP_NOT_COMPLETED",
                "can only restore from a completed backup",
            ));
        }
        if record.restore_status == "running" {
            return Err(busy());
        }
        let deleting:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM backup_deletions WHERE record_id=? AND expires_at>unixepoch())").bind(id).fetch_one(&mut *db).await?;
        if deleting {
            return Err(Fault::ProxyFailure(
                StatusCode::CONFLICT,
                "BACKUP_RESTORE_STATE_CHANGED",
                "backup is being deleted",
            ));
        }
        if record.backup_type != "sqlite" {
            return Err(Fault::ProxyFailure(
                StatusCode::BAD_REQUEST,
                "BACKUP_FORMAT_UNSUPPORTED",
                "restore PostgreSQL archives to PostgreSQL before importing legacy data",
            ));
        }
        let mut cfg = settings::load::<S3>(store, db, Kind::Backup)
            .await?
            .filter(|s| {
                !s.bucket.is_empty()
                    && !s.access_key_id.is_empty()
                    && !s.secret_access_key.is_empty()
            })
            .ok_or(Fault::ProxyFailure(
                StatusCode::BAD_REQUEST,
                "BACKUP_S3_NOT_CONFIGURED",
                "backup S3 storage is not configured",
            ))?;
        if cfg.region.is_empty() {
            cfg.region = "auto".into();
        }
        let token = Uuid::new_v4();
        let path = crate::backup::candidate_path(store.0.connect_options().get_filename(), token);
        record.restore_started_at = now();
        record.restore_status = "running".into();
        record.restore_error.clear();
        let mut failure = record.clone();
        failure.restore_status = "failed".into();
        failure.restore_error = "could not install verified snapshot".into();
        sqlx::query("INSERT INTO backup_restore(singleton,record_id,token,phase,failure_envelope) VALUES(1,?,?,'fetching',?)").bind(id).bind(token.to_string()).bind(repo::envelope(store,&failure)?).execute(&mut *db).await?;
        sqlx::query("UPDATE backup_records SET envelope=? WHERE id=?")
            .bind(repo::envelope(store, &record)?)
            .bind(id)
            .execute(&mut *db)
            .await?;
        sqlx::query("INSERT INTO backup_recovery(record_id,check_at) VALUES(?,unixepoch()+2101) ON CONFLICT(record_id) DO UPDATE SET check_at=excluded.check_at").bind(id).execute(db).await?;
        Ok(Self {
            record,
            cfg,
            token,
            path,
        })
    }
    async fn run(self, store: Store) {
        let result = tokio::time::timeout(Duration::from_secs(1800), self.prepare(&store)).await;
        let reason = match result {
            Ok(Ok(())) => return,
            Ok(Err(reason)) => reason,
            Err(_) => "restore timed out",
        };
        if self.fail(&store, reason).await.is_err() {
            store.log_warning("backup.restore", "Could not finalize failed restore");
        }
    }
    async fn prepare(&self, store: &Store) -> std::result::Result<(), &'static str> {
        let archive = download::archive(&self.cfg, &self.record).await?;
        let mut complete = self.record.clone();
        let sealing_store = store.clone();
        let token = self.token;
        let path = self.path.clone();
        let fp = store.1.fingerprint;
        let id = self.record.id.clone();
        // Establish ownership before the blocking work is queued. Recovery can then account
        // for the private file even if the runtime stops between queuing and execution.
        let mut tx = store
            .0
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(|_| "could not read restore reservation")?;
        let owned: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM backup_restore WHERE token=? AND phase='fetching')",
        )
        .bind(token.to_string())
        .fetch_one(&mut *tx)
        .await
        .map_err(|_| "could not read restore reservation")?;
        if !owned {
            return Err("restore reservation expired");
        }
        let file = crate::backup::create_candidate(&path)
            .map_err(|_| "could not create private restore candidate")?;
        tx.commit()
            .await
            .map_err(|_| "could not stage restore candidate")?;
        tokio::task::spawn_blocking(move || {
            crate::backup::prepare_restore(archive, file, &path, &fp, &id, token, |prior| {
                if let Some(prior) = prior {
                    let old = repo::decode(&sealing_store, &id, prior)
                        .map_err(|_| anyhow::anyhow!("invalid snapshot catalog entry"))?;
                    anyhow::ensure!(
                        old.restore_status != "running"
                            || old.restore_started_at.is_empty()
                            || old.restore_started_at == complete.restore_started_at,
                        "snapshot restore ownership differs"
                    );
                    if old.monthly_archive.is_some() {
                        complete.monthly_archive = old.monthly_archive;
                        complete.expires_at.clear();
                    }
                }
                complete.restore_status = "completed".into();
                complete.restored_at = now();
                repo::envelope(&sealing_store, &complete)
                    .map_err(|_| anyhow::anyhow!("could not seal restored catalog entry"))
            })
        })
        .await
        .map_err(|_| "restore worker interrupted")?
        .map_err(|_| "snapshot verification or staging failed")?;
        let n=sqlx::query("UPDATE backup_restore SET phase='ready' WHERE singleton=1 AND token=? AND phase='fetching'").bind(token.to_string()).execute(&store.0).await.map_err(|_|"could not commit restore handoff")?;
        if n.rows_affected() != 1 {
            return Err("restore reservation expired");
        }
        Ok(())
    }
    async fn fail(&self, store: &Store, reason: &str) -> std::result::Result<(), Fault> {
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        let n = sqlx::query("DELETE FROM backup_restore WHERE token=? AND phase='fetching'")
            .bind(self.token.to_string())
            .execute(&mut *tx)
            .await?;
        if n.rows_affected() == 1 {
            let mut record = repo::get(store, &mut tx, &self.record.id).await?;
            record.restore_status = "failed".into();
            record.restore_error = reason.into();
            sqlx::query("UPDATE backup_records SET envelope=? WHERE id=?")
                .bind(repo::envelope(store, &record)?)
                .bind(&record.id)
                .execute(&mut *tx)
                .await?;
            crate::backup::remove_candidate(&self.path).map_err(|_| Fault::Storage)?;
        }
        tx.commit().await?;
        Ok(())
    }
}
impl Store {
    pub async fn wait_for_backup_cutover(&self) {
        self.wait_for_service_reload(None).await;
    }
    pub async fn wait_for_service_reload(&self, generation: Option<i64>) {
        loop {
            match sqlx::query_as::<_, (bool,bool)>(
                "SELECT EXISTS(SELECT 1 FROM backup_restore WHERE phase='ready'),
                 EXISTS(SELECT 1 FROM system_operation_state WHERE singleton=1 AND restart_generation<>?)",
            ).bind(generation)
            .fetch_one(&self.0)
            .await
            {
                Ok((true,_)) => return,
                Ok((false,true)) => {
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    return;
                }
                Err(_) => self.log_warning("system.restart", "Could not read service handoff"),
                _ => {}
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    }
}
