use super::{archive::open_copy, receipt_table::ReceiptTable, stage::Stage};
use anyhow::{Result, ensure};
use sqlx::{Connection, PgConnection};
use std::path::Path;

const GRANTS: ReceiptTable = ReceiptTable {
    name: "user_provider_default_grants",
    frame: "provider-default-grant",
    schema_error: "unexpected provider grant receipt schema",
    columns: &[
        ("id", "id", "uuid", false),
        ("user_id", "user_id", "uuid", false),
        ("provider_type", "provider_type", "varchar", false),
        ("grant_reason", "grant_reason", "varchar", false),
        ("granted_at", "granted_us", "timestamptz", false),
        ("created_at", "created_us", "timestamptz", false),
    ],
};
const COUNT: &str = "provider-default-grant-count";

impl Stage {
    pub(super) async fn collect_provider_grants(
        &mut self,
        pg: &mut PgConnection,
        count: i64,
    ) -> Result<()> {
        GRANTS.check(pg).await?;
        self.write_frame(COUNT, &count.to_be_bytes())?;
        GRANTS.collect(pg, self, count).await
    }
    pub(super) async fn install_provider_grants(&mut self, path: &Path) -> Result<()> {
        let count = i64::from_be_bytes(self.read_frame(COUNT)?.as_slice().try_into()?);
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        GRANTS.install(&mut tx, self, count).await?;
        let rows = sqlx::query(
            "INSERT INTO legacy_provider_grant_manifest(singleton,source_id,records)
            SELECT 1,?,? WHERE (SELECT count(*) FROM user_provider_default_grants)=?",
        )
        .bind(&self.source)
        .bind(count)
        .bind(count)
        .execute(&mut *tx)
        .await?;
        ensure!(
            rows.rows_affected() == 1,
            "provider grant receipt count mismatch"
        );
        tx.commit().await?;
        Ok(())
    }
}
