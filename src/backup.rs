//! Local operator commands. Only accept trusted, application-owned SQLite databases.
mod cutover;
mod gzip;
use crate::auth::keys::Keys;
use anyhow::{Context, Result, ensure};
pub use cutover::enter_service;
pub(crate) use cutover::{candidate_path, create_candidate, prepare_restore, remove_candidate};
use rusqlite::{
    Connection, OpenFlags,
    backup::{Backup, StepResult},
};
use std::{
    fs,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};
use tempfile::{NamedTempFile, TempDir};

pub async fn snapshot(live: &Path, output: &Path, key: &Path) -> Result<()> {
    run(live, output, key, false).await
}
pub async fn restore(input: &Path, new_dir: &Path, key: &Path) -> Result<()> {
    run(input, new_dir, key, true).await
}

async fn run(input: &Path, target: &Path, key: &Path, recover: bool) -> Result<()> {
    let (input, target, key) = (input.to_owned(), target.to_owned(), key.to_owned());
    tokio::task::spawn_blocking(move || {
        let fingerprint = Keys::open(&key, false)?.fingerprint;
        copy_snapshot(input, target, &fingerprint, recover, None)
    })
    .await?
}

pub(crate) fn copy_snapshot(
    input: PathBuf,
    target: PathBuf,
    fingerprint: &[u8],
    recover: bool,
    own_backup: Option<&str>,
) -> Result<()> {
    let parent = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    ensure!(!target.try_exists()?, "destination already exists");
    if !recover {
        for suffix in ["-wal", "-shm", "-journal"] {
            let mut side = target.as_os_str().to_owned();
            side.push(suffix);
            ensure!(
                !Path::new(&side).try_exists()?,
                "destination has leftover SQLite sidecars"
            );
        }
    }
    // Keep partial databases and any SQLite sidecars together in a private directory.
    let staging = recover.then(|| restore_staging(parent)).transpose()?;
    let mut tmp = NamedTempFile::new_in(staging.as_ref().map_or(parent, |dir| dir.path()))?;
    let compressed = if recover {
        let mut stream = BufReader::new(fs::File::open(&input)?);
        if stream.fill_buf()?.starts_with(&[0x1f, 0x8b]) {
            gzip::unpack(stream, tmp.as_file_mut())?;
            true
        } else {
            false
        }
    } else {
        false
    };
    let mut dest = Connection::open_with_flags(tmp.path(), OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    dest.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA synchronous=FULL;")?;
    if !compressed {
        copy_from_source(&input, &mut dest)?;
    }
    let journal: String = dest.query_row("PRAGMA journal_mode=DELETE", [], |r| r.get(0))?;
    ensure!(journal == "delete", "snapshot must not depend on a sidecar");
    verify(&dest, fingerprint)?;
    scrub(&dest, own_backup)?;
    dest.close().map_err(|(_, e)| e)?;
    tmp.as_file().sync_all()?;
    if let Some(staging) = staging {
        publish_restore(tmp, staging, &target)?;
    } else {
        tmp.persist_noclobber(&target)?;
        fs::File::open(parent)?.sync_all()?;
    }
    Ok(())
}

fn restore_staging(parent: &Path) -> Result<TempDir> {
    let mut builder = tempfile::Builder::new();
    builder.prefix(".easyapi-restore-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    Ok(builder.tempdir_in(parent)?)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn publish_restore(db: NamedTempFile, staging: TempDir, target: &Path) -> Result<()> {
    db.persist_noclobber(staging.path().join("easyapi.sqlite"))?;
    publish_prepared_directory(staging, target)
}

/// Publish a fully written, private directory on the destination filesystem.
/// The caller has synced its files and nested directories.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn publish_prepared_directory(staging: TempDir, target: &Path) -> Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    let name = target
        .file_name()
        .context("invalid destination directory")?;
    let parent = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let parent = fs::File::open(parent)?;
    fs::File::open(staging.path())?.sync_all()?;
    renameat_with(CWD, staging.path(), &parent, name, RenameFlags::NOREPLACE)
        .context("cannot publish directory; destination must be new")?;
    let _ = staging.keep();
    parent
        .sync_all()
        .context("directory published, but directory sync failed; verify before retrying")
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn publish_restore(db: NamedTempFile, _staging: TempDir, target: &Path) -> Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder
        .create(target)
        .context("restore requires a new data directory")?;
    if let Err(err) = db.persist_noclobber(target.join("easyapi.sqlite")) {
        let _ = fs::remove_dir(target);
        return Err(err.error.into());
    }
    fs::File::open(target)?.sync_all()?;
    let parent = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::File::open(parent)?.sync_all()?;
    Ok(())
}

fn scrub(dest: &Connection, own_backup: Option<&str>) -> Result<()> {
    dest.execute_batch(
        "PRAGMA foreign_keys=ON;
         PRAGMA secure_delete=ON;
         BEGIN IMMEDIATE;
         DELETE FROM backup_restore;
         DELETE FROM auth_sessions;
         DELETE FROM totp_logins;
         DELETE FROM password_reset_tokens;
         DELETE FROM pending_email_registrations;
         DELETE FROM wechat_oauth_pending;
         DELETE FROM signup_verification_codes;
         DELETE FROM notify_email_codes;
         DELETE FROM passkey_registrations;
         DELETE FROM passkey_login_challenges;
         DELETE FROM gemini_oauth_sessions;
         DELETE FROM antigravity_oauth_sessions;
         DELETE FROM grok_oauth_sessions;",
    )?;
    if let Some(id) = own_backup {
        // This snapshot precedes its own upload. After restore, a stale copy of this
        // reservation could otherwise target the live S3 archive for deletion.
        let changed = dest.execute("DELETE FROM backup_records WHERE id=? AND EXISTS(SELECT 1 FROM backup_creation WHERE record_id=backup_records.id)", [id])?;
        ensure!(
            changed == 1,
            "snapshot does not contain its backup reservation"
        );
    }
    dest.execute_batch("COMMIT;")?;
    let remaining: i64 = dest.query_row("SELECT COUNT(*) FROM auth_sessions", [], |r| r.get(0))?;
    ensure!(remaining == 0, "session cleanup failed");
    Ok(())
}

fn copy_from_source(input: &Path, dest: &mut Connection) -> Result<()> {
    let source = Connection::open_with_flags(input, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    source.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON;")?;
    copy_connection(&source, dest)
}
fn copy_connection(source: &Connection, dest: &mut Connection) -> Result<()> {
    {
        let job = Backup::new(source, dest)?;
        let start = Instant::now();
        loop {
            ensure!(
                start.elapsed() < Duration::from_secs(600),
                "database snapshot timed out"
            );
            match job.step(256)? {
                StepResult::Done => break,
                StepResult::More => thread::yield_now(),
                StepResult::Busy | StepResult::Locked => thread::sleep(Duration::from_millis(25)),
                _ => anyhow::bail!("unexpected SQLite backup state"),
            }
        }
    }
    Ok(())
}

#[cfg(feature = "legacy-postgres")]
pub fn verify_candidate(file: &Path, key: &Path) -> Result<()> {
    let db = Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON;")?;
    verify(&db, &Keys::open(key, false)?.fingerprint)
}

fn verify(db: &Connection, fingerprint: &[u8]) -> Result<()> {
    verify_schema(db, fingerprint, false)?;
    Ok(())
}

fn verify_schema(db: &Connection, fingerprint: &[u8], native_archive: bool) -> Result<i64> {
    let ok: String = db.query_row("PRAGMA integrity_check(1)", [], |r| r.get(0))?;
    ensure!(ok == "ok", "SQLite integrity check failed");
    ensure!(
        db.prepare("PRAGMA foreign_key_check")?
            .query([])?
            .next()?
            .is_none(),
        "SQLite foreign key check failed"
    );
    // Do not run mutations against databases from an unsupported migration chain.
    let migrations = sqlx::migrate!("./migrations");
    let mut check =
        db.prepare("SELECT version,success,checksum FROM _sqlx_migrations ORDER BY version")?;
    let mut rows = check.query([])?;
    let mut version = 0;
    for expected in migrations.iter() {
        let Some(row) = rows.next()? else {
            ensure!(
                native_archive && version >= 342,
                "snapshot schema is incomplete; use the matching EasyApi version"
            );
            break;
        };
        version = expected.version;
        ensure!(
            row.get::<_, i64>(0)? == expected.version
                && row.get::<_, bool>(1)?
                && row.get::<_, Vec<u8>>(2)? == expected.checksum.as_ref(),
            "snapshot migration mismatch"
        );
    }
    ensure!(
        rows.next()?.is_none(),
        "snapshot schema is newer than this binary"
    );
    let anchor: Vec<u8> = db.query_row(
        "SELECT fingerprint FROM session_key_anchor WHERE singleton=1",
        [],
        |r| r.get(0),
    )?;
    ensure!(anchor == fingerprint, "signing key does not match snapshot");
    if version >= 364 {
        let switching: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM system_install_switch)",
            [],
            |r| r.get(0),
        )?;
        ensure!(
            !switching,
            "system installation switch is pending; retry backup after cutover"
        );
    }
    Ok(version)
}
