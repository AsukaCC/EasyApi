//! Repeatable executable switch. Both source inodes stay linked until SQLite commits.
use crate::Store;
use anyhow::{Context, Result, ensure};
use sqlx::SqliteConnection;
use std::{
    fs::{self, File},
    io,
    path::{Path, PathBuf},
};
use tempfile::TempDir;

pub(super) fn backup(exe: &Path) -> PathBuf {
    let mut name = exe.as_os_str().to_owned();
    name.push(".backup");
    PathBuf::from(name)
}

fn replace_from(source: &Path, target: &Path, scratch: &Path) -> Result<()> {
    match fs::remove_file(scratch) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        r => r?,
    }
    fs::hard_link(source, scratch)?;
    fs::rename(scratch, target)?;
    Ok(())
}
pub(super) async fn journal(
    db: &mut SqliteConnection,
    dir: TempDir,
    exe: &Path,
    local: bool,
) -> Result<()> {
    fs::hard_link(exe, dir.path().join("previous"))?;
    File::open(dir.path())?.sync_all()?;
    File::open(exe.parent().context("missing executable directory")?)?.sync_all()?;
    let name = dir
        .path()
        .file_name()
        .and_then(|s| s.to_str())
        .context("invalid staging directory")?;
    sqlx::query("INSERT INTO system_install_switch(singleton,stage,executable,local_rollback) VALUES(1,?,?,?)")
        .bind(name).bind(exe.to_str().context("invalid executable path")?).bind(local).execute(db).await?;
    let _ = dir.keep();
    Ok(())
}

impl Store {
    pub async fn recover_system_install(&self, exe: &Path) -> Result<()> {
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let row: Option<(String, String, bool)> = sqlx::query_as(
            "SELECT stage,executable,local_rollback FROM system_install_switch WHERE singleton=1",
        )
        .fetch_optional(&mut *tx)
        .await?;
        let Some((stage, executable, local)) = row else {
            return Ok(());
        };
        ensure!(
            Path::new(&executable) == exe,
            "pending installation belongs to another executable"
        );
        let suffix = stage
            .strip_prefix(".easyapi-install-")
            .context("invalid installation directory")?;
        ensure!(
            !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_alphanumeric()),
            "invalid installation directory"
        );
        let parent = exe.parent().context("missing executable directory")?;
        let dir = parent.join(&stage);
        ensure!(
            fs::symlink_metadata(&dir)?.is_dir(),
            "invalid installation directory"
        );
        for name in ["next", "previous"] {
            ensure!(
                fs::symlink_metadata(dir.join(name))?.is_file(),
                "missing prepared installation file"
            );
        }
        if !local {
            replace_from(
                &dir.join("previous"),
                &backup(exe),
                &dir.join("backup-link"),
            )?;
        }
        replace_from(&dir.join("next"), exe, &dir.join("active-link"))?;
        if local {
            match fs::remove_file(backup(exe)) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                r => r?,
            }
        }
        File::open(parent)?.sync_all()?;
        sqlx::query("DELETE FROM system_install_switch WHERE singleton=1")
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        let _ = fs::remove_dir_all(dir);
        Ok(())
    }
}
