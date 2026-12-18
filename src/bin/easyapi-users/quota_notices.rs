use super::{
    archive::open_copy,
    notice_emails::{Recipient, recipients},
    stage::{MAX_ROW, Stage},
};
use anyhow::{Context, Result, ensure};
use sqlx::{Connection, PgConnection, SqliteConnection};
use std::path::Path;

const ENABLED: &str = "account_quota_notify_enabled";
const EMAILS: &str = "account_quota_notify_emails";

impl Stage {
    pub(super) async fn collect_quota_notices(&mut self, pg: &mut PgConnection) -> Result<()> {
        self.collect_setting(pg, ENABLED).await?;
        let row: Option<Option<String>> = sqlx::query_scalar(
            "SELECT CASE WHEN octet_length(value)<=$2 THEN value END FROM public.settings WHERE key=$1"
        ).bind(EMAILS).bind(MAX_ROW as i32).fetch_optional(pg).await?;
        let raw = row
            .map(|v| v.context("account quota notification setting exceeds migration bound"))
            .transpose()?
            .unwrap_or_default();
        ensure!(
            recipients(&raw).is_some(),
            "invalid account quota notification recipients"
        );
        self.write_frame(
            EMAILS,
            if raw.is_empty() {
                b"[]"
            } else {
                raw.as_bytes()
            },
        )
    }

    pub(super) async fn install_quota_notices(&mut self, path: &Path) -> Result<()> {
        let enabled = self.read_frame(ENABLED)?.as_slice() == b"true";
        let raw = self.read_frame(EMAILS)?;
        let entries = recipients(std::str::from_utf8(&raw)?)
            .context("invalid account quota notification recipients")?;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        install(&mut tx, enabled, &entries).await?;
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }
}

async fn install(db: &mut SqliteConnection, enabled: bool, entries: &[Recipient]) -> Result<()> {
    let (before, raw): (bool,String) = sqlx::query_as("SELECT account_quota_notify_enabled,account_quota_notify_emails FROM panel_settings WHERE singleton=1")
        .fetch_one(&mut *db).await?;
    let existing = serde_json::from_str::<Vec<Recipient>>(&raw)
        .ok()
        .context("invalid candidate account quota notification recipients")?;
    if before == enabled && existing == entries {
        return Ok(());
    }
    ensure!(
        !before && existing.is_empty(),
        "candidate account quota notification settings conflict"
    );
    let canonical = serde_json::to_string(entries)?;
    sqlx::query("UPDATE panel_settings SET account_quota_notify_enabled=?,account_quota_notify_emails=? WHERE singleton=1")
        .bind(enabled).bind(&canonical).execute(&mut *db).await?;
    let actual:(bool,String)=sqlx::query_as("SELECT account_quota_notify_enabled,account_quota_notify_emails FROM panel_settings WHERE singleton=1")
        .fetch_one(db).await?;
    ensure!(
        actual == (enabled, canonical),
        "account quota notification settings readback mismatch"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn identical_candidate_is_reusable_and_conflicts_preserve_both_fields() {
        let mut db = SqliteConnection::connect("sqlite::memory:").await.unwrap();
        sqlx::query("CREATE TABLE panel_settings(singleton INTEGER PRIMARY KEY, account_quota_notify_enabled INTEGER,account_quota_notify_emails TEXT)").execute(&mut db).await.unwrap();
        sqlx::query("INSERT INTO panel_settings VALUES(1,0,'[]')")
            .execute(&mut db)
            .await
            .unwrap();
        let entries = recipients(r#"[{"email":"one@example.test","verified":true}]"#).unwrap();
        for _ in 0..2 {
            let mut tx = db.begin().await.unwrap();
            install(&mut tx, true, &entries).await.unwrap();
            tx.commit().await.unwrap();
        }
        let mut tx = db.begin().await.unwrap();
        assert!(install(&mut tx, false, &[]).await.is_err());
        tx.rollback().await.unwrap();
        let actual: (bool, String) = sqlx::query_as(
            "SELECT account_quota_notify_enabled,account_quota_notify_emails FROM panel_settings",
        )
        .fetch_one(&mut db)
        .await
        .unwrap();
        assert!(actual.0 && actual.1 == serde_json::to_string(&entries).unwrap());
    }
}
