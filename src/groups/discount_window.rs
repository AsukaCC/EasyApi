use super::dto::{Discount, nonzero};
use chrono::{DateTime, NaiveDate, TimeDelta, Utc};
use regex::Regex;
use std::sync::LazyLock;

// Match the fixed Go service's time.Parse(time.RFC3339Nano), including the
// standard library fallback for comma fractions and single-digit hours.
fn instant(raw: &str) -> Option<DateTime<Utc>> {
    static LAYOUT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"^(?<date>[0-9]{4}-[0-9]{2}-[0-9]{2})T",
            r"(?<hour>[0-9]{1,2}):(?<minute>[0-9]{2}):(?<second>[0-9]{2})",
            r"(?:[.,](?<fraction>[0-9]+))?",
            r"(?:Z|(?<sign>[+-])(?<offset_hour>[0-9]{2}):(?<offset_minute>[0-9]{2}))$",
        ))
        .unwrap()
    });
    let parts = LAYOUT.captures(raw.trim())?;
    let date = NaiveDate::parse_from_str(&parts["date"], "%Y-%m-%d").ok()?;
    let nanos = parts.name("fraction").map_or(0, |fraction| {
        let digits = fraction.as_str().bytes().take(9);
        let places = digits.len() as u32;
        digits.fold(0, |value, b| value * 10 + u32::from(b - b'0')) * 10u32.pow(9 - places)
    });
    let local = date.and_hms_nano_opt(
        parts["hour"].parse().ok()?,
        parts["minute"].parse().ok()?,
        parts["second"].parse().ok()?,
        nanos,
    )?;
    let Some(sign) = parts.name("sign") else {
        return Some(local.and_utc());
    };
    let hours: i64 = parts["offset_hour"].parse().ok()?;
    let minutes: i64 = parts["offset_minute"].parse().ok()?;
    if hours > 24 || minutes > 60 {
        return None;
    }
    let direction = if sign.as_str() == "-" { -1 } else { 1 };
    Some(local.and_utc() - TimeDelta::minutes(direction * (60 * hours + minutes)))
}

impl Discount {
    pub(super) fn window(&self) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
        let start = instant(&self.start_at)?;
        let end = instant(&self.end_at)?;
        (start < end).then_some((start, end))
    }

    pub(super) fn uses_daily_window(&self) -> bool {
        self.start_at.trim().is_empty()
            && self.end_at.trim().is_empty()
            && ([&self.timezone, &self.start_time, &self.end_time]
                .iter()
                .any(|s| !s.trim().is_empty())
                || self.quota_amount.as_ref().is_some_and(nonzero))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::groups::rates::window_key;

    #[test]
    fn window_keys_follow_go_rfc3339_nano() {
        for (raw, expected) in [
            (
                " 2026-01-01T1:02:03,1234567898+01:00 ",
                "2026-01-01T00:02:03.123456789Z",
            ),
            ("2026-01-01T00:00:00-24:60", "2026-01-02T01:00:00Z"),
            ("0000-01-01T00:00:00+01:00", "-0001-12-31T23:00:00Z"),
            ("9999-12-31T23:00:00-01:00", "10000-01-01T00:00:00Z"),
        ] {
            assert_eq!(window_key(instant(raw).unwrap()), expected);
        }
        for invalid in [
            "2026-01-01t00:00:00Z",
            "2026-01-01T00:00:00z",
            "2026-01-01 00:00:00Z",
            "2026-01-01T23:59:60Z",
            "2026-01-01T00:00:00.Z",
            "2026-01-01T00:00:00+24:61",
        ] {
            assert!(instant(invalid).is_none(), "{invalid}");
        }
    }
}
