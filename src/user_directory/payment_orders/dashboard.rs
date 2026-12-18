//! Recharge revenue, including refunded and archived orders. Date selection and
//! all aggregates share one SQLite snapshot. Amounts are never mixed across currencies.
use super::{Error, Record, Result, Store, available};
use crate::{
    auth::scoped::{AdminCredential, ScopedPermission},
    usage_history::{ListParams, wall},
};
use axum::{
    body::{Body, Bytes},
    extract::{RawQuery, State},
    http::header,
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Days, NaiveDate, Utc};
use chrono_tz::Tz;
use futures_util::{StreamExt, TryStreamExt, stream};
use serde_json::{Number, Value, json};
use sqlx::SqliteConnection;
use std::{collections::BTreeMap, convert::Infallible};

pub(in crate::user_directory) async fn get(
    State(store): State<Store>,
    actor: AdminCredential,
    RawQuery(raw): RawQuery,
    zone: Tz,
) -> Result<Response> {
    let days = ListParams::parse(raw.as_deref().unwrap_or(""))
        .raw("days")
        .parse::<i64>()
        .ok()
        .filter(|v| *v > 0)
        .unwrap_or(30) as u64;
    loop {
        let mut tx = store.0.begin().await?;
        actor
            .actor_on(&mut tx, ScopedPermission::PaymentRead)
            .await?;
        available(&mut tx).await?;
        let pending: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM payment_report_dates WHERE ready=0)")
                .fetch_one(&mut *tx)
                .await?;
        if !pending {
            let result = read(
                &store,
                &mut tx,
                zone,
                days,
                std::time::SystemTime::now().into(),
            )
            .await?;
            tx.commit().await?;
            return Ok(result);
        }
        tx.commit().await?;
        // A previous database version only has encrypted payment dates. Decode a
        // bounded batch, then release the writer before acquiring the next one.
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        actor
            .actor_on(&mut tx, ScopedPermission::PaymentRead)
            .await?;
        let rows = sqlx::query_as::<_,Record>("SELECT r.* FROM payment_report_dates d JOIN payment_history_records r ON r.kind='order' AND r.id=d.order_id WHERE d.ready=0 ORDER BY d.order_id LIMIT 64")
            .fetch_all(&mut *tx).await?;
        for row in rows {
            row.index_paid_date(&mut tx, &row.open_internal(&store)?)
                .await?;
        }
        tx.commit().await?;
    }
}

#[derive(Default)]
struct Bucket {
    count: i64,
    amounts: BTreeMap<String, i128>,
}

impl Bucket {
    fn add(&mut self, currency: &str, cents: i128) -> Result<()> {
        let total = self.amounts.entry(currency.into()).or_default();
        *total = total.checked_add(cents).ok_or(Error::OrderUnavailable)?;
        self.count += 1;
        Ok(())
    }
    fn amounts(&self) -> BTreeMap<&str, Number> {
        self.amounts
            .iter()
            .map(|(k, v)| (k.as_str(), crate::groups::point_number(*v, 2)))
            .collect()
    }
}

#[derive(Default)]
struct Report {
    total: Bucket,
    today: Bucket,
    counts: BTreeMap<String, i64>,
    daily: BTreeMap<NaiveDate, Bucket>,
    methods: BTreeMap<String, Bucket>,
    users: BTreeMap<String, BTreeMap<String, (String, i128)>>,
}

fn cents(n: &Value) -> Result<i128> {
    let n = n.as_number().ok_or(Error::OrderUnavailable)?;
    let abs = crate::decimal::Decimal::magnitude(n)
        .and_then(|d| d.units(2))
        .ok_or(Error::OrderUnavailable)?;
    Ok(if n.as_str().starts_with('-') {
        -abs
    } else {
        abs
    })
}

impl Report {
    fn add(&mut self, doc: &Value, first: NaiveDate, today: NaiveDate, zone: Tz) -> Result<()> {
        let field = |name: &str| doc[name].as_str().ok_or(Error::OrderUnavailable);
        let day = DateTime::parse_from_rfc3339(field("paid_at")?)
            .map_err(|_| Error::OrderUnavailable)?
            .with_timezone(&zone)
            .date_naive();
        let currency = [
            doc["currency"].as_str(),
            doc["__archive_v1"]["provider_snapshot"]["currency"].as_str(),
        ]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|c| c.len() == 3 && c.bytes().all(|b| b.is_ascii_alphabetic()))
        .unwrap_or("CNY")
        .to_ascii_uppercase();
        let refund = if doc["refunded_gateway_amount"].is_null() {
            0
        } else {
            cents(&doc["refunded_gateway_amount"])?
        };
        let net = cents(&doc["pay_amount"])?
            .checked_sub(refund)
            .ok_or(Error::OrderUnavailable)?
            .max(0);
        self.total.add(&currency, net)?;
        if day >= today {
            self.today.add(&currency, net)?;
        }
        if first < day && day <= today {
            self.daily.entry(day).or_default().add(&currency, net)?;
        }
        self.methods
            .entry(field("payment_type")?.into())
            .or_default()
            .add(&currency, net)?;
        *self.counts.entry(currency.clone()).or_default() += 1;
        let user = self
            .users
            .entry(currency)
            .or_default()
            .entry(field("user_id")?.into())
            .or_insert_with(|| (doc["user_email"].as_str().unwrap_or("").into(), 0));
        user.1 += net; // A user's nonnegative subtotal is bounded by the checked currency total.
        Ok(())
    }

    fn response(self, first: NaiveDate, days: u64, pending: i64) -> Response {
        let averages: BTreeMap<_, _> = self
            .counts
            .iter()
            .map(|(currency, count)| {
                let n = i128::from(*count);
                let sum = self.total.amounts[currency];
                let rounded = sum / n + i128::from((sum % n) * 2 >= n);
                (currency, crate::groups::point_number(rounded, 2))
            })
            .collect();
        let methods: Vec<_> = self
            .methods
            .iter()
            .map(|(kind, b)| json!({"type":kind,"count":b.count,"amount":b.amounts()}))
            .collect();
        let top: BTreeMap<_,_> = self.users.into_iter().map(|(currency, users)|{
            let mut sorted: Vec<_> = users.into_iter().collect();
            sorted.sort_unstable_by(|(id_a,(_,a)),(id_b,(_,b))| b.cmp(a).then(id_a.cmp(id_b)));
            let rows: Vec<_> = sorted.into_iter().take(10).map(|(id,(email,n))|json!({"user_id":id,"email":email,"amount":crate::groups::point_number(n,2)})).collect();
            (currency,rows)
        }).collect();
        let data = json!({"today_amount":self.today.amounts(),"today_count":self.today.count,
            "total_amount":self.total.amounts(),"total_count":self.total.count,"avg_amount":averages,
            "pending_orders":pending,"payment_methods":methods,"top_users":top});
        // Keep the original positive-day query contract without allocating one
        // entry in memory for every empty day in an arbitrarily long range.
        let mut prefix = format!("{{\"code\":0,\"message\":\"success\",\"data\":{data}");
        prefix.pop(); // End of data's JSON object; daily_series is its final field.
        prefix.push_str(",\"daily_series\":[");
        let dates = first.iter_days().skip(1).take(days as usize);
        let mut daily = self.daily;
        let chunks = stream::iter(dates)
            .chunks(64)
            .enumerate()
            .map(move |(i, dates)| {
                let mut out = Vec::new();
                for (j, date) in dates.into_iter().enumerate() {
                    if i != 0 || j != 0 {
                        out.push(b',');
                    }
                    let entry = daily.remove(&date).unwrap_or_default();
                    serde_json::to_writer(
                        &mut out,
                        &json!({"date":date,"amount":entry.amounts(),"count":entry.count}),
                    )
                    .expect("writing JSON to a byte buffer");
                }
                Bytes::from(out)
            });
        let body = stream::iter([Bytes::from(prefix)])
            .chain(chunks)
            .chain(stream::iter([Bytes::from_static(b"]}}")]))
            .map(Ok::<_, Infallible>);
        (
            [
                (header::CONTENT_TYPE, "application/json"),
                (header::CACHE_CONTROL, "private, no-store"),
            ],
            Body::from_stream(body),
        )
            .into_response()
    }
}

async fn read(
    store: &Store,
    db: &mut SqliteConnection,
    zone: Tz,
    days: u64,
    now: DateTime<Utc>,
) -> Result<Response> {
    let local = now.with_timezone(&zone);
    let first = local
        .date_naive()
        .checked_sub_days(Days::new(days))
        .filter(|date| date.pred_opt().is_some())
        .ok_or(Error::OrderCreate(
            axum::http::StatusCode::BAD_REQUEST,
            "",
            "Payment report date range is out of bounds",
        ))?;
    let since = wall(first.and_time(local.time()), zone);
    let pending:i64=sqlx::query_scalar("SELECT count(*) FROM payment_history_records r WHERE kind='order' AND order_type='balance' AND status='PENDING' AND NOT EXISTS(SELECT 1 FROM order_cancellations c WHERE c.order_id=r.id)")
        .fetch_one(&mut *db).await?;
    let mut report = Report::default();
    let mut rows=sqlx::query_as::<_,Record>("SELECT r.* FROM payment_report_dates d JOIN payment_history_records r ON r.kind='order' AND r.id=d.order_id WHERE d.paid_us>=? ORDER BY d.paid_us,d.order_id")
        .bind(since).fetch(db);
    while let Some(row) = rows.try_next().await? {
        report.add(&row.open_internal(store)?, first, local.date_naive(), zone)?;
    }
    Ok(report.response(first, days, pending))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn rolling_cutoff_precedes_first_chart_day_and_ties_have_stable_ranks() {
        let first = NaiveDate::from_ymd_opt(2025, 5, 1).unwrap();
        let today = first.succ_opt().unwrap();
        let mut report = Report::default();
        for n in (0..11).rev() {
            // Rows already selected by the rolling cutoff may land on the
            // previous local calendar day, which the one-day chart omits.
            let paid_at = if n == 0 {
                "2025-05-01T23:00:00Z"
            } else {
                "2025-05-02T00:00:00Z"
            };
            let order = json!({"user_id":format!("u{n:02}"),"paid_at":paid_at,
                "currency":"USD","payment_type":"stripe","pay_amount":1});
            assert!(report.add(&order, first, today, chrono_tz::UTC).is_ok());
        }
        let body = report.response(first, 1, 0).into_body();
        let bytes = axum::body::to_bytes(body, 8192).await.unwrap();
        let response: Value = serde_json::from_slice(&bytes).unwrap();
        let data = &response["data"];
        assert_eq!(data["total_count"], 11);
        assert_eq!(data["today_count"], 10);
        assert_eq!(
            data["daily_series"],
            json!([{"date":"2025-05-02","count":10,"amount":{"USD":10}}])
        );
        let ranking = data["top_users"]["USD"].as_array().unwrap();
        assert_eq!(ranking.len(), 10);
        assert_eq!(ranking[0]["user_id"], "u00");
        assert_eq!(ranking[9]["user_id"], "u09");
    }
}
