use super::{archive::open_copy, receipt_table::ReceiptTable, stage::Stage};
use anyhow::{Context, Result, ensure};
use sqlx::{Connection, PgConnection};
use std::path::Path;

const KEYS: ReceiptTable = ReceiptTable {
    name: "scoped_admin_api_keys",
    frame: "scoped-admin-key",
    schema_error: "unexpected scoped admin key schema",
    columns: &[
        ("id", "id", "varchar", false),
        ("name", "name", "varchar", false),
        ("description", "description", "text", false),
        ("key_prefix", "key_prefix", "varchar", false),
        ("key_hash", "key_hash", "varchar", false),
        ("enabled", "enabled", "bool", false),
        ("expires_at", "expires_us", "timestamptz", true),
        ("allowed_ips", "allowed_ips", "jsonb", false),
        ("policy", "policy", "jsonb", false),
        ("created_by", "created_by", "uuid", false),
        ("created_at", "created_us", "timestamptz", false),
        ("updated_at", "updated_us", "timestamptz", false),
        ("last_used_at", "last_used_us", "timestamptz", true),
        ("last_used_ip", "last_used_ip", "varchar", false),
        ("revoked_at", "revoked_us", "timestamptz", true),
        ("deleted_at", "deleted_us", "timestamptz", true),
    ],
};
impl Stage {
    pub(super) async fn install_global_admin_key(
        &mut self,
        path: &Path,
        store: &easyapi::Store,
    ) -> Result<()> {
        let frame = self.read_frame("admin_api_key")?;
        let raw = match frame.as_slice() {
            b"\0" | b"\0\0" => "",
            bytes => std::str::from_utf8(bytes).context("invalid global administrator key text")?,
        };
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        store
            .import_legacy_global_admin_key(&mut tx, &self.source, raw)
            .await?;
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }

    pub(super) async fn collect_scoped_keys(
        &mut self,
        pg: &mut PgConnection,
        count: i64,
    ) -> Result<()> {
        KEYS.check(pg).await?;
        self.write_frame(KEYS.name, &count.to_be_bytes())?;
        KEYS.collect(pg, self, count).await
    }
    pub(super) async fn install_scoped_keys(&mut self, path: &Path) -> Result<()> {
        self.install_counted_table(path, &KEYS).await
    }

    pub(super) async fn install_counted_table(
        &mut self,
        path: &Path,
        table: &ReceiptTable<'_>,
    ) -> Result<()> {
        let count = i64::from_be_bytes(self.read_frame(table.name)?.as_slice().try_into()?);
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        table.install(&mut tx, self, count).await?;
        let actual: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM {}", table.name))
            .fetch_one(&mut *tx)
            .await?;
        ensure!(
            actual == count,
            "candidate row count mismatch for {}",
            table.name
        );
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }
}
