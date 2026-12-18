pub(super) mod rollup;
use super::super::{Error, INCOMPLETE, Result, midnight, ok, repo};
use crate::usage_history::{postgres_wall, wall};
use crate::{
    Store,
    auth::scoped::{AdminCredential, ScopedPermission},
    groups::point_number,
};
use axum::{extract::State, response::Response};
use chrono::{DateTime, Days, NaiveDate, NaiveDateTime, Utc};
use chrono_tz::Tz;
use futures_util::TryStreamExt;
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
struct UsageDay {
    date: NaiveDate,
    start_us: i64,
}

impl UsageDay {
    fn from_start(start_us: i64, zone: Tz) -> Result<Self> {
        Ok(Self {
            date: local_time(start_us, zone)?.date(),
            start_us,
        })
    }

    // The handler and repository each call GroupUsageTodayStart. A missing
    // midnight can normalize into the preceding date on the first call.
    fn today(now: DateTime<Utc>, zone: Tz) -> Result<Self> {
        let first = midnight(now.with_timezone(&zone).date_naive(), zone);
        let date = local_time(first, zone)?.date();
        Self::from_start(midnight(date, zone), zone)
    }

    fn yesterday(self, zone: Tz) -> Result<Self> {
        // Go's AddDate preserves the normalized local hour across a midnight gap.
        let previous = local_time(midnight(self.date, zone), zone)?
            .checked_sub_days(Days::new(1))
            .ok_or(Error::Storage)?;
        Self::from_start(wall(previous, zone), zone)
    }
}

fn local_time(us: i64, zone: Tz) -> Result<NaiveDateTime> {
    Ok(DateTime::from_timestamp_micros(us)
        .ok_or(Error::Storage)?
        .with_timezone(&zone)
        .naive_local())
}

pub(super) async fn read(
    State((store, zone)): State<(Store, Tz)>,
    credential: AdminCredential,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    credential
        .actor_on(&mut tx, ScopedPermission::FullAccess)
        .await?;
    let today = UsageDay::today(std::time::SystemTime::now().into(), zone)?;
    let result = summary(&mut tx, zone, today).await?;
    tx.commit().await?;
    Ok(ok(result))
}

#[derive(Default)]
struct Spend {
    total: i128,
    today: i128,
    yesterday: i128,
}

impl Spend {
    fn add(&mut self, cost: i128, today: bool, yesterday: bool) -> Result<()> {
        self.total = self.total.checked_add(cost).ok_or(Error::Storage)?;
        if today {
            self.today = self.today.checked_add(cost).ok_or(Error::Storage)?;
        } else if yesterday {
            self.yesterday = self.yesterday.checked_add(cost).ok_or(Error::Storage)?;
        }
        Ok(())
    }
}

async fn summary(db: &mut SqliteConnection, zone: Tz, today: UsageDay) -> Result<Value> {
    let archive = repo::archived(db).await?;
    let yesterday = today.yesterday(zone)?;
    let groups = sqlx::query_scalar::<_, String>("SELECT id FROM groups")
        .fetch_all(&mut *db)
        .await?;
    let mut costs: BTreeMap<_, _> = groups
        .into_iter()
        .map(|id| (id, Spend::default()))
        .collect();
    for source in super::repo::sources(archive) {
        accumulate(db, source, zone, today, yesterday, &mut costs).await?;
    }
    Ok(Value::Array(costs.into_iter().map(|(id, spend)| json!({
        "group_id":id, "today_cost":point_number(spend.today,10),
        "yesterday_cost":point_number(spend.yesterday,10),"total_cost":point_number(spend.total,10)
    })).collect()))
}

async fn accumulate(
    db: &mut SqliteConnection,
    archive: bool,
    zone: Tz,
    today: UsageDay,
    yesterday: UsageDay,
    costs: &mut BTreeMap<String, Spend>,
) -> Result<()> {
    // The pinned fallback reads the raw tail starting at the Unix epoch.
    let mut start = 0;
    let tables = rollup::Tables::new(archive);
    let (closed, retained, name) = tables.boundary(db).await?;
    if let (Some(closed), Some(retained), Some(name)) = (closed, retained, name) {
        let closed: NaiveDate = closed.parse().map_err(|_| Error::Storage)?;
        if name == zone.name() && closed <= today.date {
            let retained = DateTime::from_timestamp_micros(retained)
                .ok_or(Error::Storage)?
                .with_timezone(&zone)
                .date_naive();
            start = postgres_wall(closed.and_hms_opt(0, 0, 0).ok_or(Error::Storage)?, zone)
                .ok_or(Error::Storage)?;
            let sql = format!(
                "SELECT group_id,bucket_date,actual_cost FROM {} WHERE bucket_date>=? AND bucket_date<?",
                tables.buckets
            );
            let mut buckets = sqlx::query_as::<_, (String, String, String)>(&sql)
                .bind(retained.to_string())
                .bind(closed.to_string())
                .fetch(&mut *db);
            let prior = yesterday.date.to_string();
            while let Some((id, day, raw)) = buckets.try_next().await? {
                if let Some(spend) = costs.get_mut(&id) {
                    // A locally rebuilt day may sum many NUMERIC(20,10) receipts.
                    // Retain the same i128 precision as the raw-tail sum.
                    let cost = crate::groups::wide_units(&raw, 10)
                        .ok()
                        .filter(|n| *n >= 0)
                        .ok_or(Error::Storage)?;
                    spend.add(cost, false, day == prior)?;
                }
            }
        }
    }
    let query = format!(
        "SELECT group_id,measured_us,actual_cost FROM {} WHERE group_id IS NOT NULL AND measured_us>=?",
        repo::table(archive)
    );
    let mut rows = sqlx::query_as::<_, (String, i64, String)>(&query)
        .bind(start)
        .fetch(db);
    let day = today.start_us;
    let prior = yesterday.start_us;
    while let Some((id, at, raw)) = rows.try_next().await? {
        if let Some(spend) = costs.get_mut(&id) {
            spend.add(
                repo::cost_e10(&raw, archive)?,
                at >= day,
                at >= prior && at < day,
            )?;
        }
    }
    Ok(())
}
