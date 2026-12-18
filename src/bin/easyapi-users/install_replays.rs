use super::{archive::open_copy, cleanup_replays::Confirmation, stage::Stage};
use anyhow::{Result, ensure};
use easyapi::Store;
use sqlx::Connection;
use std::path::Path;

impl Stage {
    pub(super) async fn install_system_release_replays(
        &mut self,
        path: &Path,
        store: &Store,
    ) -> Result<()> {
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let source: String =
            sqlx::query_scalar("SELECT source_id FROM legacy_restart_manifest WHERE singleton=1")
                .fetch_one(&mut *tx)
                .await?;
        ensure!(
            source == self.source,
            "system installation receipt source mismatch"
        );
        let mut expected = 0;
        for op in ["update", "rollback"] {
            let count = i64::from_be_bytes(
                self.read_frame(&format!("system-{op}-count"))?
                    .as_slice()
                    .try_into()?,
            );
            let mut unreadable = 0;
            for n in 0..count {
                let row: Confirmation =
                    serde_json::from_slice(&self.read_document(&format!("system-{op}:{n}"))?)
                        .map_err(|_| anyhow::anyhow!("invalid staged installation receipt"))?;
                let blob = match row.response.as_deref() {
                    Some(raw) => store.protect_legacy_install_confirmation(
                        op,
                        &row.scope,
                        &row.key_hash,
                        &row.fingerprint,
                        raw,
                    )?,
                    None => None,
                };
                if row.status == "succeeded" && blob.is_none() {
                    unreadable += 1;
                }
                sqlx::query("INSERT INTO system_install_receipts(scope,key_hash,fingerprint,status,locked_us,expires_us,envelope)
                    VALUES(?,?,?,?,?,?,?)")
                    .bind(&row.scope).bind(&row.key_hash).bind(&row.fingerprint).bind(&row.status)
                    .bind(row.locked_us).bind(row.expires_us).bind(&blob).execute(&mut *tx).await?;
                let matches:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM system_install_receipts
                    WHERE scope=? AND key_hash=? AND fingerprint=? AND status=? AND locked_us IS ? AND expires_us=? AND envelope IS ?)")
                    .bind(&row.scope).bind(&row.key_hash).bind(&row.fingerprint).bind(&row.status)
                    .bind(row.locked_us).bind(row.expires_us).bind(&blob).fetch_one(&mut *tx).await?;
                ensure!(matches, "system installation receipt reconciliation failed");
            }
            sqlx::query("INSERT INTO legacy_system_install_manifest(operation,source_id,receipts,unreadable_successes) VALUES(?,?,?,?)")
                .bind(op).bind(&source).bind(count).bind(unreadable).execute(&mut *tx).await?;
            expected += count;
        }
        let saved: i64 = sqlx::query_scalar("SELECT count(*) FROM system_install_receipts")
            .fetch_one(&mut *tx)
            .await?;
        ensure!(
            saved == expected,
            "candidate system installation receipt count mismatch"
        );
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }
}
