use crate::{
    groups::{point_number, point_units},
    usage_history::midnight,
};
use anyhow::{Context, ensure};
use chrono::{DateTime, Datelike, Days, Utc};
use chrono_tz::Tz;
use sqlx::SqliteConnection;

#[derive(sqlx::FromRow)]
struct Quota {
    daily_limit_usd: Option<String>,
    weekly_limit_usd: Option<String>,
    monthly_limit_usd: Option<String>,
    daily_usage_usd: String,
    weekly_usage_usd: String,
    monthly_usage_usd: String,
    daily_window_start: Option<i64>,
    weekly_window_start: Option<i64>,
    monthly_window_start: Option<i64>,
}

/// Both Antigravity route prefixes supply a platform even when ungrouped
/// scheduling is enabled. Other ungrouped routes only have a provider fallback.
pub(super) fn target<'a>(group: Option<&str>, platform: &'a str) -> Option<&'a str> {
    (!platform.is_empty() && (group.is_some() || platform == "antigravity")).then_some(platform)
}

async fn load(
    db: &mut SqliteConnection,
    user: &str,
    platform: &str,
) -> sqlx::Result<Option<Quota>> {
    sqlx::query_as("SELECT * FROM user_platform_quotas WHERE user_id=? AND platform=? AND deleted_at IS NULL
        AND (daily_limit_usd IS NOT NULL OR weekly_limit_usd IS NOT NULL OR monthly_limit_usd IS NOT NULL)")
        .bind(user).bind(platform).fetch_optional(db).await
}

struct Window<'a> {
    limit: Option<&'a str>,
    usage: &'a str,
    start: Option<i64>,
    current: i64,
    next: i64,
    message: &'static str,
}

impl Quota {
    fn windows(&self, now: DateTime<Utc>, zone: Tz) -> anyhow::Result<[Window<'_>; 3]> {
        const MONTH: i64 = 30 * 86400 * 1_000_000;
        let date = now.with_timezone(&zone).date_naive();
        let monday = date - Days::new(date.weekday().num_days_from_monday().into());
        let at = now.timestamp_micros();
        let month = self
            .monthly_window_start
            .filter(|s| at.saturating_sub(*s) < MONTH)
            .unwrap_or(at);
        Ok([
            Window {
                limit: self.daily_limit_usd.as_deref(),
                usage: &self.daily_usage_usd,
                start: self.daily_window_start,
                current: midnight(date, zone),
                next: midnight(date + Days::new(1), zone),
                message: "Daily usage quota exhausted for this platform.",
            },
            Window {
                limit: self.weekly_limit_usd.as_deref(),
                usage: &self.weekly_usage_usd,
                start: self.weekly_window_start,
                current: midnight(monday, zone),
                next: midnight(monday + Days::new(7), zone),
                message: "Weekly usage quota exhausted for this platform.",
            },
            Window {
                limit: self.monthly_limit_usd.as_deref(),
                usage: &self.monthly_usage_usd,
                start: self.monthly_window_start,
                current: month,
                next: month.checked_add(MONTH).context("invalid quota window")?,
                message: "Monthly usage quota exhausted for this platform.",
            },
        ])
    }
}

fn units(s: &str) -> anyhow::Result<i128> {
    let n = point_units(s, 10).ok().context("invalid quota amount")?;
    ensure!(n >= 0, "negative quota amount");
    Ok(n)
}

pub(super) async fn check(
    db: &mut SqliteConnection,
    user: &str,
    platform: &str,
    now: DateTime<Utc>,
    zone: Tz,
) -> super::Result<()> {
    let Some(row) = load(db, user, platform).await? else {
        return Ok(());
    };
    for w in row
        .windows(now, zone)
        .map_err(|_| super::Error::storage())?
    {
        let Some(limit) = w.limit else { continue };
        let used = if w.start.is_some_and(|start| start >= w.current) {
            units(w.usage).map_err(|_| super::Error::storage())?
        } else {
            0
        };
        if used >= units(limit).map_err(|_| super::Error::storage())? {
            let mut err = super::Error::new(429, "rate_limit_exceeded", w.message);
            err.3 = Some(Box::new(
                ((w.next.div_euclid(1_000_000) - now.timestamp()).max(1) as u64).into(),
            ));
            return Err(err);
        }
    }
    Ok(())
}

pub(super) async fn increment(
    db: &mut SqliteConnection,
    user: &str,
    platform: &str,
    cost: &str,
    now: DateTime<Utc>,
    zone: Tz,
) -> anyhow::Result<()> {
    let Some(row) = load(db, user, platform).await? else {
        return Ok(());
    };
    let delta = units(cost)?;
    let windows = row.windows(now, zone)?;
    // The source writer resets day/week when the saved start differs from local midnight.
    // A rolling month retains its own start until the full 30 days have elapsed.
    let mut query=sqlx::query("UPDATE user_platform_quotas SET daily_usage_usd=?,daily_window_start=?,
        weekly_usage_usd=?,weekly_window_start=?,monthly_usage_usd=?,monthly_window_start=?,updated_at=?
        WHERE user_id=? AND platform=? AND deleted_at IS NULL");
    for w in windows {
        let previous = if w.start == Some(w.current) {
            units(w.usage)?
        } else {
            0
        };
        let next = previous
            .checked_add(delta)
            .filter(|n| *n < 10_i128.pow(20))
            .context("platform quota overflow")?;
        query = query
            .bind(point_number(next, 10).to_string())
            .bind(w.current);
    }
    let result = query
        .bind(now.timestamp_micros())
        .bind(user)
        .bind(platform)
        .execute(db)
        .await?;
    ensure!(
        result.rows_affected() == 1,
        "platform quota changed during settlement"
    );
    Ok(())
}
