use super::{Error, Result};
use crate::groups::point_units;
use chrono::{DateTime, NaiveDateTime, Offset, TimeZone, Utc};
use chrono_tz::Tz;
use serde_json::Value;
use sqlx::SqliteConnection;

const DAY: i64 = 86_400_000_000;

#[derive(sqlx::FromRow)]
pub(super) struct Subscription {
    user_id: String,
    group_id: String,
    starts_at_us: i64,
    expires_at_us: i64,
    daily_window_start_us: Option<i64>,
    weekly_window_start_us: Option<i64>,
    monthly_window_start_us: Option<i64>,
    daily_usage: String,
    weekly_usage: String,
    monthly_usage: String,
}
fn instant(us: i64) -> Result<DateTime<Utc>> {
    DateTime::from_timestamp_micros(us).ok_or_else(Error::storage)
}
// Same two offset lookups as Go time.Date: local midnight (or AddDate) can land
// inside a gap or a fold, where an unconditional earliest/latest choice differs.
fn wall_clock(local: NaiveDateTime, zone: Tz) -> Result<i64> {
    let offset = |t: &NaiveDateTime| {
        chrono::Duration::seconds(i64::from(
            zone.offset_from_utc_datetime(t).fix().local_minus_utc(),
        ))
    };
    let guess = local
        .checked_sub_signed(offset(&local))
        .ok_or_else(Error::storage)?;
    Ok(local
        .checked_sub_signed(offset(&guess))
        .ok_or_else(Error::storage)?
        .and_utc()
        .timestamp_micros())
}
fn next_calendar_day(us: i64, zone: Tz) -> Result<i64> {
    let local = instant(us)?.with_timezone(&zone).naive_local();
    wall_clock(
        local
            .checked_add_days(chrono::Days::new(1))
            .ok_or_else(Error::storage)?,
        zone,
    )
}
fn midnight(us: i64, zone: Tz) -> Result<i64> {
    let local = instant(us)?
        .with_timezone(&zone)
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .ok_or_else(Error::storage)?;
    wall_clock(local, zone)
}
fn periodic(
    old: Option<i64>,
    start: i64,
    legacy_midnight: i64,
    end: i64,
    now: i64,
    period: i64,
) -> Option<i64> {
    let old = old?;
    let anchor = if old == legacy_midnight && old < start {
        start
    } else {
        old
    };
    let delta = i128::from(now.min(end.saturating_sub(1))) - i128::from(anchor);
    if delta < i128::from(period) {
        return None;
    }
    i64::try_from(i128::from(anchor) + delta / i128::from(period) * i128::from(period)).ok()
}

impl Subscription {
    pub(super) async fn load(
        db: &mut SqliteConnection,
        user: &str,
        group: &str,
        now: DateTime<Utc>,
    ) -> Result<Self> {
        sqlx::query_as("SELECT * FROM user_subscriptions WHERE user_id=? AND group_id=? AND status='active' AND deleted_at IS NULL AND expires_at_us>?")
            .bind(user).bind(group).bind(now.timestamp_micros()).fetch_optional(db).await?
            .ok_or_else(||Error::new(403,"SUBSCRIPTION_NOT_FOUND","No active subscription found for this group"))
    }

    // Ok(false) asks the caller to release its read snapshot and re-run all authorization
    // under BEGIN IMMEDIATE. Never upgrade a stale WAL reader or replay an old reset.
    pub(super) async fn validate(
        mut self,
        db: &mut SqliteConnection,
        config: &str,
        now: DateTime<Utc>,
        zone: Tz,
        writable: bool,
    ) -> Result<bool> {
        let us = now.timestamp_micros();
        let today = midnight(us, zone)?;
        let old = [
            self.daily_window_start_us,
            self.weekly_window_start_us,
            self.monthly_window_start_us,
        ];
        let activate = old == [None; 3];
        let next = if activate {
            [Some(today), Some(us), Some(us)]
        } else {
            let one_time = self.expires_at_us <= next_calendar_day(self.starts_at_us, zone)?;
            let daily = if !one_time && old[0].is_some_and(|v| v < today) {
                Some(today)
            } else {
                None
            };
            let legacy_midnight = midnight(self.starts_at_us, zone)?;
            [
                daily,
                periodic(
                    old[1],
                    self.starts_at_us,
                    legacy_midnight,
                    self.expires_at_us,
                    us,
                    7 * DAY,
                ),
                periodic(
                    old[2],
                    self.starts_at_us,
                    legacy_midnight,
                    self.expires_at_us,
                    us,
                    30 * DAY,
                ),
            ]
        };
        if next != [None; 3] {
            if !writable {
                return Ok(false);
            }
            sqlx::query("UPDATE user_subscriptions SET daily_window_start_us=coalesce(?,daily_window_start_us),weekly_window_start_us=coalesce(?,weekly_window_start_us),monthly_window_start_us=coalesce(?,monthly_window_start_us),daily_usage=CASE WHEN ? THEN '0' ELSE daily_usage END,weekly_usage=CASE WHEN ? THEN '0' ELSE weekly_usage END,monthly_usage=CASE WHEN ? THEN '0' ELSE monthly_usage END,updated_at_us=? WHERE user_id=? AND group_id=? AND deleted_at IS NULL AND status='active' AND expires_at_us>?")
                .bind(next[0]).bind(next[1]).bind(next[2]).bind(!activate && next[0].is_some()).bind(!activate && next[1].is_some()).bind(!activate && next[2].is_some()).bind(us).bind(&self.user_id).bind(&self.group_id).bind(us).execute(&mut *db).await?;
            self = Self::load(db, &self.user_id, &self.group_id, now).await?;
        }
        let config: Value = serde_json::from_str(config)?;
        if let Some(window) = exceeded_subscription_window(
            &config,
            [&self.daily_usage, &self.weekly_usage, &self.monthly_usage],
        )? {
            let reason = window.to_ascii_uppercase();
            return Err(Error::new(
                429,
                "USAGE_LIMIT_EXCEEDED",
                &format!(
                    "error: code=429 reason=\"{reason}_LIMIT_EXCEEDED\" message=\"{window} usage limit exceeded\" metadata=map[]"
                ),
            ));
        }
        Ok(true)
    }
}

pub(super) fn exceeded_subscription_window(
    config: &Value,
    usage: [&str; 3],
) -> Result<Option<&'static str>> {
    let config = config.as_object().ok_or_else(Error::storage)?;
    for (window, raw) in ["daily", "weekly", "monthly"].into_iter().zip(usage) {
        let used = point_units(raw, 10).map_err(|_| Error::storage())?;
        if used < 0 {
            return Err(Error::storage());
        }
        if let Some(cap) = config
            .get(&format!("{window}_limit_usd"))
            .filter(|v| !v.is_null())
        {
            let cap = point_units(cap.as_number().ok_or_else(Error::storage)?.as_str(), 10)
                .map_err(|_| Error::storage())?;
            if cap > 0 && used > cap {
                return Ok(Some(window));
            }
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(s: &str) -> i64 {
        DateTime::parse_from_rfc3339(s).unwrap().timestamp_micros()
    }
    #[test]
    fn daily_period_is_calendar_time_but_weekly_period_is_elapsed_time() {
        let zone = chrono_tz::America::New_York;
        for (start, end, hours) in [
            ("2026-10-31T12:00:00-04:00", "2026-11-01T12:00:00-05:00", 25),
            ("2026-03-07T12:00:00-05:00", "2026-03-08T12:00:00-04:00", 23),
        ] {
            assert_eq!(next_calendar_day(at(start), zone).ok(), Some(at(end)));
            assert_eq!(at(end) - at(start), hours * DAY / 24);
        }
        let start = at("2026-10-31T12:00:00-04:00");
        let legacy = at("2026-10-31T00:00:00-04:00");
        assert_eq!(midnight(start, zone).ok(), Some(legacy));
        assert_eq!(
            periodic(
                Some(legacy),
                start,
                legacy,
                start + 20 * DAY,
                start + 7 * DAY - 1,
                7 * DAY
            ),
            None
        );
        assert_eq!(
            periodic(
                Some(legacy),
                start,
                legacy,
                start + 20 * DAY,
                start + 14 * DAY,
                7 * DAY
            ),
            Some(start + 14 * DAY)
        );
        assert_eq!(
            periodic(
                Some(legacy),
                start,
                legacy,
                start + 7 * DAY,
                start + 7 * DAY,
                7 * DAY
            ),
            None
        );
    }
}
