use super::{Fault, repo};
use crate::{Store, usage_history::wall};
use chrono::{DateTime, Days, Utc};
use chrono_tz::Tz;
use std::time::{Duration, SystemTime};

impl Store {
    pub async fn run_moderation_cleanup(&self, zone: Tz) {
        tokio::time::sleep(Duration::from_secs(300)).await;
        loop {
            let result = tokio::time::timeout(
                Duration::from_secs(1800),
                self.clean_moderation_logs(zone, DateTime::from(SystemTime::now())),
            )
            .await;
            if !matches!(result, Ok(Ok(()))) {
                self.log_warning(
                    "content_moderation.cleanup",
                    "Could not clean expired moderation logs",
                );
            }
            tokio::time::sleep(Duration::from_secs(86400)).await;
        }
    }
    async fn clean_moderation_logs(&self, zone: Tz, now: DateTime<Utc>) -> Result<(), Fault> {
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let config = repo::load(self, &mut tx).await?;
        let mut removed = [0; 2];
        for (index, days) in [
            config.policy.non_hit_retention_days,
            config.policy.hit_retention_days,
        ]
        .into_iter()
        .enumerate()
        {
            let before = now
                .with_timezone(&zone)
                .naive_local()
                .checked_sub_days(Days::new(days as u64))
                .ok_or(Fault::Storage)?;
            removed[index] =
                sqlx::query("DELETE FROM content_moderation_logs WHERE flagged=? AND created_us<?")
                    .bind(index != 0)
                    .bind(wall(before, zone))
                    .execute(&mut *tx)
                    .await?
                    .rows_affected();
        }
        tx.commit().await?;
        self.13.cleaned(
            DateTime::from_timestamp(DateTime::<Utc>::from(SystemTime::now()).timestamp(), 0)
                .ok_or(Fault::Storage)?,
            removed[1],
            removed[0],
        );
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn cleanup_obeys_independent_calendar_cutoffs_and_keeps_boundary() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("app.sqlite")).await.unwrap();
        let now = DateTime::parse_from_rfc3339("2026-03-10T14:00:00Z")
            .unwrap()
            .to_utc();
        let zone = chrono_tz::America::New_York;
        for (flagged, boundary) in [
            (true, "2025-09-11T14:00:00Z"),
            (false, "2026-03-07T15:00:00Z"),
        ] {
            let start = DateTime::parse_from_rfc3339(boundary)
                .unwrap()
                .timestamp_micros();
            for t in [start - 1, start] {
                sqlx::query("INSERT INTO content_moderation_logs(id,endpoint,action,flagged,auto_banned,created_us,detail) VALUES(?,'','',?,0,?,'{}')").bind(t.to_string()).bind(flagged).bind(t).execute(&store.0).await.unwrap();
            }
        }
        assert!(store.clean_moderation_logs(zone, now).await.is_ok());
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM content_moderation_logs")
                .fetch_one(&store.0)
                .await
                .unwrap(),
            2
        );
        let state = store
            .13
            .status(&super::super::config::Config::default().policy);
        assert_eq!(state["last_cleanup_deleted_hit"], 1);
        assert_eq!(state["last_cleanup_deleted_non_hit"], 1);
    }
}
