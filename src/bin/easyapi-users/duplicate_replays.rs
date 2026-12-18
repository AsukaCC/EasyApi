use super::{archive::open_copy, cleanup_replays::Confirmation, stage::Stage};
use anyhow::{Context, Result, ensure};
use sqlx::Connection;
use std::path::Path;

pub(super) enum DuplicateEntity {
    Account,
    Group,
}

impl Stage {
    pub(super) async fn install_duplicate_replays(
        &mut self,
        entity: DuplicateEntity,
        path: &Path,
        store: &easyapi::Store,
    ) -> Result<()> {
        let (prefix, table) = match entity {
            DuplicateEntity::Account => (
                "account-duplicate-receipt",
                "legacy_account_duplicate_receipts",
            ),
            DuplicateEntity::Group => ("group-duplicate", "legacy_group_duplicate_receipts"),
        };
        let count = i64::from_be_bytes(
            self.read_frame(&format!("{prefix}-count"))?
                .as_slice()
                .try_into()?,
        );
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let source: String =
            sqlx::query_scalar("SELECT source_id FROM legacy_usage_manifest WHERE singleton=1")
                .fetch_one(&mut *tx)
                .await?;
        ensure!(source == self.source, "duplicate receipt source mismatch");
        let insert = format!("INSERT INTO {table}(scope,key_hash,fingerprint,status,locked_us,expires_us,envelope)
            VALUES(?1,?2,?3,?4,?5,?6,?7) RETURNING scope=?1 AND key_hash=?2 AND fingerprint=?3 AND status=?4 AND locked_us IS ?5 AND expires_us=?6 AND envelope IS ?7");
        for n in 0..count {
            let row: Confirmation =
                serde_json::from_slice(&self.read_document(&format!("{prefix}:{n}"))?)
                    .ok()
                    .context("invalid staged duplicate receipt")?;
            let blob = match (row.response, &entity) {
                (Some(body), DuplicateEntity::Account) => {
                    Some(store.seal_account_duplicate_confirmation(
                        &row.scope,
                        &row.key_hash,
                        &row.fingerprint,
                        &body,
                    )?)
                }
                (Some(body), DuplicateEntity::Group) => store.protect_group_duplicate_receipt(
                    &row.scope,
                    &row.key_hash,
                    &row.fingerprint,
                    &body,
                )?,
                (None, _) => None,
            };
            let matches: bool = sqlx::query_scalar(&insert)
                .bind(&row.scope)
                .bind(&row.key_hash)
                .bind(&row.fingerprint)
                .bind(&row.status)
                .bind(row.locked_us)
                .bind(row.expires_us)
                .bind(blob)
                .fetch_one(&mut *tx)
                .await?;
            ensure!(matches, "duplicate receipt differs");
        }
        let total: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM {table}"))
            .fetch_one(&mut *tx)
            .await?;
        ensure!(total == count, "duplicate receipt count differs");
        tx.commit().await?;
        Ok(())
    }
}
