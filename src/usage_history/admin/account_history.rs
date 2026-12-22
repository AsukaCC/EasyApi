use super::{
    repo::source,
    stats::{Bucket, Measures},
    today::receipts_from,
};
use crate::{
    Store, accounts,
    groups::point_number,
    usage_history::{Error, INCOMPLETE, Result, filters::Params, midnight, ok},
};
use axum::{
    extract::{Path, RawQuery, State},
    http::HeaderMap,
    response::Response,
};
use chrono::{DateTime, Days, NaiveDate, Utc};
use chrono_tz::Tz;
use futures_util::TryStreamExt;
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::{cmp::Reverse, collections::BTreeMap, time::SystemTime};

#[derive(sqlx::FromRow)]
struct Receipt {
    measured_us: i64,
    requested_model: Option<String>,
    endpoint: String,
    upstream: String,
    duration_ms: Option<i64>,
    #[sqlx(flatten)]
    amounts: Measures,
}
#[derive(Default)]
struct Report {
    total: Bucket,
    five_hour: Bucket,
    seven_day: Bucket,
    days: BTreeMap<NaiveDate, Bucket>,
    models: BTreeMap<String, Bucket>,
    endpoints: BTreeMap<String, Bucket>,
    upstream: BTreeMap<String, Bucket>,
    duration: i128,
    timed: i64,
}
impl Report {
    fn add(&mut self, row: Receipt, zone: Tz, archive: bool, now_us: i64) -> Result<()> {
        let date = DateTime::from_timestamp_micros(row.measured_us)
            .ok_or(Error::Storage)?
            .with_timezone(&zone)
            .date_naive();
        let (base, paid) = row.amounts.usage_costs(archive)?;
        let cost = row.amounts.account_cost(base, archive)?;
        let age = now_us.saturating_sub(row.measured_us);
        if (0..604_800_000_000).contains(&age) {
            self.seven_day.add(&row.amounts, (base, paid, cost))?;
            if age < 18_000_000_000 {
                self.five_hour.add(&row.amounts, (base, paid, cost))?;
            }
        }
        for bucket in [
            &mut self.total,
            self.days.entry(date).or_default(),
            self.models
                .entry(row.requested_model.ok_or(INCOMPLETE)?)
                .or_default(),
            self.endpoints.entry(row.endpoint).or_default(),
            self.upstream.entry(row.upstream).or_default(),
        ] {
            bucket.add(&row.amounts, (base, paid, cost))?;
        }
        if let Some(ms) = row.duration_ms {
            self.duration += i128::from(ms);
            self.timed += 1;
        }
        Ok(())
    }
    fn json(self, today: NaiveDate, days: i64) -> Value {
        let active = self.days.len().max(1);
        let total = &self.total.total;
        let mut summary = json!({"days":days,"actual_days_used":active,
            "total_cost":point_number(self.total.account,14),"total_user_cost":point_number(total.paid,10),
            "total_standard_cost":point_number(total.base,10),"total_requests":total.requests,"total_tokens":total.tokens,
            "avg_daily_cost":(self.total.account as f64/1e14)/active as f64,"avg_daily_user_cost":(total.paid as f64/1e10)/active as f64,
            "avg_daily_requests":total.requests as f64/active as f64,"avg_daily_tokens":total.tokens as f64/active as f64,
            "avg_duration_ms":self.duration as f64/self.timed.max(1) as f64,"today":null,"highest_cost_day":null,"highest_request_day":null});
        if days >= 8 {
            summary["five_hour"] = self.five_hour.window();
            summary["seven_day"] = self.seven_day.window();
        }
        let mut history = Vec::new();
        let mut highest_cost = None;
        let mut highest_requests = None;
        for (date, bucket) in self.days {
            let t = &bucket.total;
            let label = date.format("%m/%d").to_string();
            let day = date.to_string();
            let cost = point_number(bucket.account, 14);
            let user = point_number(t.paid, 10);
            history.push(json!({"date":day,"label":label,"requests":t.requests,"tokens":t.tokens,
                "cost":point_number(t.base,10),"account_cost":cost,"actual_cost":user,"user_cost":user}));
            if date == today {
                summary["today"] = json!({"date":day,"cost":cost,"user_cost":user,"requests":t.requests,"tokens":t.tokens});
            }
            let peak = || json!({"date":day,"label":label,"cost":cost,"user_cost":user,"requests":t.requests});
            if highest_cost.is_none_or(|n| bucket.account > n) {
                highest_cost = Some(bucket.account);
                summary["highest_cost_day"] = peak();
            }
            if highest_requests.is_none_or(|n| t.requests > n) {
                highest_requests = Some(t.requests);
                summary["highest_request_day"] = peak();
            }
        }
        json!({"summary":summary,"history":history,"models":distribution(self.models,true),
            "endpoints":distribution(self.endpoints,false),"upstream_endpoints":distribution(self.upstream,false)})
    }
}
fn distribution(groups: BTreeMap<String, Bucket>, models: bool) -> Vec<Value> {
    let mut groups: Vec<_> = groups.into_iter().collect();
    groups.sort_by_key(|(_, b)| {
        Reverse(if models {
            b.total.tokens
        } else {
            b.total.requests
        })
    });
    groups
        .into_iter()
        .map(|(name, b)| {
            let mut row = b.row(models);
            row[if models { "model" } else { "endpoint" }] = name.into();
            if !models && b.account == 0 {
                row.as_object_mut().unwrap().remove("account_cost");
            }
            row
        })
        .collect()
}

async fn report(db: &mut SqliteConnection, id: &str, zone: Tz, days: u64) -> Result<Value> {
    let archive = source(db).await?;
    let now = DateTime::<Utc>::from(SystemTime::now());
    let today = now.with_timezone(&zone).date_naive();
    let start = midnight(today - Days::new(days - 1), zone);
    let end = midnight(today + Days::new(1), zone);
    let mut report = Report::default();
    for archive in super::repo::sources(archive) {
        let upstream = if archive {
            "coalesce(nullif(trim(m.admin_doc->>'upstream_endpoint'),''),'unknown')"
        } else {
            "coalesce(nullif(trim(m.upstream_endpoint),''),'unknown')"
        };
        let sql = format!(
        "SELECT m.measured_us,m.duration_ms,m.requested_model,m.endpoint,{upstream} AS upstream,
        m.input_tokens,m.output_tokens,m.cache_create,m.cache_read,m.base_cost,m.actual_cost,{} {}
        WHERE m.measured_us>=? AND m.measured_us<?",
        Measures::price_sql(archive),
        receipts_from(archive)
    );
        let mut rows = sqlx::query_as::<_, Receipt>(&sql)
            .bind(json!([id]).to_string())
            .bind(start)
            .bind(end)
            .fetch(&mut *db);
        while let Some(row) = rows.try_next().await? {
            report.add(row, zone, archive, now.timestamp_micros())?;
        }
    }
    // The pinned repository includes one extra day in the displayed duration.
    Ok(report.json(today, (end - start) / 86_400_000_000 + 1))
}
pub(super) async fn read(
    State((s, zone)): State<(Store, Tz)>,
    Path(raw): Path<String>,
    RawQuery(query): RawQuery,
    h: HeaderMap,
) -> Result<Response> {
    let claims = s.admin_claims(&h)?;
    let mut tx = s.0.begin().await?;
    Store::admin_on(&mut tx, &claims).await?;
    let id = accounts::account_id(&raw).map_err(|_| Error::Http(400, "", "Invalid account ID"))?;
    let days = Params::parse(query.as_deref().unwrap_or(""))
        .raw("days")
        .parse::<u64>()
        .ok()
        .filter(|d| (1..=90).contains(d))
        .unwrap_or(30);
    let data = report(&mut tx, &id, zone, days).await?;
    tx.commit().await?;
    Ok(ok(data))
}
