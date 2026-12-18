use super::{Error, Record, Result, Store};
use crate::decimal::Decimal;
use chrono::{DateTime, Utc};
use futures_util::TryStreamExt;
use serde_json::{Number, Value, json};
use sqlx::SqliteConnection;

fn cents(n: &Number) -> Option<i128> {
    let value = Decimal::magnitude(n)?.units(2)?;
    Some(if n.as_str().starts_with('-') {
        -value
    } else {
        value
    })
}

pub(super) async fn check(
    store: &Store,
    db: &mut SqliteConnection,
    owner: &str,
    requested: &Number,
    cfg: &Value,
) -> Result<()> {
    super::available(db).await?;
    let max = cfg["max_pending_orders"]
        .as_i64()
        .filter(|v| *v > 0)
        .unwrap_or(3);
    let pending:i64=sqlx::query_scalar("SELECT count(*) FROM current_payment_orders WHERE parent=? AND order_type='balance' AND effective_status='PENDING'")
        .bind(owner).fetch_one(&mut *db).await?;
    if pending >= max {
        return Err(Error::PaymentRateLimited(
            "TOO_MANY_PENDING",
            "too_many_pending",
            json!({"max":max.to_string()}),
        ));
    }
    let limit = cfg["daily_limit"]
        .as_number()
        .ok_or(Error::PaymentConfigUnproven)?;
    let magnitude = Decimal::magnitude(limit).ok_or(Error::PaymentConfigUnproven)?;
    if limit.as_str().starts_with('-') || magnitude.digits.is_empty() {
        return Ok(());
    }
    let limit = magnitude.units(2).ok_or(Error::PaymentConfigUnproven)?;
    let today = DateTime::<Utc>::from(std::time::SystemTime::now()).date_naive();
    let since = crate::usage_history::midnight(today, chrono_tz::UTC);
    let mut used = 0_i128;
    // A long-lived order may be paid today even when its creation date is outside the window.
    let mut rows = sqlx::query_as::<_, Record>(
        "SELECT o.* FROM current_payment_orders o LEFT JOIN payment_report_dates d ON d.order_id=o.id
         WHERE o.parent=? AND o.order_type='balance' AND (d.paid_us>=? OR coalesce(d.ready,0)=0)",
    )
    .bind(owner)
    .bind(since)
    .fetch(&mut *db);
    while let Some(row) = rows.try_next().await? {
        let doc = row.open_internal(store)?;
        if doc["paid_at"].is_null() {
            continue;
        }
        let stamp = doc["paid_at"]
            .as_str()
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .ok_or(Error::OrderUnavailable)?;
        if stamp.timestamp_micros() >= since {
            let principal = doc["principal_amount"]
                .as_number()
                .and_then(cents)
                .ok_or(Error::OrderUnavailable)?;
            used = used.checked_add(principal).ok_or(Error::OrderUnavailable)?;
        }
    }
    let requested = cents(requested).ok_or(Error::Protected("INVALID_AMOUNT", "invalid amount"))?;
    let remaining = limit
        .checked_sub(used)
        .ok_or(Error::OrderUnavailable)?
        .max(0);
    if requested > remaining {
        let remaining = format!("{}.{:02}", remaining / 100, remaining % 100);
        return Err(Error::PaymentRateLimited(
            "DAILY_LIMIT_EXCEEDED",
            "daily_limit_exceeded",
            json!({"remaining":remaining}),
        ));
    }
    Ok(())
}
