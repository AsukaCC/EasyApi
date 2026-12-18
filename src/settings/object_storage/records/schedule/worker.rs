use super::super::{Archive, Record, create};
use super::{Fault, Schedule, Store, load};
use chrono::{DateTime, Datelike, Months, NaiveDate, Utc};
use chrono_tz::Tz;
use sqlx::SqliteConnection;
use std::{
    collections::BTreeSet,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

impl Store {
    pub async fn run_backup_schedule(&self, zone: Tz) {
        loop {
            let elapsed = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default();
            let next = Duration::from_secs((elapsed.as_secs() / 60 + 1) * 60);
            tokio::time::sleep(next - elapsed).await;
            if self.start_scheduled_backup(zone).await.is_err() {
                self.log_warning(
                    "backup.schedule",
                    "Scheduled database backup could not start",
                );
            }
        }
    }

    async fn start_scheduled_backup(&self, zone: Tz) -> Result<(), Fault> {
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let cfg = load(&mut tx).await?;
        let now: DateTime<Utc> = SystemTime::now().into();
        if !cfg.enabled || !crate::cron::due(&cfg.cron_expr, zone, now).ok_or(Fault::Storage)? {
            return Ok(());
        }
        let minute = now.timestamp().div_euclid(60);
        let claim = sqlx::query(
            "INSERT INTO backup_schedule_runtime(singleton,last_minute) VALUES(1,?)
            ON CONFLICT(singleton) DO UPDATE SET last_minute=excluded.last_minute
            WHERE last_minute IS NULL OR last_minute < excluded.last_minute",
        )
        .bind(minute)
        .execute(&mut *tx)
        .await?;
        if claim.rows_affected() == 0 {
            return Ok(());
        }
        let (s3, record, root) =
            match create::reserve(self, &mut tx, cfg.retain_days, "scheduled").await {
                Err(Fault::ProxyFailure(_, "BACKUP_IN_PROGRESS", _)) => {
                    tx.commit().await?;
                    return Ok(());
                }
                result => result?,
            };
        tx.commit().await?;
        tokio::spawn(create::worker(
            self.clone(),
            s3,
            record,
            root,
            Some((cfg, zone)),
        ));
        Ok(())
    }
}
impl Schedule {
    pub(in super::super) async fn assign_archive(
        &self,
        db: &mut SqliteConnection,
        r: &mut Record,
        zone: Tz,
    ) -> Result<(), Fault> {
        let Some(rule) = self.monthly_archive.as_ref().filter(|c| c.enabled) else {
            return Ok(());
        };
        let zone = crate::cron::Schedule::parse(&self.cron_expr, zone)
            .ok_or(Fault::Storage)?
            .timezone();
        let today = DateTime::parse_from_rfc3339(&r.started_at)
            .map_err(|_| Fault::Storage)?
            .with_timezone(&zone)
            .date_naive();
        let previous: Option<String> = sqlx::query_scalar(
            "SELECT archive_checkpoint FROM backup_schedule_runtime WHERE singleton=1",
        )
        .fetch_one(&mut *db)
        .await?;
        let checkpoint = previous
            .as_deref()
            .map(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d"))
            .transpose()
            .map_err(|_| Fault::Storage)?;
        if checkpoint.is_some_and(|d| d >= today) {
            return Ok(());
        }
        let last_day = today
            .with_day(1)
            .and_then(|d| d.checked_add_months(Months::new(1)))
            .and_then(|d| d.pred_opt())
            .ok_or(Fault::Storage)?
            .day();
        let mut dates = BTreeSet::new();
        for d in rule
            .days
            .iter()
            .flatten()
            .copied()
            .chain(rule.include_month_end.then_some(i64::from(last_day)))
        {
            if !(1..=31).contains(&d) {
                return Err(Fault::Storage);
            }
            let date = today
                .with_day((d as u32).min(last_day))
                .ok_or(Fault::Storage)?;
            if date <= today && checkpoint.is_none_or(|c| date > c) {
                dates.insert(date.to_string());
            }
        }
        if !dates.is_empty() {
            r.monthly_archive = Some(Archive {
                dates: Some(dates.into_iter().collect()),
                retain_count: rule.retain_count,
            });
            r.expires_at.clear();
        }
        sqlx::query("UPDATE backup_schedule_runtime SET archive_checkpoint=? WHERE singleton=1")
            .bind(today.to_string())
            .execute(db)
            .await?;
        Ok(())
    }
}
