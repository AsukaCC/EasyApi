use super::{archive::open_copy, cleanup_replays::Confirmation, stage::Stage};
use anyhow::{Result, ensure};
use sqlx::Connection;
use std::path::Path;

#[derive(serde::Serialize, sqlx::FromRow)]
pub(super) struct Audit {
    succeeded_with_result: i64,
    succeeded_without_result: i64,
    processing: i64,
    failed_retryable: i64,
}

impl Stage {
    pub(super) async fn install_account_import_replays(&mut self, path: &Path) -> Result<()> {
        let count = i64::from_be_bytes(
            self.read_frame("account-import-count")?
                .as_slice()
                .try_into()?,
        );
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let source: String =
            sqlx::query_scalar("SELECT source_id FROM legacy_usage_manifest WHERE singleton=1")
                .fetch_one(&mut *tx)
                .await?;
        ensure!(
            source == self.source,
            "account import receipt source mismatch"
        );
        for n in 0..count {
            let row: Confirmation =
                serde_json::from_slice(&self.read_document(&format!("account-import:{n}"))?)
                    .map_err(|_| anyhow::anyhow!("invalid staged account import receipt"))?;
            let outcome = row.response;
            let verified: bool = sqlx::query_scalar("INSERT INTO legacy_account_import_receipts(scope,key_hash,fingerprint,status,locked_us,expires_us,outcome)
                VALUES(?1,?2,?3,?4,?5,?6,?7) RETURNING scope=?1 AND key_hash=?2 AND fingerprint=?3 AND status=?4 AND locked_us IS ?5 AND expires_us=?6 AND outcome IS ?7")
                .bind(row.scope).bind(row.key_hash).bind(row.fingerprint).bind(row.status)
                .bind(row.locked_us).bind(row.expires_us).bind(outcome).fetch_one(&mut *tx).await?;
            ensure!(verified, "account import receipt readback differs");
        }
        let audit: Audit = sqlx::query_as(
            "SELECT count(*) FILTER (WHERE status='succeeded' AND outcome IS NOT NULL) AS succeeded_with_result,
                    count(*) FILTER (WHERE status='succeeded' AND outcome IS NULL) AS succeeded_without_result,
                    count(*) FILTER (WHERE status='processing') AS processing,
                    count(*) FILTER (WHERE status='failed_retryable') AS failed_retryable
             FROM legacy_account_import_receipts",
        )
        .fetch_one(&mut *tx)
        .await?;
        ensure!(
            audit.succeeded_with_result
                + audit.succeeded_without_result
                + audit.processing
                + audit.failed_retryable
                == count,
            "account import receipt count differs"
        );
        tx.commit().await?;
        self.account_import_replay_audit = Some(audit);
        db.close().await?;
        Ok(())
    }
}
