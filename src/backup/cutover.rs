use super::{gzip, scrub, verify, verify_schema};
use crate::auth::keys::Keys;
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use sqlx::Connection as _;
use std::{
    fs::{self, File, OpenOptions},
    io,
    path::{Path, PathBuf},
    time::Duration,
};
use uuid::Uuid;

pub(crate) fn candidate_path(live: &Path, token: Uuid) -> PathBuf {
    live.with_added_extension(format!("restore-{token}.sqlite"))
}

fn private_options() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.read(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
}

// macOS shares flock and SQLite byte-range locks. Hold a separate lease for the
// whole decoder lifetime, including migrations and any work after a timeout.
pub(crate) struct Candidate {
    file: File,
    _lease: File,
}

pub(crate) fn create_candidate(path: &Path) -> io::Result<Candidate> {
    let lease = private_options()
        .create_new(true)
        .open(path.with_added_extension("lease"))?;
    lease.try_lock()?;
    let file = private_options().create_new(true).open(path)?;
    Ok(Candidate {
        file,
        _lease: lease,
    })
}

pub(crate) fn remove_candidate(path: &Path) -> io::Result<()> {
    // The reservation transaction serializes create and cleanup. A timed-out
    // decoder may still own the lease; recovery retries after it exits.
    let lock_path = path.with_added_extension("lease");
    let lease = private_options()
        .create(true)
        .truncate(false)
        .open(&lock_path)?;
    lease.try_lock()?;
    for suffix in ["-journal", "-wal", "-shm", ""] {
        let mut file = path.as_os_str().to_owned();
        file.push(suffix);
        match fs::remove_file(file) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            result => result?,
        }
    }
    drop(lease);
    fs::remove_file(lock_path)
}

pub(crate) fn prepare_restore(
    archive: File,
    candidate: Candidate,
    path: &Path,
    fingerprint: &[u8],
    id: &str,
    token: Uuid,
    complete_record: impl FnOnce(Option<&[u8]>) -> Result<Vec<u8>>,
) -> Result<()> {
    let Candidate { mut file, _lease } = candidate;
    gzip::unpack(archive, &mut file)?;
    let open = || -> Result<Connection> {
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        db.execute_batch(
            "PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL;",
        )?;
        Ok(db)
    };
    let mut db = open()?;
    let version = verify_schema(&db, fingerprint, true)?;
    let latest = sqlx::migrate!("./migrations");
    if Some(version) != latest.iter().last().map(|m| m.version) {
        drop(db);
        tokio::runtime::Handle::current().block_on(async {
            let options = sqlx::sqlite::SqliteConnectOptions::new()
                .filename(path)
                .pragma("trusted_schema", "off")
                .foreign_keys(true);
            let mut candidate = sqlx::SqliteConnection::connect_with(&options).await?;
            latest.run(&mut candidate).await?;
            candidate.close().await
        })?;
        db = open()?;
        verify(&db, fingerprint)?;
    }
    let journal: String = db.query_row("PRAGMA journal_mode=DELETE", [], |r| r.get(0))?;
    ensure!(journal == "delete", "candidate depends on SQLite sidecars");
    scrub(&db, None)?;
    let tx = db.transaction()?;
    let prior: Option<Vec<u8>> = tx
        .query_row(
            "SELECT envelope FROM backup_records WHERE id=?",
            [id],
            |r| r.get(0),
        )
        .optional()?;
    let completed = complete_record(prior.as_deref())?;
    tx.execute("INSERT INTO backup_records(id,envelope) VALUES(?,?) ON CONFLICT(id) DO UPDATE SET envelope=excluded.envelope",params![id,completed])?;
    tx.execute("DELETE FROM backup_creation WHERE record_id=?", [id])?;
    tx.execute("DELETE FROM backup_deletions WHERE record_id=?", [id])?;
    tx.execute("DELETE FROM backup_recovery WHERE record_id=?", [id])?;
    tx.execute("INSERT INTO backup_restore(singleton,record_id,token,phase,failure_envelope) VALUES(1,?,?,'installed',?)",params![id,token.to_string(),completed])?;
    tx.commit()?;
    db.close().map_err(|(_, e)| e)?;
    file.sync_all()?;
    File::open(path.parent().context("missing candidate directory")?)?.sync_all()?;
    Ok(())
}

struct Handoff {
    id: String,
    token: Uuid,
    phase: String,
}
fn handoff(db: &Connection) -> Result<Option<Handoff>> {
    let exists: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='backup_restore')",
        [],
        |r| r.get(0),
    )?;
    if !exists {
        return Ok(None);
    }
    let row=db.query_row("SELECT record_id,token,phase FROM backup_restore WHERE phase IN ('ready','installed') AND singleton=1",[],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?))).optional()?;
    row.map(|(id, token, phase)| {
        Ok(Handoff {
            id,
            token: Uuid::parse_str(&token)?,
            phase,
        })
    })
    .transpose()
}
fn connection(live: &Path, flags: OpenFlags) -> Result<Connection> {
    let db = Connection::open_with_flags(live, flags)?;
    db.busy_timeout(Duration::from_secs(10))?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON;")?;
    Ok(db)
}

// Serving processes share this guard for their entire lifetime. Only a drained service group can
// replace main. SQLite's backup transaction either installs every page or leaves the old DB intact.
pub fn enter_service(live: &Path, key: Option<&Path>) -> Result<File> {
    let guard = private_options()
        .create(true)
        .truncate(false)
        .open(live.with_added_extension("service-lock"))?;
    loop {
        guard.lock_shared()?;
        if !live.try_exists()?
            || handoff(&connection(live, OpenFlags::SQLITE_OPEN_READ_ONLY)?)?.is_none()
        {
            return Ok(guard);
        }
        guard.unlock()?;
        match guard.try_lock() {
            Ok(()) => {
                apply(live, key)?;
                guard.unlock()?;
            }
            Err(std::fs::TryLockError::WouldBlock) => {
                std::thread::sleep(Duration::from_millis(100))
            }
            Err(std::fs::TryLockError::Error(e)) => return Err(e.into()),
        }
    }
}

fn apply(live: &Path, key: Option<&Path>) -> Result<()> {
    let mut db = connection(live, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let Some(job) = handoff(&db)? else {
        return Ok(());
    };
    let path = candidate_path(live, job.token);
    let token = job.token.to_string();
    if job.phase == "ready" {
        let fingerprint = Keys::open(
            key.unwrap_or(&live.with_added_extension("session-key")),
            false,
        )?
        .fingerprint;
        let anchor: Vec<u8> = db.query_row(
            "SELECT fingerprint FROM session_key_anchor WHERE singleton=1",
            [],
            |r| r.get(0),
        )?;
        ensure!(
            anchor == fingerprint,
            "signing key does not match live database"
        );
        let mut install = || -> Result<()> {
            let candidate = connection(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            verify(&candidate, &fingerprint)?;
            let marker = handoff(&candidate)?.context("invalid staged restore")?;
            ensure!(
                marker.phase == "installed" && marker.token == job.token && marker.id == job.id,
                "staged restore does not match reservation"
            );
            db.execute_batch("PRAGMA synchronous=FULL;")?;
            let pagesize =
                |c: &Connection| c.query_row("PRAGMA page_size", [], |r| r.get::<_, i64>(0));
            if pagesize(&candidate)? != pagesize(&db)? {
                // SQLite cannot change the destination page size during a WAL-mode backup.
                // Startup reopens the installed (or original) database in WAL mode.
                let mode: String = db.query_row("PRAGMA journal_mode=DELETE", [], |r| r.get(0))?;
                ensure!(mode == "delete", "could not switch database page size");
            }
            super::copy_connection(&candidate, &mut db)
        };
        if install().is_err() {
            // SQLite rolled back the page copy. Keep the failure visible on the original record.
            let tx = db.transaction()?;
            tx.execute("UPDATE backup_records SET envelope=(SELECT failure_envelope FROM backup_restore WHERE token=?) WHERE id=? AND EXISTS(SELECT 1 FROM backup_restore WHERE token=? AND phase='ready')",params![token,job.id,token])?;
            remove_candidate(&path)?;
            tx.execute(
                "DELETE FROM backup_restore WHERE token=? AND phase='ready'",
                [&token],
            )?;
            tx.commit()?;
            return Ok(());
        }
    }
    remove_candidate(&path)?;
    db.execute(
        "DELETE FROM backup_restore WHERE token=? AND phase='installed'",
        [&token],
    )?;
    Ok(())
}

#[cfg(test)]
mod lease_tests {
    use super::*;

    #[test]
    fn active_decoder_allows_sqlite_but_blocks_cleanup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("candidate.sqlite");
        let candidate = create_candidate(&path).unwrap();
        let db = Connection::open(&path).unwrap();
        db.execute_batch("CREATE TABLE sample(id INTEGER PRIMARY KEY)")
            .unwrap();
        drop(db);
        assert!(remove_candidate(&path).is_err());
        assert!(path.exists());
        drop(candidate);
        remove_candidate(&path).unwrap();
        remove_candidate(&path).unwrap();
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
