use super::{Error, Record, Result, Store};
use chrono::{DateTime, Days, Duration, TimeZone, Utc};
use chrono_tz::Tz;
use futures_util::TryStreamExt;
use serde_json::{Value, json};
use sqlx::SqliteConnection;

fn start(now: DateTime<Tz>, window: i64, unit: &str, fixed: bool) -> Option<i64> {
    if matches!(unit, "day" | "") {
        let days = Days::new(window as u64 - u64::from(fixed));
        let date = if fixed {
            now.date_naive().and_hms_opt(0, 0, 0)?
        } else {
            now.naive_local()
        };
        let start = date.checked_sub_days(days)?;
        return now
            .timezone()
            .from_local_datetime(&start)
            .earliest()
            .map(|t| t.timestamp_micros());
    }
    let seconds = if unit == "minute" { 60 } else { 3600 };
    let span = Duration::try_seconds((window - i64::from(fixed)).checked_mul(seconds)?)?;
    let end = if fixed {
        DateTime::<Utc>::from_timestamp(now.timestamp().div_euclid(seconds) * seconds, 0)?
    } else {
        now.to_utc()
    };
    Some(end.checked_sub_signed(span)?.timestamp_micros())
}

pub(super) async fn check(
    store: &Store,
    db: &mut SqliteConnection,
    owner: &str,
    cfg: &Value,
    zone: Tz,
) -> Result<()> {
    let max = cfg["cancel_rate_limit_max"].as_i64().unwrap_or(0);
    if cfg["cancel_rate_limit_enabled"] != true || max <= 0 {
        return Ok(());
    }
    let window = cfg["cancel_rate_limit_window"]
        .as_i64()
        .ok_or(Error::PaymentConfigUnproven)?;
    let unit = cfg["cancel_rate_limit_unit"].as_str().unwrap_or("");
    let now = DateTime::<Utc>::from(std::time::SystemTime::now()).with_timezone(&zone);
    let since = start(
        now,
        window.max(1),
        unit,
        cfg["cancel_rate_limit_window_mode"] == "fixed",
    )
    .ok_or(Error::PaymentConfigUnproven)?;
    let mut count:i64=sqlx::query_scalar("SELECT count(*) FROM order_cancellations WHERE actor_kind='user' AND actor_id=? AND created_us>=?")
        .bind(owner).bind(since).fetch_one(&mut *db).await?;
    let operator = format!("user:{owner}");
    let mut history=sqlx::query_as::<_,Record>("SELECT a.* FROM payment_history_records a JOIN payment_history_records o ON o.kind='order' AND o.id=a.parent WHERE o.parent=? AND a.kind='audit' AND a.created_us>=?")
        .bind(owner).bind(since).fetch(&mut *db);
    while count < max {
        let Some(record) = history.try_next().await? else {
            return Ok(());
        };
        let doc = record.open_internal(store)?;
        if doc["action"] == "ORDER_CANCELLED" && doc["operator"] == operator {
            count += 1;
        }
    }
    Err(Error::PaymentRateLimited(
        "CANCEL_RATE_LIMITED",
        "cancel rate limited",
        json!({"max":max.to_string(),"window":window.to_string(),"unit":unit}),
    ))
}
