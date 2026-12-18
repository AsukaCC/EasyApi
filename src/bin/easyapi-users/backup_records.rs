use super::{archive::open_copy, stage::Stage};
use anyhow::{Context, Result, ensure};
use futures_util::TryStreamExt;
use sqlx::{Connection, PgConnection};
use std::path::Path;
use zeroize::Zeroizing;

impl Stage {
    pub(super) async fn collect_backup_records(&mut self, pg: &mut PgConnection) -> Result<i64> {
        let expected:i64=sqlx::query_scalar("SELECT coalesce((SELECT json_array_length(CASE WHEN value='' OR trim(value)='null' THEN '[]'::json ELSE value::json END) FROM public.settings WHERE key='backup_records'),0)::bigint")
            .fetch_one(&mut *pg).await.context("cannot count source backup catalog")?;
        self.write_frame("backup-record-count", &expected.to_be_bytes())?;
        let schedule: Option<String> = sqlx::query_scalar(
            "SELECT value FROM public.settings WHERE key='backup_schedule' AND value<>''",
        )
        .fetch_optional(&mut *pg)
        .await?;
        let cfg = schedule
            .as_deref()
            .map(easyapi::Store::project_backup_schedule)
            .transpose()?;
        self.write_document("backup-schedule", cfg.as_deref().unwrap_or("").as_bytes())?;
        let checkpoint: Option<String> = sqlx::query_scalar("SELECT value FROM public.settings WHERE key='backup_monthly_archive_checkpoint' AND value<>''").fetch_optional(&mut *pg).await?;
        if let Some(date) = &checkpoint {
            let parsed = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d")
                .map_err(|_| anyhow::anyhow!("invalid archive checkpoint"))?;
            ensure!(parsed.to_string() == *date, "invalid archive checkpoint");
        }
        self.write_document(
            "backup-archive-checkpoint",
            checkpoint.as_deref().unwrap_or("").as_bytes(),
        )?;
        let mut rows=sqlx::query_scalar::<_,String>(
            "SELECT item::text FROM public.settings,
             LATERAL json_array_elements(CASE WHEN value='' OR trim(value)='null' THEN '[]'::json ELSE value::json END) WITH ORDINALITY AS r(item,n)
             WHERE key='backup_records' ORDER BY n"
        ).fetch(pg);
        let mut ids = std::collections::HashSet::new();
        let mut count = 0_i64;
        while let Some(row) = rows
            .try_next()
            .await
            .map_err(|_| anyhow::anyhow!("cannot read source backup catalog"))?
        {
            let row = Zeroizing::new(row);
            let (id, metadata) = easyapi::Store::project_backup_record(row.as_bytes())?;
            ensure!(ids.insert(id), "duplicate source backup record ID");
            self.write_document(&format!("backup-record:{count}"), metadata.as_bytes())?;
            count += 1;
        }
        ensure!(count == expected, "source backup count mismatch");
        Ok(count)
    }
    pub(super) async fn install_backup_records(
        &mut self,
        path: &Path,
        store: &easyapi::Store,
    ) -> Result<()> {
        let count = i64::from_be_bytes(
            self.read_frame("backup-record-count")?
                .as_slice()
                .try_into()?,
        );
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let existing: i64 = sqlx::query_scalar("SELECT count(*) FROM backup_records")
            .fetch_one(&mut *tx)
            .await?;
        ensure!(existing == 0, "candidate already contains backup records");
        let schedule = self.read_document("backup-schedule")?;
        if !schedule.is_empty() {
            let text = std::str::from_utf8(&schedule)?;
            let saved: String = sqlx::query_scalar(
                "INSERT INTO backup_schedule(singleton,config) VALUES(1,?) RETURNING config",
            )
            .bind(text)
            .fetch_one(&mut *tx)
            .await?;
            ensure!(saved == text, "backup schedule readback mismatch");
        }
        let checkpoint = self.read_document("backup-archive-checkpoint")?;
        if !checkpoint.is_empty() {
            let value = std::str::from_utf8(&checkpoint)?;
            let saved:String=sqlx::query_scalar("INSERT INTO backup_schedule_runtime(singleton,archive_checkpoint) VALUES(1,?) RETURNING archive_checkpoint")
                .bind(value).fetch_one(&mut *tx).await?;
            ensure!(saved == value, "archive checkpoint readback mismatch");
        }
        for i in 0..count {
            let bytes = self.read_document(&format!("backup-record:{i}"))?;
            store.import_backup_record(&mut tx, &bytes).await?;
        }
        let saved: i64 = sqlx::query_scalar("SELECT count(*) FROM backup_records")
            .fetch_one(&mut *tx)
            .await?;
        ensure!(saved == count, "backup record count mismatch");
        tx.commit().await?;
        Ok(())
    }
}
