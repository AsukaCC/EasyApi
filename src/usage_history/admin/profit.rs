use super::{repo::source, stats::Measures};
use crate::{
    Store, accounts,
    groups::point_number,
    usage_history::{Error, Result, filters::Params, midnight, ok},
};
use axum::{
    extract::{Path, RawQuery, State},
    http::HeaderMap,
    response::Response,
};
use chrono::{DateTime, Datelike, Days, NaiveDate, Utc};
use chrono_tz::Tz;
use futures_util::TryStreamExt;
use serde_json::{Number, Value, json};
use sqlx::{QueryBuilder, SqliteConnection};
use std::collections::BTreeMap;
pub(super) mod list;

#[derive(Default, Clone, Copy)]
struct Period {
    revenue: i128,
    cost: i128,
    requests: i64,
    tokens: i64,
}

impl Period {
    fn accumulate(&mut self, other: Self) -> Result<()> {
        self.revenue = self
            .revenue
            .checked_add(other.revenue)
            .ok_or(Error::Storage)?;
        self.cost = self.cost.checked_add(other.cost).ok_or(Error::Storage)?;
        self.requests = self
            .requests
            .checked_add(other.requests)
            .ok_or(Error::Storage)?;
        self.tokens = self
            .tokens
            .checked_add(other.tokens)
            .ok_or(Error::Storage)?;
        Ok(())
    }
    fn json(self) -> Value {
        json!({"revenue_points":signed(self.revenue),"cost_usd":signed(self.cost),
            "requests":self.requests,"tokens":self.tokens})
    }
}

fn signed(value: i128) -> Number {
    if value >= 0 {
        return point_number(value, 10);
    }
    format!("-{}", point_number(-value, 10))
        .parse()
        .expect("fixed-point number")
}

#[derive(sqlx::FromRow)]
struct Receipt {
    archived: bool,
    measured_us: i64,
    #[sqlx(flatten)]
    amounts: Measures,
}

#[derive(Default)]
struct Day {
    revenue: i128,
    cost_e14: i128,
    requests: i64,
    tokens: i64,
}

impl Day {
    fn add(&mut self, m: &Measures, archive: bool) -> Result<()> {
        let (base, paid) = m.usage_costs(archive)?;
        self.revenue = self.revenue.checked_add(paid).ok_or(Error::Storage)?;
        self.cost_e14 = self
            .cost_e14
            .checked_add(m.account_cost(base, archive)?)
            .ok_or(Error::Storage)?;
        self.requests = self.requests.checked_add(1).ok_or(Error::Storage)?;
        for n in m.tokens() {
            self.tokens = self.tokens.checked_add(n).ok_or(Error::Storage)?;
        }
        Ok(())
    }
    fn finish(self) -> Result<Period> {
        let round =
            |n: i128| n / 10000 + (n % 10000).signum() * i128::from((n % 10000).abs() >= 5000);
        let cost = round(self.cost_e14);
        if [self.revenue, cost]
            .iter()
            .any(|n| n.unsigned_abs() >= 10_u128.pow(20))
        {
            return Err(Error::Http(500, "", "internal error"));
        }
        Ok(Period {
            revenue: self.revenue,
            cost,
            requests: self.requests,
            tokens: self.tokens,
        })
    }
}

async fn refresh(
    db: &mut SqliteConnection,
    id: &str,
    name: &str,
    zone: Tz,
    start: NaiveDate,
    end: NaiveDate,
    archive: bool,
) -> Result<()> {
    let mut original = None;
    if archive {
        let binding: Option<(String, bool)> = sqlx::query_as(
            "SELECT b.source_account_id, EXISTS(SELECT 1 FROM legacy_account_profit_manifest p
             JOIN legacy_usage_manifest u USING(singleton,source_id) WHERE p.source_id=b.source_id)
             FROM account_import_origins b WHERE b.account_id=?",
        )
        .bind(id)
        .fetch_optional(&mut *db)
        .await?;
        match binding {
            Some((source, true)) => original = Some(source),
            Some((_, false)) => return Err(crate::usage_history::INCOMPLETE),
            None => {}
        }
    }
    let mut q = QueryBuilder::new(
        "SELECT m.archived,m.measured_us,m.input_tokens,m.output_tokens,m.cache_create,m.cache_read,m.base_cost,m.actual_cost,
         m.account_base,m.rate FROM usage_report_rows m WHERE ((m.archived=0 AND m.account_id=",
    );
    q.push_bind(id)
        .push(") OR (m.archived=1 AND m.account_id=")
        .push_bind(original)
        .push("))")
        .push(" AND m.measured_us>=")
        .push_bind(midnight(start, zone))
        .push(" AND m.measured_us<")
        .push_bind(midnight(end, zone));
    let mut days = BTreeMap::<NaiveDate, Day>::new();
    let mut rows = q.build_query_as::<Receipt>().fetch(&mut *db);
    while let Some(row) = rows.try_next().await? {
        let date = DateTime::from_timestamp_micros(row.measured_us)
            .ok_or(Error::Storage)?
            .with_timezone(&zone)
            .date_naive();
        days.entry(date)
            .or_default()
            .add(&row.amounts, row.archived)?;
    }
    drop(rows);
    for (date, day) in days {
        let day = day.finish()?;
        sqlx::query("INSERT INTO account_profit_daily_rollups(account_id,bucket_date,account_name_snapshot,requests,tokens,revenue_e10,cost_e10)
            VALUES(?,?,?,?,?,?,?) ON CONFLICT(account_id,bucket_date) DO UPDATE SET
            account_name_snapshot=CASE WHEN excluded.account_name_snapshot='' THEN account_name_snapshot ELSE excluded.account_name_snapshot END,
            requests=excluded.requests,tokens=excluded.tokens,revenue_e10=excluded.revenue_e10,cost_e10=excluded.cost_e10")
            .bind(id).bind(date.to_string()).bind(name).bind(day.requests).bind(day.tokens)
            .bind(day.revenue.to_string()).bind(day.cost.to_string())
            .execute(&mut *db).await?;
    }
    Ok(())
}

fn integer(raw: &str, default: i64, max: i64, msg: &'static str) -> Result<i64> {
    match raw.trim() {
        "" => Ok(default),
        text => text
            .parse::<i64>()
            .ok()
            .filter(|n| (1..=max).contains(n))
            .ok_or(Error::Http(400, "", msg)),
    }
}
fn date(raw: &str, msg: &'static str) -> Result<Option<NaiveDate>> {
    let text = raw.trim();
    if text.is_empty() {
        return Ok(None);
    }
    NaiveDate::parse_from_str(text, "%Y-%m-%d")
        .ok()
        .filter(|d| text.len() == 10 && d.to_string() == text)
        .map(Some)
        .ok_or(Error::Http(400, "", msg))
}

fn creation_time(local: &str, source_us: Option<i64>) -> Result<DateTime<chrono::FixedOffset>> {
    match source_us {
        Some(us) => DateTime::from_timestamp_micros(us)
            .map(|t| t.fixed_offset())
            .ok_or(Error::Storage),
        None => DateTime::parse_from_rfc3339(local).map_err(|_| Error::Storage),
    }
}

fn week_start(today: NaiveDate) -> NaiveDate {
    today - Days::new(today.weekday().num_days_from_monday().into())
}

pub(crate) async fn archived_profit(
    db: &mut SqliteConnection,
    id: &str,
    zone: Tz,
) -> Option<Value> {
    let totals = report(db, id, zone, &Params::parse("page_size=1"), true).await.ok()?;
    Some(json!({
        "week": totals["week"],
        "period_30d": totals["period_30d"],
        "lifetime": totals["lifetime"],
    }))
}

async fn report(
    db: &mut SqliteConnection,
    id: &str,
    zone: Tz,
    p: &Params<'_>,
    archived: bool,
) -> Result<Value> {
    let (name,created,source_us): (String,String,Option<i64>)=sqlx::query_as(
        "SELECT a.name,d.created_at,c.created_us FROM upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id
         LEFT JOIN bound_account_creation_times c ON c.account_id=a.id
         WHERE a.id=? AND (a.deleted_at IS NOT NULL)=?")
        .bind(id).bind(archived).fetch_optional(&mut *db).await?.ok_or(Error::Http(404,"","Account not found"))?;
    let created = creation_time(&created, source_us)?
        .with_timezone(&zone)
        .date_naive();
    let today = DateTime::<Utc>::from(std::time::SystemTime::now())
        .with_timezone(&zone)
        .date_naive();
    let tomorrow = today + Days::new(1);
    let page = integer(p.raw("page"), 1, i64::MAX, "Invalid page")?;
    let size = integer(p.raw("page_size"), 30, 100, "Invalid page_size")?;
    let from = date(p.raw("from"), "Invalid from date")?.or_else(|| match p.raw("period") {
        "week" => Some(week_start(today)),
        "period_30d" => Some(today - Days::new(29)),
        _ => None,
    });
    let to = date(p.raw("to"), "Invalid to date")?.unwrap_or(today) + Days::new(1);
    if from.is_some_and(|s| s >= to) {
        return Err(Error::Http(400, "", "from must be earlier than to"));
    }
    let from = from.unwrap_or(created);
    if from >= to {
        return Err(Error::Http(500, "", "internal error"));
    }
    let starts = [
        today,
        week_start(today),
        today.with_day(1).ok_or(Error::Storage)?,
        today - Days::new(6),
        today - Days::new(29),
        created,
    ];
    let start = *starts.iter().min().unwrap_or(&created);
    let first = start.min(from);
    let end = to.max(tomorrow);
    let archive = source(db).await?;
    refresh(db, id, &name, zone, first, end, archive).await?;
    let total = (to - from).num_days();
    let offset = (page - 1).saturating_mul(size);
    let mut history = BTreeMap::new();
    for i in offset..offset.saturating_add(size).min(total) {
        history.insert(
            (to - Days::new(i as u64 + 1)).to_string(),
            Period::default(),
        );
    }
    let periods = periods(db, id, first..end, tomorrow, starts, &mut history).await?;
    let history: Vec<_> = history
        .into_iter()
        .rev()
        .map(|(day, p)| {
            let mut row = p.json();
            row["date"] = json!(day);
            row["label"] = json!(day);
            row
        })
        .collect();
    let mut data = json!({"page":page,"page_size":size,"total":total,"has_more":page.saturating_mul(size)<total,"history":history});
    for (key, period) in [
        "today",
        "week",
        "month",
        "period_7d",
        "period_30d",
        "lifetime",
    ]
    .into_iter()
    .zip(periods)
    {
        data[key] = period.json();
    }
    Ok(data)
}

async fn periods<const N: usize>(
    db: &mut SqliteConnection,
    id: &str,
    dates: std::ops::Range<NaiveDate>,
    tomorrow: NaiveDate,
    starts: [NaiveDate; N],
    history: &mut BTreeMap<String, Period>,
) -> Result<[Period; N]> {
    let mut periods = [Period::default(); N];
    // Refreshed days already include all available receipts. Only fill missing days from the snapshot.
    let mut rows=sqlx::query_as::<_,(String,String,String,i64,i64,bool)>(
        "SELECT bucket_date,revenue_e10,cost_e10,requests,tokens,0 FROM account_profit_daily_rollups
         WHERE account_id=?1 AND bucket_date>=?2 AND bucket_date<?3
         UNION ALL
         SELECT d.bucket_date,d.revenue_points,d.cost_usd,d.request_count,d.total_tokens,1
         FROM account_import_origins b JOIN legacy_account_profit_days d ON d.account_id=b.source_account_id
         JOIN legacy_account_profit_manifest p ON p.source_id=b.source_id
         JOIN legacy_usage_manifest u ON u.source_id=p.source_id
         WHERE b.account_id=?1 AND d.bucket_date>=?2 AND d.bucket_date<?3
           AND NOT EXISTS(SELECT 1 FROM account_profit_daily_rollups r
                          WHERE r.account_id=b.account_id AND r.bucket_date=d.bucket_date)")
        .bind(id).bind(dates.start.to_string()).bind(dates.end.to_string()).fetch(&mut *db);
    while let Some((day, revenue, cost, requests, tokens, archived)) =
        rows.try_next().await?
    {
        let units = |s: String| {
            if archived {
                return crate::groups::point_units(&s, 10).map_err(|_| Error::Storage);
            }
            s.parse::<i128>()
                .ok()
                .filter(|n| n.unsigned_abs() < 10_u128.pow(20))
                .ok_or(Error::Storage)
        };
        let value = Period {
            revenue: units(revenue)?,
            cost: units(cost)?,
            requests,
            tokens,
        };
        if let Some(record) = history.get_mut(&day) {
            *record = value;
        }
        let day = day.parse::<NaiveDate>().map_err(|_| Error::Storage)?;
        for (period, start) in periods.iter_mut().zip(starts) {
            if (start..tomorrow).contains(&day) {
                period.accumulate(value)?;
            }
        }
    }
    Ok(periods)
}

pub(super) async fn detail(
    State((store, zone)): State<(Store, Tz)>,
    Path(raw): Path<String>,
    RawQuery(query): RawQuery,
    h: HeaderMap,
) -> Result<Response> {
    let who = store.admin_claims(&h)?;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    Store::admin_on(&mut tx, &who).await?;
    let id = accounts::account_id(&raw).map_err(|_| Error::Http(400, "", "Invalid account ID"))?;
    let data = report(
        &mut tx,
        &id,
        zone,
        &Params::parse(query.as_deref().unwrap_or("")),
        false,
    )
    .await?;
    tx.commit().await?;
    Ok(ok(data))
}
