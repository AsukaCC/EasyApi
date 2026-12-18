use super::{Filters, Result, crypto};
use crate::auth::keys::Keys;
use bigdecimal::BigDecimal;
use chrono::{DateTime, Timelike, Utc};
use futures_util::TryStreamExt;
use serde_json::Value;
use sqlx::SqliteConnection;
use std::cmp::Ordering;

fn minute(clock: &Value) -> Option<u32> {
    let clock = clock.as_str()?;
    let (hour, minute) = clock.split_once(':')?;
    if hour.len() != 2
        || minute.len() != 2
        || !hour
            .bytes()
            .chain(minute.bytes())
            .all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let (hour, minute) = (hour.parse::<u32>().ok()?, minute.parse::<u32>().ok()?);
    (hour < 24 && minute < 60).then_some(hour * 60 + minute)
}

fn number(v: &Value) -> Option<BigDecimal> {
    let n = v.as_number()?;
    // Match PostgreSQL NUMERIC's bounds before comparing large exponents.
    let normalized = crate::decimal::Decimal::magnitude(n)?;
    if normalized.digits.is_empty() {
        return Some(0.into());
    }
    if normalized.point > 131072 || normalized.digits.len() as i64 - normalized.point > 16383 {
        return None;
    }
    n.as_str().parse().ok()
}

fn rate(probe: &Value, now: DateTime<Utc>) -> Option<BigDecimal> {
    if !matches!(probe["status"].as_str(), Some("ok" | "failed")) {
        return None;
    }
    let data = &probe["data"];
    if data.get("resolved_rate_multiplier").is_none() && data.get("peak_rate_enabled").is_none() {
        return number(&data["effective_rate_multiplier"]);
    }
    if data["billing_scope"] != "token" {
        return None;
    }
    let base = number(&data["resolved_rate_multiplier"])?;
    if !data["peak_rate_enabled"].as_bool()? {
        return Some(base);
    }
    let (start, end) = (minute(&data["peak_start"])?, minute(&data["peak_end"])?);
    let multiplier = number(&data["peak_rate_multiplier"])?;
    if start >= end || multiplier < 0_i32 {
        return None;
    }
    let zone = data["timezone"].as_str()?.parse::<chrono_tz::Tz>().ok()?;
    let local = now.with_timezone(&zone);
    Some(
        if (start..end).contains(&(local.hour() * 60 + local.minute())) {
            base * multiplier
        } else {
            base
        },
    )
}

pub(super) async fn ids(
    filters: &Filters,
    db: &mut SqliteConnection,
    keys: &Keys,
    now: i64,
) -> Result<Vec<String>> {
    let mut q = filters.select("SELECT a.id,d.envelope", now)?;
    let now = DateTime::from_timestamp(now, 0).ok_or(super::Error::Storage)?;
    let mut rows = q.build_query_as::<(String, Vec<u8>)>().fetch(db);
    let mut ranked = Vec::new();
    while let Some((id, envelope)) = rows.try_next().await? {
        let fields = crypto::open(keys, &id, &envelope)?;
        let value = fields
            .extra
            .as_ref()
            .and_then(|e| e.get("upstream_billing_probe"))
            .and_then(|p| rate(p, now));
        ranked.push((id, value));
    }
    let desc = filters.sort_order.trim().eq_ignore_ascii_case("desc");
    ranked.sort_unstable_by(|(a, ra), (b, rb)| {
        let cmp = match (ra, rb) {
            (Some(a), Some(b)) => a.cmp(b),
            (None, Some(_)) => return Ordering::Greater,
            (Some(_), None) => return Ordering::Less,
            (None, None) => Ordering::Equal,
        }
        .then_with(|| a.cmp(b));
        if desc { cmp.reverse() } else { cmp }
    });
    Ok(ranked.into_iter().map(|(id, _)| id).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn current_and_legacy_rates_follow_the_query_clock() {
        let now = DateTime::parse_from_rfc3339("2026-01-01T01:00:00Z")
            .unwrap()
            .to_utc();
        let mut probe = json!({"status":"failed","data":{"billing_scope":"token",
            "resolved_rate_multiplier":1.5,"effective_rate_multiplier":99,"peak_rate_enabled":true,
            "peak_start":"09:00","peak_end":"10:00","timezone":"Asia/Shanghai","peak_rate_multiplier":2}});
        assert_eq!(rate(&probe, now), Some(BigDecimal::from(3)));
        assert_eq!(
            rate(&probe, now + chrono::Duration::hours(1)),
            Some("1.5".parse().unwrap())
        );
        probe["data"]["peak_start"] = "9:00".into();
        assert!(rate(&probe, now).is_none());
        let legacy: Value = serde_json::from_str(
            r#"{"status":"ok","data":{"effective_rate_multiplier":1.000000000000000001}}"#,
        )
        .unwrap();
        assert!(rate(&legacy, now).unwrap() > 1_i32);
        let mut malformed = legacy;
        malformed["data"]["resolved_rate_multiplier"] = Value::Null;
        assert!(rate(&malformed, now).is_none());
    }
}
