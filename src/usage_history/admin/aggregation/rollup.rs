use super::{HOUR, Result, instant};
use crate::usage_history::{Error, admin::stats::Measures, filters::midnight};
use chrono::{TimeZone, Timelike};
use chrono_tz::Tz;
use futures_util::TryStreamExt;
use sqlx::SqliteConnection;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(super) struct Totals {
    pub requests: i64,
    pub tokens: [i64; 4],
    pub duration: i64,
    pub base: i128,
    pub paid: i128,
    pub account: i128,
    pub active: i64,
}
impl Totals {
    pub fn add(&mut self, other: &Self) -> Result<()> {
        self.requests = self
            .requests
            .checked_add(other.requests)
            .ok_or(Error::Storage)?;
        self.duration = self
            .duration
            .checked_add(other.duration)
            .ok_or(Error::Storage)?;
        self.active = self
            .active
            .checked_add(other.active)
            .ok_or(Error::Storage)?;
        for (out, n) in self.tokens.iter_mut().zip(other.tokens) {
            *out = out.checked_add(n).ok_or(Error::Storage)?;
        }
        self.base = self.base.checked_add(other.base).ok_or(Error::Storage)?;
        self.paid = self.paid.checked_add(other.paid).ok_or(Error::Storage)?;
        self.account = self
            .account
            .checked_add(other.account)
            .ok_or(Error::Storage)?;
        Ok(())
    }
}
#[derive(sqlx::FromRow)]
pub(super) struct Saved {
    pub bucket_us: i64,
    pub admin: bool,
    requests: i64,
    input_tokens: i64,
    output_tokens: i64,
    cache_create: i64,
    cache_read: i64,
    duration_ms: i64,
    base_e10: String,
    paid_e10: String,
    account_e14: String,
    active_users: i64,
}
impl Saved {
    pub fn totals(&self) -> Result<Totals> {
        let units = |s: &str| s.parse::<i128>().map_err(|_| Error::Storage);
        Ok(Totals {
            requests: self.requests,
            duration: self.duration_ms,
            active: self.active_users,
            tokens: [
                self.input_tokens,
                self.output_tokens,
                self.cache_create,
                self.cache_read,
            ],
            base: units(&self.base_e10)?,
            paid: units(&self.paid_e10)?,
            account: units(&self.account_e14)?,
        })
    }
}
async fn save(
    db: &mut SqliteConnection,
    scope: &str,
    period: &str,
    bucket: i64,
    day: i64,
    admin: bool,
    t: &Totals,
) -> Result<()> {
    sqlx::query("INSERT OR REPLACE INTO dashboard_rollups(scope,period,bucket_us,day_us,admin,
        requests,input_tokens,output_tokens,cache_create,cache_read,duration_ms,base_e10,paid_e10,account_e14,active_users)
        VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)")
        .bind(scope).bind(period).bind(bucket).bind(day).bind(admin).bind(t.requests)
        .bind(t.tokens[0]).bind(t.tokens[1]).bind(t.tokens[2]).bind(t.tokens[3]).bind(t.duration)
        .bind(t.base.to_string()).bind(t.paid.to_string()).bind(t.account.to_string()).bind(t.active)
        .execute(db).await?;
    Ok(())
}

#[derive(Default)]
struct Hour {
    roles: [Totals; 2],
    users: BTreeSet<String>,
}
pub(super) struct Window(BTreeMap<i64, Hour>);

#[derive(sqlx::FromRow)]
struct Usage {
    archived: bool,
    #[sqlx(flatten)]
    measures: Measures,
    measured_us: i64,
    user_id: String,
    admin: bool,
    duration_ms: Option<i64>,
}
fn hour_start(us: i64, zone: Tz, latest: bool) -> Result<i64> {
    let local = instant(us)?.with_timezone(&zone);
    let wall = local
        .date_naive()
        .and_hms_opt(local.hour(), 0, 0)
        .ok_or(Error::Storage)?;
    let range = zone.from_local_datetime(&wall);
    let at = if latest {
        range.latest()
    } else {
        range.earliest()
    };
    // A spring transition can skip the first half of a local hour.
    Ok(at
        .map(|t| t.timestamp_micros())
        .unwrap_or_else(|| crate::usage_history::wall(wall, zone)))
}
pub(super) async fn collect(
    db: &mut SqliteConnection,
    archive: bool,
    zone: Tz,
    start: i64,
    end: i64,
) -> Result<Window> {
    let (lo, hi) = bounds(start, end, zone)?;
    collect_hours(db, archive, zone, lo, hi).await
}

pub(super) fn bounds(start: i64, end: i64, zone: Tz) -> Result<(i64, i64)> {
    let lo = hour_start(start, zone, false)?;
    let hi = hour_start(end - 1, zone, true)?
        .checked_add(HOUR)
        .ok_or(Error::Storage)?;
    Ok((lo, hi))
}
pub(super) async fn collect_hours(
    db: &mut SqliteConnection,
    archive: bool,
    zone: Tz,
    lo: i64,
    hi: i64,
) -> Result<Window> {
    let sql = "SELECT m.archived,m.input_tokens,m.output_tokens,m.cache_create,m.cache_read,m.base_cost,m.actual_cost,
        m.account_base,m.rate,m.measured_us,m.user_id,coalesce(u.role='admin',0) admin,m.duration_ms
        FROM usage_report_rows m LEFT JOIN users u ON u.id=m.user_id WHERE m.archived<=? AND m.measured_us>=? AND m.measured_us<?";
    let mut rows = sqlx::query_as::<_, Usage>(sql)
        .bind(archive)
        .bind(lo)
        .bind(hi)
        .fetch(db);
    let mut hours = BTreeMap::<i64, Hour>::new();
    while let Some(row) = rows.try_next().await? {
        let at = hour_start(row.measured_us, zone, true)?;
        let h = hours.entry(at).or_default();
        let (base, paid) = row.measures.usage_costs(row.archived)?;
        h.roles[usize::from(row.admin)].add(&Totals {
            requests: 1,
            tokens: row.measures.tokens(),
            duration: row.duration_ms.unwrap_or(0),
            base,
            paid,
            account: row.measures.account_cost(base, row.archived)?,
            active: 0,
        })?;
        h.users.insert(row.user_id);
    }
    Ok(Window(hours))
}
impl Window {
    pub async fn publish(self, db: &mut SqliteConnection, scope: &str, zone: Tz) -> Result<()> {
        self.publish_days(db, scope, zone, BTreeSet::new()).await
    }
    pub(super) async fn publish_days(
        self,
        db: &mut SqliteConnection,
        scope: &str,
        zone: Tz,
        mut days: BTreeSet<i64>,
    ) -> Result<()> {
        for (hour, mut h) in self.0 {
            let day = midnight(instant(hour)?.with_timezone(&zone).date_naive(), zone);
            days.insert(day);
            let users: Vec<_> = h.users.into_iter().collect();
            for chunk in users.chunks(512) {
                sqlx::query("INSERT OR IGNORE INTO dashboard_hour_users SELECT ?1,?2,?3,value FROM json_each(?4) ids JOIN users u ON u.id=ids.value")
                    .bind(scope).bind(hour).bind(day).bind(serde_json::json!(chunk).to_string()).execute(&mut *db).await?;
                sqlx::query("INSERT OR IGNORE INTO dashboard_day_users SELECT ?1,?2,value FROM json_each(?3) ids JOIN users u ON u.id=ids.value")
                    .bind(scope).bind(day).bind(serde_json::json!(chunk).to_string()).execute(&mut *db).await?;
            }
            // PostgreSQL stores the all-user and admin sums in NUMERIC(20,10) separately.
            let round = |n: i128| {
                n.checked_add(5000)
                    .map(|v| v / 10000 * 10000)
                    .ok_or(Error::Storage)
            };
            let all = round(
                h.roles[0]
                    .account
                    .checked_add(h.roles[1].account)
                    .ok_or(Error::Storage)?,
            )?;
            h.roles[1].account = round(h.roles[1].account)?;
            h.roles[0].account = all - h.roles[1].account;
            let (count,admins):(i64,i64)=sqlx::query_as("SELECT count(*),count(*) FILTER(WHERE u.role='admin')
                FROM dashboard_hour_users hu LEFT JOIN users u ON u.id=hu.user_id WHERE hu.scope=? AND hu.bucket_us=?")
                .bind(scope).bind(hour).fetch_one(&mut *db).await?;
            h.roles[0].active = count - admins;
            h.roles[1].active = admins;
            for (i, t) in h.roles.iter().enumerate() {
                save(db, scope, "hour", hour, day, i == 1, t).await?;
            }
        }
        for day in days {
            let mut totals = [Totals::default(), Totals::default()];
            for row in sqlx::query_as::<_, Saved>(
                "SELECT * FROM dashboard_rollups WHERE scope=? AND period='hour' AND day_us=?",
            )
            .bind(scope)
            .bind(day)
            .fetch_all(&mut *db)
            .await?
            {
                totals[usize::from(row.admin)].add(&row.totals()?)?;
            }
            if totals.iter().all(|t| t.requests == 0) {
                continue;
            }
            let (count,admins):(i64,i64)=sqlx::query_as("SELECT count(*),count(*) FILTER(WHERE u.role='admin')
                FROM dashboard_day_users hu LEFT JOIN users u ON u.id=hu.user_id WHERE hu.scope=? AND hu.day_us=?")
                .bind(scope).bind(day).fetch_one(&mut *db).await?;
            totals[0].active = count - admins;
            totals[1].active = admins;
            for (i, t) in totals.iter().enumerate() {
                save(db, scope, "day", day, day, i == 1, t).await?;
            }
        }
        Ok(())
    }
}
