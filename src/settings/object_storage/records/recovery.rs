//! Persist interruption before touching remote objects. Share the deletion lease with the admin page.
use super::{Fault, Kind, Record, S3, Store, delete, repo};
use chrono::{DateTime, SecondsFormat, Utc};
use sqlx::SqliteConnection;
use std::time::{Duration, SystemTime};
use uuid::Uuid;

const INTERRUPTED: &str = "interrupted by server restart";
const CLEANUP_FAILED: &str =
    "interrupted by server restart; cleanup failed, manual deletion may be required";
const GRACE: i64 = 35 * 60;

fn deadline(raw: &str) -> Option<i64> {
    // Round up to the first full second strictly beyond the allowed execution window.
    DateTime::parse_from_rfc3339(raw)
        .ok()
        .map(|t| t.timestamp() + GRACE + 1)
}

struct Cleanup {
    id: String,
    owner: String,
    keys: Vec<String>,
    cfg: S3,
}

async fn save(db: &mut SqliteConnection, store: &Store, record: &Record) -> Result<(), Fault> {
    let written = sqlx::query("UPDATE backup_records SET envelope=? WHERE id=?")
        .bind(repo::envelope(store, record)?)
        .bind(&record.id)
        .execute(db)
        .await?;
    if written.rows_affected() != 1 {
        return Err(Fault::Storage);
    }
    Ok(())
}
async fn defer(db: &mut SqliteConnection, id: &str, at: i64, cleanup: bool) -> Result<(), Fault> {
    sqlx::query(
        "INSERT INTO backup_recovery(record_id,check_at,cleanup) VALUES(?,?,?)
        ON CONFLICT(record_id) DO UPDATE SET check_at=excluded.check_at,cleanup=excluded.cleanup",
    )
    .bind(id)
    .bind(at)
    .bind(cleanup)
    .execute(db)
    .await?;
    Ok(())
}
async fn forget(db: &mut SqliteConnection, id: &str) -> Result<(), Fault> {
    sqlx::query("DELETE FROM backup_recovery WHERE record_id=?")
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

// Also called by manual/scheduled reservation. A new request can take over an expired slot
// without losing the old record's pending cleanup if this process exits after COMMIT.
pub(super) async fn expire_creation(store: &Store, db: &mut SqliteConnection) -> Result<(), Fault> {
    let expired: Option<String> =
        sqlx::query_scalar("SELECT record_id FROM backup_creation WHERE expires_at<=unixepoch()")
            .fetch_optional(&mut *db)
            .await?;
    if let Some(id) = expired {
        let mut record = repo::get(store, db, &id).await?;
        let interrupted = record.status == "running" && record.monthly_archive.is_none();
        if interrupted {
            mark_failed(&mut record, &stamp(SystemTime::now().into()));
            save(db, store, &record).await?;
            defer(db, &id, 0, true).await?;
        }
        sqlx::query("DELETE FROM backup_creation WHERE record_id=?")
            .bind(id)
            .execute(db)
            .await?;
    }
    Ok(())
}

fn stamp(now: DateTime<Utc>) -> String {
    now.to_rfc3339_opts(SecondsFormat::Secs, true)
}
fn mark_failed(record: &mut Record, at: &str) {
    record.status = "failed".into();
    record.error_message = INTERRUPTED.into();
    record.progress.clear();
    record.finished_at = at.into();
}

async fn inspect(store: &Store, db: &mut SqliteConnection, id: &str) -> Result<bool, Fault> {
    let pending: Option<bool> = sqlx::query_scalar(
        "SELECT cleanup FROM backup_recovery WHERE record_id=? AND check_at<=unixepoch()",
    )
    .bind(id)
    .fetch_optional(&mut *db)
    .await?;
    let Some(mut cleanup) = pending else {
        return Ok(false);
    };
    let mut record = repo::get(store, db, id).await?;
    let now: DateTime<Utc> = SystemTime::now().into();
    let mut next = None;
    let mut changed = false;
    let lease: Option<i64> =
        sqlx::query_scalar("SELECT expires_at FROM backup_creation WHERE record_id=?")
            .bind(id)
            .fetch_optional(&mut *db)
            .await?;
    if let Some(end) = lease
        && end <= now.timestamp()
    {
        sqlx::query("DELETE FROM backup_creation WHERE record_id=?")
            .bind(id)
            .execute(&mut *db)
            .await?;
    }
    if record.status == "running"
        && record.monthly_archive.is_none()
        && let Some(end) = lease.or_else(|| deadline(&record.started_at))
    {
        if end > now.timestamp() {
            next = Some(end);
        } else {
            mark_failed(&mut record, &stamp(now));
            changed = true;
            cleanup = true;
        }
    }
    if record.restore_status == "running" {
        let restore: Option<(String, String)> =
            sqlx::query_as("SELECT token,phase FROM backup_restore WHERE record_id=?")
                .bind(id)
                .fetch_optional(&mut *db)
                .await?;
        if restore.as_ref().is_some_and(|(_, phase)| phase == "ready") {
            defer(db, id, now.timestamp() + 60, cleanup).await?;
            return Ok(false);
        }

        if record.restore_started_at.is_empty() {
            record.restore_started_at = stamp(now);
            changed = true;
        }
        if let Some(end) = deadline(&record.restore_started_at) {
            if end <= now.timestamp() {
                if let Some((token, phase)) = &restore
                    && phase == "fetching"
                {
                    let token = uuid::Uuid::parse_str(token).map_err(|_| Fault::Storage)?;
                    crate::backup::remove_candidate(&crate::backup::candidate_path(
                        store.0.connect_options().get_filename(),
                        token,
                    ))
                    .map_err(|_| Fault::Storage)?;
                    sqlx::query("DELETE FROM backup_restore WHERE token=? AND phase='fetching'")
                        .bind(token.to_string())
                        .execute(&mut *db)
                        .await?;
                }
                record.restore_status = "failed".into();
                record.restore_error = INTERRUPTED.into();
                changed = true;
            } else {
                next = Some(next.map_or(end, |n| n.min(end)));
            }
        }
    }
    if changed {
        save(db, store, &record).await?;
    }
    if cleanup
        && record.status == "failed"
        && record.monthly_archive.is_none()
        && record.restore_status != "running"
    {
        defer(db, id, 0, true).await?;
        return Ok(true);
    }
    if let Some(at) = next {
        defer(db, id, at, cleanup).await?;
    } else {
        forget(db, id).await?;
    }
    Ok(false)
}

async fn reserve_cleanup(
    store: &Store,
    db: &mut SqliteConnection,
    id: &str,
) -> Result<Option<Cleanup>, Fault> {
    let pending:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM backup_recovery WHERE record_id=? AND cleanup=1 AND check_at<=unixepoch())")
        .bind(id).fetch_one(&mut *db).await?;
    if !pending {
        return Ok(None);
    }
    let record = repo::get(store, db, id).await?;
    if record.status != "failed"
        || record.monthly_archive.is_some()
        || record.restore_status == "running"
    {
        return Ok(None);
    }
    let keys = record.object_keys();
    let cfg = super::super::repo::load::<S3>(store, db, Kind::Backup).await?;
    if let Some(mut cfg) = cfg.filter(|c| {
        !keys.is_empty()
            && !c.bucket.is_empty()
            && !c.access_key_id.is_empty()
            && !c.secret_access_key.is_empty()
    }) {
        let owner = Uuid::new_v4().to_string();
        let claimed = delete::claim(db, id, &owner).await?;
        let until: i64 =
            sqlx::query_scalar("SELECT expires_at FROM backup_deletions WHERE record_id=?")
                .bind(id)
                .fetch_one(&mut *db)
                .await?;
        defer(db, id, until, true).await?;
        if claimed {
            if cfg.region.is_empty() {
                cfg.region = "auto".into();
            }
            return Ok(Some(Cleanup {
                id: id.into(),
                owner,
                keys,
                cfg,
            }));
        }
    } else {
        forget(db, id).await?;
    }
    Ok(None)
}

impl Cleanup {
    async fn execute(self, store: &Store) -> Result<(), Fault> {
        let cleaned = tokio::time::timeout(
            Duration::from_secs(120),
            delete::delete_objects(&self.cfg, self.keys),
        )
        .await;
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        let released = sqlx::query(
            "DELETE FROM backup_deletions WHERE record_id=? AND owner=? AND expires_at>unixepoch()",
        )
        .bind(&self.id)
        .bind(&self.owner)
        .execute(&mut *tx)
        .await?;
        if released.rows_affected() == 1 {
            if !matches!(cleaned, Ok(Ok(()))) {
                let mut record = repo::get(store, &mut tx, &self.id).await?;
                record.error_message = CLEANUP_FAILED.into();
                save(&mut tx, store, &record).await?;
            }
            forget(&mut tx, &self.id).await?;
        }
        tx.commit().await?;
        Ok(())
    }
}

impl Store {
    async fn recover_backup(&self, id: &str) -> Result<(), Fault> {
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let pending = inspect(self, &mut tx, id).await?;
        tx.commit().await?;
        if !pending {
            return Ok(());
        }
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let job = reserve_cleanup(self, &mut tx, id).await?;
        tx.commit().await?;
        if let Some(job) = job {
            job.execute(self).await?;
        }
        Ok(())
    }
    pub async fn run_backup_recovery(&self) {
        loop {
            let due=sqlx::query_scalar::<_,String>("SELECT record_id FROM backup_recovery WHERE check_at<=unixepoch() ORDER BY check_at,record_id LIMIT 64").fetch_all(&self.0).await;
            if let Ok(ids) = due {
                let more = ids.len() == 64;
                for id in ids {
                    if self.recover_backup(&id).await.is_err() {
                        self.log_warning(
                            "backup.recovery",
                            "Interrupted backup reconciliation deferred",
                        );
                        // Keep a damaged envelope or failed S3 configuration read from starving later rows.
                        let _=sqlx::query("UPDATE backup_recovery SET check_at=unixepoch()+300 WHERE record_id=? AND check_at<=unixepoch()").bind(id).execute(&self.0).await;
                    }
                }
                if more {
                    tokio::task::yield_now().await;
                    continue;
                }
            } else {
                self.log_warning("backup.recovery", "Backup recovery scan deferred");
            }
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
    }
}
