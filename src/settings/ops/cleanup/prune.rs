use super::{DAY, Run};
use sqlx::SqliteConnection;

const ERROR_TABLES: [&str; 4] = [
    "user_error_events",
    "ops_imported_errors",
    "monitor_imported_errors",
    "ops_unowned_count_errors",
];
const BATCH: i64 = 5000;

impl Run<'_> {
    // Callers supply fixed schema identifiers. All time and identity data are bound.
    pub(super) async fn prune(
        &self,
        table: &'static str,
        column: &'static str,
        days: i64,
    ) -> Result<u64, sqlx::Error> {
        if days < 0 {
            return Ok(0);
        }
        let mut cutoff = self.started.saturating_sub(days.saturating_mul(DAY));
        if column == "day_us" || table == "ops_metrics_daily" {
            cutoff = cutoff.div_euclid(DAY).saturating_mul(DAY);
        }
        let mut total = 0;
        let statement = format!(
            "DELETE FROM {table} WHERE id IN (SELECT id FROM {table} WHERE {column}<? ORDER BY {column},id LIMIT ?)"
        );
        loop {
            let mut tx = self.writer().await?;
            let deleted = if days == 0 {
                sqlx::query(&format!("DELETE FROM {table}"))
                    .execute(&mut *tx)
                    .await?
            } else {
                sqlx::query(&statement)
                    .bind(cutoff)
                    .bind(BATCH)
                    .execute(&mut *tx)
                    .await?
            }
            .rows_affected();
            tx.commit().await?;
            total += deleted;
            if days == 0 || deleted < BATCH as u64 {
                return Ok(total);
            }
        }
    }
    pub(super) async fn prune_errors(&self, days: i64) -> Result<u64, sqlx::Error> {
        if days < 0 {
            return Ok(0);
        }
        if days == 0 {
            let mut tx = self.writer().await?;
            let count:i64=sqlx::query_scalar("SELECT count(*) FROM (
                SELECT id FROM user_error_events UNION SELECT id FROM ops_imported_errors
                UNION SELECT id FROM monitor_imported_errors UNION SELECT id FROM ops_unowned_count_errors)")
                .fetch_one(&mut *tx).await?;
            for table in ERROR_TABLES {
                sqlx::query(&format!("DELETE FROM {table}"))
                    .execute(&mut *tx)
                    .await?;
            }
            tx.commit().await?;
            return Ok(count as u64);
        }
        let cutoff = self.started.saturating_sub(days.saturating_mul(DAY));
        let mut total = 0;
        for table in ERROR_TABLES {
            let select =
                format!("SELECT id FROM {table} WHERE created_us<? ORDER BY created_us,id LIMIT ?");
            loop {
                let mut tx = self.writer().await?;
                let ids: Vec<String> = sqlx::query_scalar(&select)
                    .bind(cutoff)
                    .bind(BATCH)
                    .fetch_all(&mut *tx)
                    .await?;
                let count = ids.len();
                if count > 0 {
                    remove_error_ids(&mut tx, &ids).await?;
                }
                tx.commit().await?;
                total += count as u64;
                if count < BATCH as usize {
                    break;
                }
            }
        }
        Ok(total)
    }
}

async fn remove_error_ids(db: &mut SqliteConnection, ids: &[String]) -> Result<(), sqlx::Error> {
    let ids = serde_json::json!(ids).to_string();
    for table in ERROR_TABLES {
        let delete = format!("DELETE FROM {table} WHERE id IN (SELECT value FROM json_each(?))");
        sqlx::query(&delete).bind(&ids).execute(&mut *db).await?;
    }
    Ok(())
}
