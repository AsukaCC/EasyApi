use super::{archive::open_copy, receipt_table::ReceiptTable, stage::Stage};
use anyhow::{Result, ensure};
use sqlx::{Connection, PgConnection};
use std::path::Path;

const COUNT: &str = "platform-quota-count";
const QUOTAS: ReceiptTable = ReceiptTable {
    name: "user_platform_quotas",
    frame: "platform-quota",
    schema_error: "unexpected user platform quota schema",
    columns: &[
        ("id", "id", "uuid", false),
        ("user_id", "user_id", "uuid", false),
        ("platform", "platform", "varchar", false),
        ("daily_limit_usd", "daily_limit_usd", "numeric", true),
        ("weekly_limit_usd", "weekly_limit_usd", "numeric", true),
        ("monthly_limit_usd", "monthly_limit_usd", "numeric", true),
        ("daily_usage_usd", "daily_usage_usd", "numeric", false),
        ("weekly_usage_usd", "weekly_usage_usd", "numeric", false),
        ("monthly_usage_usd", "monthly_usage_usd", "numeric", false),
        (
            "daily_window_start",
            "daily_window_start",
            "timestamptz",
            true,
        ),
        (
            "weekly_window_start",
            "weekly_window_start",
            "timestamptz",
            true,
        ),
        (
            "monthly_window_start",
            "monthly_window_start",
            "timestamptz",
            true,
        ),
        ("created_at", "created_at", "timestamptz", false),
        ("updated_at", "updated_at", "timestamptz", false),
        ("deleted_at", "deleted_at", "timestamptz", true),
    ],
};

impl Stage {
    pub(super) async fn collect_platform_quotas(
        &mut self,
        pg: &mut PgConnection,
        count: i64,
    ) -> Result<()> {
        QUOTAS.check(pg).await?;
        self.write_frame(COUNT, &count.to_be_bytes())?;
        QUOTAS.collect(pg, self, count).await
    }

    pub(super) async fn install_platform_quotas(&mut self, path: &Path) -> Result<()> {
        let count = i64::from_be_bytes(self.read_frame(COUNT)?.as_slice().try_into()?);
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        QUOTAS.install(&mut tx, self, count).await?;
        let result = sqlx::query(
            "INSERT INTO legacy_platform_quota_manifest(singleton,source_id,records)
            SELECT 1,?,? WHERE (SELECT count(*) FROM user_platform_quotas)=?",
        )
        .bind(&self.source)
        .bind(count)
        .bind(count)
        .execute(&mut *tx)
        .await?;
        ensure!(
            result.rows_affected() == 1,
            "platform quota destination count mismatch"
        );
        tx.commit().await?;
        Ok(())
    }
}
