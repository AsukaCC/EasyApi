use super::{DAY, Run, now_us};
impl Run<'_> {
    async fn aggregate_probes(&self) -> Result<(), sqlx::Error> {
        let today = self.started.div_euclid(DAY) * DAY;
        for _ in 0..35 {
            let mut tx = self.writer().await?;
            let last: Option<i64> = sqlx::query_scalar(
                "SELECT day_us FROM channel_monitor_aggregation_watermark WHERE id=1",
            )
            .fetch_optional(&mut *tx)
            .await?
            .flatten();
            let day = last.map_or(today - 30 * DAY, |v| v.saturating_add(DAY));
            if day >= today {
                return Ok(());
            }
            let next = day + DAY;
            sqlx::query(include_str!("probe_day.sql"))
                .bind(day)
                .bind(next)
                .bind(now_us())
                .execute(&mut *tx)
                .await?;
            sqlx::query("INSERT INTO channel_monitor_aggregation_watermark VALUES(1,?,?) ON CONFLICT(id) DO UPDATE SET
                day_us=excluded.day_us,updated_us=excluded.updated_us").bind(day).bind(now_us()).execute(&mut *tx).await?;
            tx.commit().await?;
        }
        Ok(())
    }
    pub(super) async fn maintain_probes(&self) {
        if self.aggregate_probes().await.is_err() {
            self.store
                .log_warning("channel_monitor", "Legacy monitor daily aggregation failed");
        }
        if self
            .prune("channel_monitor_histories", "checked_us", 30)
            .await
            .is_err()
        {
            self.store
                .log_warning("channel_monitor", "Legacy monitor history cleanup failed");
        }
        if self
            .prune("channel_monitor_daily_rollups", "day_us", 30)
            .await
            .is_err()
        {
            self.store.log_warning(
                "channel_monitor",
                "Legacy monitor daily rollup cleanup failed",
            );
        }
    }
}
