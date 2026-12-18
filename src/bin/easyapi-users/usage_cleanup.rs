use super::{archive::open_copy, stage::Stage};
use anyhow::{Context, Result, ensure};
use futures_util::TryStreamExt;
use sqlx::{Connection, PgConnection};
use std::path::Path;
use zeroize::Zeroizing;

impl Stage {
    pub(super) async fn collect_usage_cleanup(&mut self, pg: &mut PgConnection) -> Result<i64> {
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM public.usage_cleanup_tasks")
            .fetch_one(&mut *pg)
            .await?;
        self.write_frame("usage-cleanup-count", &count.to_be_bytes())?;
        let mut rows = sqlx::query_scalar::<_,String>("SELECT row_to_json(t)::text FROM
            (SELECT id,status,filters,created_by,deleted_rows,error_message,canceled_by,canceled_at,started_at,finished_at,created_at,updated_at
             FROM public.usage_cleanup_tasks ORDER BY id) t").fetch(pg);
        let mut seen = 0;
        while let Some(row) = rows
            .try_next()
            .await
            .map_err(|_| anyhow::anyhow!("cannot read source cleanup history"))?
        {
            let row = Zeroizing::new(row);
            easyapi::Store::validate_legacy_usage_cleanup(row.as_bytes())?;
            self.write_document(&format!("usage-cleanup:{seen}"), row.as_bytes())?;
            seen += 1;
        }
        ensure!(seen == count, "source cleanup history count mismatch");
        Ok(count)
    }

    pub(super) async fn install_usage_cleanup(
        &mut self,
        path: &Path,
        store: &easyapi::Store,
    ) -> Result<()> {
        let count = i64::from_be_bytes(
            self.read_frame("usage-cleanup-count")?
                .as_slice()
                .try_into()?,
        );
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let source: String =
            sqlx::query_scalar("SELECT source_id FROM legacy_usage_manifest WHERE singleton=1")
                .fetch_one(&mut *tx)
                .await?;
        ensure!(source == self.source, "cleanup history source mismatch");
        let occupied: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM usage_cleanup_tasks)")
            .fetch_one(&mut *tx)
            .await?;
        ensure!(!occupied, "candidate already has cleanup tasks");
        for n in 0..count {
            let row = self.read_document(&format!("usage-cleanup:{n}"))?;
            store
                .import_legacy_usage_cleanup(&mut tx, &source, &row)
                .await
                .context("cannot install cleanup history")?;
        }
        let saved: i64 =
            sqlx::query_scalar("SELECT count(*) FROM usage_cleanup_tasks WHERE source_id=?")
                .bind(&source)
                .fetch_one(&mut *tx)
                .await?;
        ensure!(saved == count, "installed cleanup history count mismatch");
        sqlx::query("INSERT INTO legacy_usage_cleanup_manifest(singleton,source_id,imported_tasks) VALUES(1,?,?)")
            .bind(source).bind(count).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
}
