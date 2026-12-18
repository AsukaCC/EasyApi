use super::{Error, Record, Result, Store};
use crate::{decimal::Decimal, payment_config::limits::Channel};
use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use futures_util::TryStreamExt;
use serde_json::{Number, Value};
use sqlx::SqliteConnection;
use std::{
    collections::BTreeMap,
    sync::atomic::{AtomicU64, Ordering},
};
use uuid::Uuid;

fn alias(method: &str) -> Option<&str> {
    match method {
        "alipay" => Some("alipay_direct"),
        "wxpay" => Some("wxpay_direct"),
        _ => None,
    }
}

pub(super) async fn usage(
    store: &Store,
    db: &mut SqliteConnection,
    method: &str,
    zone: Tz,
) -> Result<BTreeMap<Uuid, i128>> {
    let today = DateTime::<Utc>::from(std::time::SystemTime::now())
        .with_timezone(&zone)
        .date_naive();
    let since = crate::usage_history::midnight(today, zone);
    let mut totals = BTreeMap::<Uuid, i128>::new();
    let mut rows = sqlx::query_as::<_, Record>(
        "SELECT o.* FROM current_payment_orders o LEFT JOIN payment_report_dates d ON d.order_id=o.id
         WHERE o.order_type='balance' AND o.payment_type IN (?,?)
         AND (o.effective_status='PENDING' OR d.paid_us>=? OR coalesce(d.ready,0)=0)",
    )
    .bind(method)
    .bind(alias(method))
    .bind(since)
    .fetch(db);
    while let Some(row) = rows.try_next().await? {
        let doc = row.open_internal(store)?;
        let Some(raw) = doc["provider_instance_id"].as_str() else {
            continue;
        };
        let id = Uuid::parse_str(raw).map_err(|_| Error::OrderUnavailable)?;
        let within = |v: &Value| -> Result<bool> {
            if v.is_null() {
                return Ok(false);
            }
            let stamp = v
                .as_str()
                .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                .ok_or(Error::OrderUnavailable)?;
            Ok(stamp.timestamp_micros() >= since)
        };
        if within(&doc["paid_at"])? || (doc["status"] == "PENDING" && within(&doc["created_at"])?) {
            let pay = doc["pay_amount"]
                .as_number()
                .ok_or(Error::OrderUnavailable)?;
            let cents =
                crate::groups::point_units(pay.as_str(), 2).map_err(|_| Error::OrderUnavailable)?;
            let total = totals.entry(id).or_default();
            *total = total.checked_add(cents).ok_or(Error::OrderUnavailable)?;
        }
    }
    Ok(totals)
}

fn bound(n: Option<&Number>) -> Result<Option<i128>> {
    let Some(n) = n.filter(|n| !n.as_str().starts_with('-')) else {
        return Ok(None);
    };
    let d = Decimal::magnitude(n).ok_or(Error::PaymentConfigUnproven)?;
    if d.digits.is_empty() {
        return Ok(None);
    }
    Ok(Some(d.units(2).ok_or(Error::PaymentConfigUnproven)?))
}

pub(super) fn select<'a>(
    rows: &'a [Channel],
    method: &str,
    pay: i128,
    usage: &BTreeMap<Uuid, i128>,
    strategy: &str,
    cycle: &AtomicU64,
) -> Result<&'a Channel> {
    let mut candidates = Vec::with_capacity(rows.len());
    for channel in rows {
        let inst = channel
            .instance
            .as_ref()
            .ok_or(Error::PaymentConfigUnproven)?;
        let used = usage.get(&inst.id).copied().unwrap_or(0);
        let key = if channel.provider == "stripe" {
            "stripe"
        } else {
            method
        };
        let limits = channel
            .limits
            .get(key)
            .or_else(|| alias(key).and_then(|k| channel.limits.get(k)))
            .and_then(Option::as_ref);
        let eligible = if let Some(l) = limits {
            bound(l.single_min.as_ref())?.is_none_or(|v| pay >= v)
                && bound(l.single_max.as_ref())?.is_none_or(|v| pay <= v)
                && bound(l.daily_limit.as_ref())?
                    .is_none_or(|v| used.checked_add(pay).is_some_and(|n| n <= v))
        } else {
            true
        };
        candidates.push((inst.sort_order, inst.id, used, eligible, channel));
    }
    candidates.sort_by_key(|c| (c.0, c.1));
    if candidates.iter().any(|c| c.3) {
        candidates.retain(|c| c.3);
    }
    if candidates.is_empty() {
        return Err(Error::PaymentConfigUnproven);
    }
    let selected = if strategy == "least-amount" && candidates.len() > 1 {
        candidates
            .iter()
            .min_by_key(|c| c.2)
            .ok_or(Error::PaymentConfigUnproven)?
    } else {
        let next = cycle.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        &candidates[(next % candidates.len() as u64) as usize]
    };
    Ok(selected.4)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn amount_filter_fallback_rotation_and_least_usage() {
        let a = uuid::Uuid::from_u128(1);
        let b = uuid::Uuid::from_u128(2);
        let rows:Vec<Channel>=serde_json::from_value(json!([
            {"instance":{"id":b,"sort_order":2,"payment_mode":""},"provider":"stripe","currency":"CNY","types":["card"],"names":{},"limits":{"stripe":{"singleMin":5}}},
            {"instance":{"id":a,"sort_order":1,"payment_mode":""},"provider":"stripe","currency":"CNY","types":["link"],"names":{},"limits":{"stripe":{"dailyLimit":10}}}
        ])).unwrap();
        let usage = BTreeMap::from([(a, 501), (b, 0)]);
        let counter = AtomicU64::new(0);
        let pick = |pay, strategy| {
            select(&rows, "stripe", pay, &usage, strategy, &counter)
                .ok()
                .unwrap()
                .instance
                .as_ref()
                .unwrap()
                .id
        };
        assert_eq!(pick(499, "least-amount"), a);
        assert_eq!(pick(500, "least-amount"), b);
        // Both eligible at the boundary when usage is zero.
        let empty = BTreeMap::new();
        let cycle = AtomicU64::new(0);
        for expected in [b, a] {
            assert_eq!(
                select(&rows, "stripe", 500, &empty, "round-robin", &cycle)
                    .ok()
                    .unwrap()
                    .instance
                    .as_ref()
                    .unwrap()
                    .id,
                expected
            );
        }
        let full = BTreeMap::from([(a, 1000), (b, 0)]);
        assert_eq!(
            select(&rows, "stripe", 499, &full, "least-amount", &cycle)
                .ok()
                .unwrap()
                .instance
                .as_ref()
                .unwrap()
                .id,
            b
        );
    }
}
