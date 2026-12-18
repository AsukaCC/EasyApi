use super::{archive::open_copy, cleanup_replays::Confirmation, stage::Stage};
use anyhow::{Result, ensure};
use easyapi::Store;
use sqlx::Connection;
use std::path::Path;

#[derive(serde::Serialize, sqlx::FromRow)]
pub(super) struct Audit {
    replayable: i64,
    unreadable: i64,
    processing: i64,
    failed_retryable: i64,
}

impl Stage {
    pub(super) async fn install_balance_replays(
        &mut self,
        path: &Path,
        store: &Store,
    ) -> Result<()> {
        let count = i64::from_be_bytes(
            self.read_frame("admin-balance-count")?
                .as_slice()
                .try_into()?,
        );
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        for n in 0..count {
            let row: Confirmation =
                serde_json::from_slice(&self.read_document(&format!("admin-balance:{n}"))?)
                    .map_err(|_| anyhow::anyhow!("invalid staged wallet adjustment receipt"))?;
            let envelope = row
                .response
                .as_deref()
                .map(|raw| {
                    store.seal_balance_confirmation(
                        &row.scope,
                        &row.key_hash,
                        &row.fingerprint,
                        raw,
                    )
                })
                .transpose()?;
            let verified: bool = sqlx::query_scalar(
                "INSERT INTO legacy_admin_balance_receipts(scope,key_hash,fingerprint,status,locked_us,expires_us,envelope)
                 VALUES(?1,?2,?3,?4,?5,?6,?7)
                 RETURNING scope=?1 AND key_hash=?2 AND fingerprint=?3 AND status=?4 AND locked_us IS ?5 AND expires_us=?6 AND envelope IS ?7"
            ).bind(row.scope).bind(row.key_hash).bind(row.fingerprint).bind(row.status).bind(row.locked_us)
                .bind(row.expires_us).bind(envelope).fetch_one(&mut *tx).await?;
            ensure!(verified, "wallet adjustment receipt mismatch");
        }
        let stamped = sqlx::query("INSERT INTO legacy_admin_balance_manifest(singleton,source_id,records) SELECT singleton,source_id,?1 FROM legacy_grant_manifest WHERE singleton=1 AND source_id=?2 AND ?1=(SELECT count(*) FROM legacy_admin_balance_receipts)")
            .bind(count).bind(&self.source).execute(&mut *tx).await?;
        ensure!(
            stamped.rows_affected() == 1,
            "wallet adjustment receipt source or count mismatch"
        );
        let audit: Audit = sqlx::query_as(
            "SELECT count(*) FILTER (WHERE status='succeeded' AND envelope IS NOT NULL) AS replayable,
                    count(*) FILTER (WHERE status='succeeded' AND envelope IS NULL) AS unreadable,
                    count(*) FILTER (WHERE status='processing') AS processing,
                    count(*) FILTER (WHERE status='failed_retryable') AS failed_retryable
             FROM legacy_admin_balance_receipts")
            .fetch_one(&mut *tx).await?;
        ensure!(
            audit.replayable + audit.unreadable + audit.processing + audit.failed_retryable
                == count,
            "wallet adjustment receipt status count mismatch"
        );
        tx.commit().await?;
        self.admin_balance_replay_audit = Some(audit);
        db.close().await?;
        Ok(())
    }
}
