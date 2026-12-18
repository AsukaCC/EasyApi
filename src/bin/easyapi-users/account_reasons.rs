use super::{
    archive::open_copy,
    stage::{MAX_ROW, Stage},
};
use anyhow::{Context, Result, ensure};
use easyapi::Store;
use futures_util::TryStreamExt;
use sqlx::{Connection, PgConnection};
use std::path::Path;
use uuid::Uuid;
use zeroize::Zeroizing;

const PRESENT: &str =
    "coalesce(error_message,'')<>'' OR coalesce(temp_unschedulable_reason,'')<>''";

impl Stage {
    pub(super) async fn collect_account_reasons(&mut self, pg: &mut PgConnection) -> Result<()> {
        let count: i64 = sqlx::query_scalar(&format!(
            "SELECT count(*) FROM public.accounts WHERE {PRESENT}"
        ))
        .fetch_one(&mut *pg)
        .await?;
        self.write_frame("account-reason-count", &count.to_be_bytes())?;
        let sql=format!("SELECT CASE WHEN octet_length(doc)<=$1 THEN doc END FROM
          (SELECT id,json_build_array(id,coalesce(error_message,''),coalesce(temp_unschedulable_reason,''))::text doc
           FROM public.accounts WHERE {PRESENT}) s ORDER BY id");
        let mut rows = sqlx::query_scalar::<_, Option<String>>(&sql)
            .bind(MAX_ROW as i32)
            .fetch(pg);
        let mut n = 0;
        while let Some(row) = rows.try_next().await? {
            let raw = Zeroizing::new(row.context("account reasons exceed migration row bound")?);
            self.write_frame(&format!("account-reason:{n}"), raw.as_bytes())?;
            n += 1;
        }
        ensure!(n == count, "account reason source count mismatch");
        Ok(())
    }

    pub(super) async fn install_account_reasons(
        &mut self,
        path: &Path,
        store: &Store,
    ) -> Result<()> {
        let count = i64::from_be_bytes(
            self.read_frame("account-reason-count")?
                .as_slice()
                .try_into()?,
        );
        let source = Uuid::parse_str(&self.source)?;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        for i in 0..count {
            let frame = self.read_frame(&format!("account-reason:{i}"))?;
            let (account, error, reason): (Uuid, String, String) =
                serde_json::from_slice(&frame)
                    .map_err(|_| anyhow::anyhow!("invalid account reason frame"))?;
            store
                .archive_account_reasons(&mut tx, source, account, &error, &reason)
                .await?;
        }
        let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM legacy_account_reasons")
            .fetch_one(&mut *tx)
            .await?;
        ensure!(stored == count, "account reason destination count mismatch");
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }
}
