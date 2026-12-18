use super::{
    Error, INCOMPLETE, Result, Store, Tz, UsageDay, local_time, midnight, point_number, repo,
};
use chrono::{DateTime, NaiveDate, TimeZone};
use futures_util::TryStreamExt;
use sqlx::SqliteConnection;
use std::{
    collections::BTreeMap,
    time::{Duration, SystemTime},
};

pub(in crate::usage_history::admin) struct Tables {
    state: &'static str,
    pub(super) buckets: &'static str,
    archive: bool,
}

impl Tables {
    pub(in crate::usage_history::admin) fn new(archive: bool) -> Self {
        if archive {
            Self {
                archive,
                state: "legacy_group_rollup_state",
                buckets: "legacy_group_daily_rollups",
            }
        } else {
            Self {
                archive,
                state: "native_group_rollup_state",
                buckets: "native_group_daily_rollups",
            }
        }
    }
    pub(super) async fn boundary(
        &self,
        db: &mut SqliteConnection,
    ) -> Result<(Option<String>, Option<i64>, Option<String>)> {
        let join = if self.archive {
            " JOIN legacy_usage_manifest USING(singleton,source_id)"
        } else {
            ""
        };
        let sql = format!(
            "SELECT closed_before,retained_us,timezone_name FROM {}{join} WHERE singleton=1",
            self.state
        );
        sqlx::query_as(&sql)
            .fetch_optional(db)
            .await?
            .ok_or(INCOMPLETE)
    }
    pub(in crate::usage_history::admin) async fn invalidate(
        &self,
        db: &mut SqliteConnection,
        at: i64,
        zone: Tz,
    ) -> Result<()> {
        let day = date(at, zone)?;
        sqlx::query(&format!("UPDATE {} SET closed_before=min(closed_before,?) WHERE singleton=1 AND closed_before IS NOT NULL",self.state))
            .bind(day.to_string()).execute(db).await?;
        Ok(())
    }

    async fn advance(&self, db: &mut SqliteConnection, today: UsageDay, zone: Tz) -> Result<bool> {
        let (closed, _, saved_zone) = self.boundary(db).await?;
        let closed = closed
            .filter(|_| saved_zone.as_deref() == Some(zone.name()))
            .map(|v| v.parse::<NaiveDate>())
            .transpose()
            .map_err(|_| Error::Storage)?;
        if closed == Some(today.date) {
            return Ok(false);
        }
        if closed.is_some_and(|d| d > today.date) {
            return Err(Error::Storage);
        }
        let raw = repo::table(self.archive);
        let retained: Option<i64> =
            sqlx::query_scalar(&format!("SELECT min(measured_us) FROM {raw}"))
                .fetch_one(&mut *db)
                .await?;
        let retained = retained.unwrap_or(today.start_us);
        let first = date(retained, zone)?;
        let start = closed.map_or(first, |d| d.max(first));
        // A resumed cutoff can fall inside a fold or a gap. Read all
        // occurrences of its local date while retaining earlier published sums.
        let lo = if start == first {
            retained
        } else {
            first_in_day(start, zone)?
        };
        let next: Option<i64> = sqlx::query_scalar(&format!(
            "SELECT min(measured_us) FROM {raw} WHERE measured_us>=? AND measured_us<? AND group_id IS NOT NULL"
        )).bind(lo).bind(today.start_us).fetch_one(&mut *db).await?;
        let mut end = today.date;
        if let Some(us) = next {
            // Do not split a batch at a repeated or missing midnight. A clock
            // change can put the first receipt on the day before the cursor.
            end = date(us, zone)?
                .max(start)
                .succ_opt()
                .ok_or(Error::Storage)?
                .min(today.date);
            while end < today.date && !unique_midnight(end, zone)? {
                end = end.succ_opt().ok_or(Error::Storage)?;
            }
        }
        sqlx::query(&format!("DELETE FROM {} WHERE bucket_date<?1 OR (bucket_date>=?2 AND bucket_date<?3) OR bucket_date>=?4",self.buckets))
            .bind(first.to_string()).bind(start.to_string()).bind(end.to_string()).bind(today.date.to_string()).execute(&mut *db).await?;
        if let Some(first_usage) = next {
            let sql = format!(
                "SELECT measured_us,group_id,actual_cost FROM {raw} WHERE group_id IS NOT NULL AND measured_us>=? AND measured_us<?"
            );
            let mut rows = sqlx::query_as::<_, (i64, String, String)>(&sql)
                .bind(first_usage)
                .bind(if end == today.date {
                    today.start_us
                } else {
                    midnight(end, zone)
                })
                .fetch(&mut *db);
            let mut totals = BTreeMap::<(NaiveDate, String), i128>::new();
            while let Some((at, group, amount)) = rows.try_next().await? {
                let bucket = date(at, zone)?;
                // Some clocks roll back past midnight into the previous date.
                if bucket < start {
                    continue;
                }
                let total = totals.entry((bucket, group)).or_default();
                *total = total
                    .checked_add(repo::cost_e10(&amount, self.archive)?)
                    .ok_or(Error::Storage)?;
            }
            drop(rows);
            let insert = format!(
                "INSERT INTO {}(bucket_date,group_id,actual_cost) VALUES(?,?,?)",
                self.buckets
            );
            for ((day, id), cost) in totals {
                sqlx::query(&insert)
                    .bind(day.to_string())
                    .bind(id)
                    .bind(point_number(cost, 10).to_string())
                    .execute(&mut *db)
                    .await?;
            }
        }
        sqlx::query(&format!(
            "UPDATE {} SET closed_before=?,retained_us=?,timezone_name=? WHERE singleton=1",
            self.state
        ))
        .bind(end.to_string())
        .bind(retained)
        .bind(zone.name())
        .execute(db)
        .await?;
        Ok(end < today.date)
    }
}
fn first_in_day(day: NaiveDate, zone: Tz) -> Result<i64> {
    let local = day.and_hms_opt(0, 0, 0).ok_or(Error::Storage)?;
    zone.from_local_datetime(&local)
        .earliest()
        .or_else(|| chrono_tz::GapInfo::new(&local, &zone)?.end)
        .map(|dt| dt.timestamp_micros())
        .ok_or(Error::Storage)
}
fn unique_midnight(day: NaiveDate, zone: Tz) -> Result<bool> {
    Ok(zone
        .from_local_datetime(&day.and_hms_opt(0, 0, 0).ok_or(Error::Storage)?)
        .single()
        .is_some())
}

fn date(us: i64, zone: Tz) -> Result<NaiveDate> {
    Ok(local_time(us, zone)?.date())
}
async fn step(store: &Store, zone: Tz) -> Result<bool> {
    let mut tx = store.0.begin().await?;
    let archive = repo::archived(&mut tx).await?;
    let today = UsageDay::today(SystemTime::now().into(), zone)?;
    let mut current = true;
    for source in super::super::repo::sources(archive) {
        let (closed, _, previous_zone) = Tables::new(source).boundary(&mut tx).await?;
        current &=
            closed == Some(today.date.to_string()) && previous_zone.as_deref() == Some(zone.name());
    }
    if current {
        return Ok(false);
    }
    tx.commit().await?;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let archive = repo::archived(&mut tx).await?;
    let mut more = false;
    for source in super::super::repo::sources(archive) {
        more |= Tables::new(source).advance(&mut tx, today, zone).await?;
    }
    tx.commit().await?;
    Ok(more)
}
impl Store {
    pub(crate) async fn reopen_group_usage_day(
        db: &mut SqliteConnection,
        measured_us: i64,
    ) -> anyhow::Result<bool> {
        let saved:Option<(String,String)>=sqlx::query_as(
            "SELECT closed_before,timezone_name FROM native_group_rollup_state WHERE singleton=1 AND closed_before IS NOT NULL"
        ).fetch_optional(&mut *db).await?;
        let Some((closed, name)) = saved else {
            return Ok(false);
        };
        let day = DateTime::from_timestamp_micros(measured_us)
            .ok_or_else(|| anyhow::anyhow!("invalid group usage timestamp"))?
            .with_timezone(&name.parse::<Tz>()?)
            .date_naive()
            .to_string();
        if day >= closed {
            return Ok(false);
        }
        sqlx::query("UPDATE native_group_rollup_state SET closed_before=? WHERE singleton=1")
            .bind(day)
            .execute(db)
            .await?;
        Ok(true)
    }

    pub async fn run_group_usage_rollups(&self, zone: Tz) {
        let cfg = self.8.dashboard_aggregation;
        if !cfg.enabled {
            return;
        }
        loop {
            match step(self, zone).await {
                Ok(true) => {
                    tokio::task::yield_now().await;
                    continue;
                }
                Ok(false) | Err(Error::Http(503, "USAGE_HISTORY_INCOMPLETE", _)) => {}
                Err(_) => self.log_warning("dashboard.aggregation", "Group usage rollup deferred"),
            }
            tokio::select! {
                _=self.8.group_usage_wake.notified()=>{},
                _=tokio::time::sleep(Duration::from_secs(cfg.interval_seconds as u64))=>{}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::response::IntoResponse;
    use serde_json::json;

    fn checked<T>(result: Result<T>) -> T {
        result
            .map_err(|error| error.into_response().status())
            .unwrap()
    }

    fn instant(s: &str) -> chrono::DateTime<chrono::Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().to_utc()
    }

    #[test]
    fn report_days_match_the_two_source_midnight_conversions() {
        let zone = chrono_tz::America::Sao_Paulo;
        let day = checked(UsageDay::today(instant("2018-11-04T16:00:00Z"), zone));
        assert_eq!(
            day.start_us,
            instant("2018-11-03T03:00:00Z").timestamp_micros()
        );

        let zone = chrono_tz::Asia::Amman;
        let day = checked(UsageDay::today(instant("2021-03-26T12:00:00Z"), zone));
        assert_eq!(
            day.start_us,
            instant("2021-03-25T22:00:00Z").timestamp_micros()
        );
        assert_eq!(
            checked(day.yesterday(zone)).start_us,
            instant("2021-03-24T23:00:00Z").timestamp_micros()
        );
    }

    #[tokio::test]
    async fn group_days_follow_receipt_dates_across_missing_and_repeated_midnights()
    -> anyhow::Result<()> {
        for (zone, now, closed, receipts, prior_cost, before, after) in [
            (
                chrono_tz::America::Sao_Paulo,
                "2018-11-05T16:00:00Z",
                "2018-11-04",
                [
                    "2018-11-03T22:00:00Z",
                    "2018-11-04T02:59:59.999999Z",
                    "2018-11-04T03:00:00Z",
                    "2018-11-05T02:00:00Z",
                ],
                "3",
                // Go normalizes yesterday's skipped midnight into Nov 3. Its
                // bucket contributes 3, plus 4 in the unaggregated Nov 4 tail.
                (15, 8, 7),
                (15, 8, 3),
            ),
            (
                chrono_tz::America::Havana,
                "2020-11-02T17:00:00Z",
                "2020-11-01",
                [
                    "2020-11-01T03:59:59.999999Z",
                    "2020-11-01T04:00:00Z",
                    "2020-11-01T04:59:59.999999Z",
                    "2020-11-01T05:00:00Z",
                ],
                "1",
                (9, 0, 8),
                (15, 0, 14),
            ),
        ] {
            let dir = tempfile::tempdir()?;
            let store = Store::open(&dir.path().join("rollups.sqlite")).await?;
            let mut tx = store.0.begin().await?;
            sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','user@example.test','unused','user');
                INSERT INTO groups(id,name) VALUES('g','group'),('h','historical');
                INSERT INTO installation(singleton,native_dispatch) VALUES(1,0);
                INSERT INTO legacy_usage_manifest(singleton,source_id,records,tokens,base_e10,paid_e10)
                    VALUES(1,'source',4,'0','150000000000','150000000000');")
                .execute(&mut *tx).await?;
            for (i, at) in receipts.iter().enumerate() {
                let cost = 1 << i;
                sqlx::query("INSERT INTO legacy_usage_history(id,user_id,group_id,measured_us,raw_model,raw_kind,raw_stream,hide_old_test,doc)
                    VALUES(?,'u','g',?,'m',1,0,0,?)")
                    .bind(i.to_string()).bind(instant(at).timestamp_micros())
                    .bind(json!({"total_cost":cost,"actual_cost":cost}).to_string())
                    .execute(&mut *tx).await?;
            }
            let retained = instant(receipts[0]).timestamp_micros();
            sqlx::query("INSERT INTO legacy_group_rollup_state VALUES(1,'source',?,?,?)")
                .bind(closed)
                .bind(retained)
                .bind(zone.name())
                .execute(&mut *tx)
                .await?;
            sqlx::query("INSERT INTO legacy_group_daily_rollups VALUES(?,'g',?)")
                .bind(checked(date(retained, zone)).to_string())
                .bind(prior_cost)
                .execute(&mut *tx)
                .await?;
            // A confirmed bucket from the paired snapshot may be the only
            // record of another group's cost for an already published date.
            sqlx::query("INSERT INTO legacy_group_daily_rollups SELECT bucket_date,'h','9' FROM legacy_group_daily_rollups WHERE group_id='g'")
                .execute(&mut *tx).await?;
            let today = checked(UsageDay::today(instant(now), zone));
            let retained_day = checked(date(retained, zone));
            let historical_prior = if retained_day == checked(today.yesterday(zone)).date {
                9
            } else {
                0
            };
            let expected = |(total, day, prior): (i64, i64, i64)| {
                json!([
                    {"group_id":"00000000-0000-7000-8000-000000000001","total_cost":0,"today_cost":0,"yesterday_cost":0},
                    {"group_id":"g","total_cost":total,"today_cost":day,"yesterday_cost":prior},
                    {"group_id":"h","total_cost":9,"today_cost":0,"yesterday_cost":historical_prior}
                ])
            };
            assert_eq!(
                checked(super::super::summary(&mut tx, zone, today).await),
                expected(before)
            );
            assert!(!checked(
                Tables::new(true).advance(&mut tx, today, zone).await
            ));
            assert_eq!(
                checked(super::super::summary(&mut tx, zone, today).await),
                expected(after)
            );
            assert!(!checked(
                Tables::new(true).advance(&mut tx, today, zone).await
            ));
            tx.commit().await?;
        }
        Ok(())
    }
}
