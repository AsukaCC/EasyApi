use super::{Error, Result};
use chrono::{DateTime, Datelike, Duration, NaiveDateTime, Offset, SecondsFormat, TimeZone, Utc};
use chrono_tz::Tz;
use serde_json::{Map, Number, Value};

type Extra = Map<String, Value>;

pub(super) async fn reset(
    store: &crate::Store,
    who: &crate::auth::Subject,
    id: &str,
) -> Result<Value> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    crate::proxies::authorize_write(&mut tx, who).await?;
    let (shadow, envelope): (bool, Vec<u8>) = sqlx::query_as(
        "SELECT a.parent_account_id IS NOT NULL AND a.quota_dimension='spark', d.envelope
         FROM managed_upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id
         WHERE a.id=? AND a.deleted_at IS NULL",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Error::AccountNotFound)?;
    if shadow {
        return Err(Error::ProxyFailure(
            axum::http::StatusCode::BAD_REQUEST,
            "SPARK_SHADOW_NO_QUOTA_RESET",
            "cannot reset quota for a spark shadow account; manage it on the parent account",
        ));
    }
    let mut fields = super::crypto::open(&store.1, id, &envelope)?;
    let extra = fields.extra.get_or_insert_with(Extra::new);
    for key in ["quota_used", "quota_daily_used", "quota_weekly_used"] {
        extra.insert(key.into(), 0.into());
    }
    for key in [
        "quota_daily_start",
        "quota_weekly_start",
        "quota_daily_reset_at",
        "quota_weekly_reset_at",
    ] {
        extra.remove(key);
    }
    sqlx::query("UPDATE upstream_account_data SET envelope=?,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE account_id=?")
        .bind(super::crypto::seal(&store.1,id,&fields)?).bind(id).execute(&mut *tx).await?;
    super::record_change(&mut tx, id).await?;
    let result = super::list::detail(&mut tx, store, id).await?;
    tx.commit().await?;
    Ok(result)
}
mod alerts;
mod meter;
pub(crate) use meter::charge;
pub(super) use meter::{eligibility, known_field};
const CONFIG: &[&str] = &[
    "quota_notify_daily_enabled",
    "quota_notify_daily_threshold",
    "quota_notify_daily_threshold_type",
    "quota_notify_weekly_enabled",
    "quota_notify_weekly_threshold",
    "quota_notify_weekly_threshold_type",
    "quota_notify_total_enabled",
    "quota_notify_total_threshold",
    "quota_notify_total_threshold_type",
    "quota_limit",
    "quota_daily_limit",
    "quota_weekly_limit",
    "quota_reset_timezone",
    "quota_daily_reset_mode",
    "quota_daily_reset_hour",
    "quota_weekly_reset_mode",
    "quota_weekly_reset_day",
    "quota_weekly_reset_hour",
];
const USAGE: &[&str] = &[
    "quota_used",
    "quota_daily_used",
    "quota_daily_start",
    "quota_weekly_used",
    "quota_weekly_start",
];
const RESET: &[&str] = &["quota_daily_reset_at", "quota_weekly_reset_at"];

fn number(extra: &Extra, key: &str) -> Number {
    match extra.get(key) {
        Some(Value::Number(n)) => n.clone(),
        Some(Value::String(s)) => s.trim().parse().unwrap_or_else(|_| 0.into()),
        _ => 0.into(),
    }
}

fn zone_name(extra: &Extra) -> &str {
    extra
        .get("quota_reset_timezone")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("UTC")
}

// time.Date first probes the zone at the wall time interpreted as UTC, then
// corrects its offset at the candidate instant. This also resolves DST folds and gaps.
fn local_date(tz: Tz, wall: NaiveDateTime) -> DateTime<Utc> {
    let offset = |t| {
        Duration::seconds(i64::from(
            tz.offset_from_utc_datetime(&t).fix().local_minus_utc(),
        ))
    };
    let candidate = wall - offset(wall);
    (wall - offset(candidate)).and_utc()
}

struct Window {
    fixed: bool,
    hour: i64,
    day: i64,
    start: DateTime<Utc>,
    next: DateTime<Utc>,
}

fn window(extra: &Extra, dim: &str, tz: Tz, now: DateTime<Utc>) -> Window {
    let weekly = dim == "weekly";
    let period = if weekly { 7 } else { 1 };
    let hour = number(extra, &format!("quota_{dim}_reset_hour"))
        .as_f64()
        .unwrap_or_default() as i64;
    let day = if extra.contains_key("quota_weekly_reset_day") {
        number(extra, "quota_weekly_reset_day")
            .as_f64()
            .unwrap_or_default() as i64
    } else {
        1
    };
    let local = now.with_timezone(&tz);
    let today = local_date(
        tz,
        local
            .date_naive()
            .and_hms_opt(
                if (0..24).contains(&hour) {
                    hour as u32
                } else {
                    0
                },
                0,
                0,
            )
            .expect("valid reset hour"),
    );
    let wall = today.with_timezone(&tz).naive_local();
    let weekday = i64::from(wall.weekday().num_days_from_sunday());
    let target = if (0..7).contains(&day) { day } else { 1 };
    let mut forward = if weekly {
        (target - weekday).rem_euclid(7)
    } else {
        0
    };
    if forward == 0 && now >= today {
        forward = period;
    }
    let boundary = |days| local_date(tz, wall + Duration::days(days));
    Window {
        fixed: extra
            .get(&format!("quota_{dim}_reset_mode"))
            .and_then(Value::as_str)
            == Some("fixed"),
        hour,
        day,
        start: boundary(forward - period),
        next: boundary(forward),
    }
}

fn start(extra: &Extra, dim: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(extra.get(&format!("quota_{dim}_start"))?.as_str()?)
        .ok()
        .map(|t| t.to_utc())
}

pub(super) fn prepare(extra: &mut Extra, now: DateTime<Utc>) -> Result<()> {
    for key in ["quota_limit", "quota_daily_limit", "quota_weekly_limit"] {
        if meter::units(extra, key).is_none() {
            return Err(Error::Bad("Invalid upstream usage limit"));
        }
    }
    let tz = zone_name(extra).parse().map_err(|_| {
        Error::Bad("invalid quota_reset_timezone: must be a valid IANA timezone name")
    })?;
    for dim in ["daily", "weekly"] {
        if extra
            .get(&format!("quota_{dim}_reset_mode"))
            .and_then(Value::as_str)
            .is_some_and(|mode| !matches!(mode, "fixed" | "rolling"))
        {
            return Err(Error::Bad(if dim == "daily" {
                "quota_daily_reset_mode must be 'rolling' or 'fixed'"
            } else {
                "quota_weekly_reset_mode must be 'rolling' or 'fixed'"
            }));
        }
        let w = window(extra, dim, tz, now);
        if dim == "weekly" && !(0..7).contains(&w.day) {
            return Err(Error::Bad(
                "quota_weekly_reset_day must be between 0 (Sunday) and 6 (Saturday)",
            ));
        }
        if !(0..24).contains(&w.hour) {
            return Err(Error::Bad(if dim == "daily" {
                "quota_daily_reset_hour must be between 0 and 23"
            } else {
                "quota_weekly_reset_hour must be between 0 and 23"
            }));
        }
        let reset = format!("quota_{dim}_reset_at");
        if w.fixed {
            extra.insert(
                reset,
                w.next.to_rfc3339_opts(SecondsFormat::Secs, true).into(),
            );
            if number(extra, &format!("quota_{dim}_limit"))
                .as_f64()
                .unwrap_or_default()
                > 0.0
                && start(extra, dim).is_none_or(|s| s < w.start)
            {
                extra.insert(
                    format!("quota_{dim}_start"),
                    w.start.to_rfc3339_opts(SecondsFormat::Secs, true).into(),
                );
                extra.insert(format!("quota_{dim}_used"), 0.into());
            }
        } else {
            extra.remove(&reset);
        }
    }
    Ok(())
}

pub(super) fn edit(saved: &mut Extra, input: &mut Extra, now: DateTime<Utc>) -> Result<()> {
    for &key in CONFIG {
        if let Some(value) = input.remove(key) {
            saved.insert(key.into(), value);
        } else {
            saved.remove(key);
        }
    }
    for &key in USAGE.iter().chain(RESET) {
        input.remove(key);
    }
    prepare(saved, now)
}

pub(super) fn project(saved: &Extra, detail: &mut Value, now: DateTime<Utc>) {
    if eligibility(Some(saved), now).is_none() {
        detail["quota_exhausted"] = true.into();
        detail["schedulable"] = false.into();
    }
    for &key in CONFIG.iter().chain(USAGE).chain(RESET) {
        if let Some(v) = saved
            .get(key)
            .filter(|v| v.is_string() || v.is_number() || v.is_boolean())
        {
            detail["extra"][key] = v.clone();
        }
    }
    let tz = zone_name(saved).parse().unwrap_or(chrono_tz::UTC);
    for dim in ["daily", "weekly", "total"] {
        let enabled = format!("quota_notify_{dim}_enabled");
        if saved.get(&enabled).and_then(Value::as_bool) == Some(true) {
            detail[enabled] = true.into();
        }
        let threshold = format!("quota_notify_{dim}_threshold");
        let value = number(saved, &threshold);
        if value.as_f64().is_some_and(|n| n > 0.0) {
            detail[threshold] = value.into();
        }
    }
    if number(saved, "quota_limit").as_f64().unwrap_or_default() > 0.0 {
        detail["quota_limit"] = number(saved, "quota_limit").into();
        detail["quota_used"] = number(saved, "quota_used").into();
    }
    for dim in ["daily", "weekly"] {
        let key = |field: &str| format!("quota_{dim}_{field}");
        let w = window(saved, dim, tz, now);
        let limit = number(saved, &key("limit"));
        if limit.as_f64().unwrap_or_default() > 0.0 {
            detail[key("limit")] = limit.into();
            let threshold = if w.fixed {
                w.start
            } else {
                now - Duration::days(if dim == "daily" { 1 } else { 7 })
            };
            detail[key("used")] =
                if start(saved, dim).is_some_and(|s| s > threshold || w.fixed && s == threshold) {
                    number(saved, &key("used")).into()
                } else {
                    0.into()
                };
        }
        if w.fixed {
            detail[key("reset_mode")] = "fixed".into();
            detail[key("reset_hour")] = w.hour.into();
            if dim == "weekly" {
                detail[key("reset_day")] = w.day.into();
            }
            detail["quota_reset_timezone"] = zone_name(saved).into();
        }
        if let Some(at) = saved
            .get(&key("reset_at"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            detail[key("reset_at")] = at.into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn spring_transition_and_exact_reset() {
        let now = "2024-03-10T13:00:00Z".parse().unwrap();
        let mut extra = json!({"quota_daily_reset_mode":"fixed","quota_daily_reset_hour":9,
            "quota_reset_timezone":"America/New_York","quota_daily_limit":10,"quota_daily_used":4,
            "quota_daily_start":"2024-03-10T13:00:00Z"})
        .as_object()
        .unwrap()
        .clone();
        assert!(prepare(&mut extra, now).is_ok());
        let mut detail = json!({"extra":{}});
        project(&extra, &mut detail, now);
        assert_eq!(detail["quota_daily_used"], 4);
        assert_eq!(detail["quota_daily_reset_at"], "2024-03-11T13:00:00Z");
        assert!(prepare(&mut extra, "2024-03-09T15:00:00Z".parse().unwrap()).is_ok());
        assert_eq!(extra["quota_daily_reset_at"], "2024-03-10T13:00:00Z");
        extra.remove("quota_daily_reset_mode");
        project(&extra, &mut detail, "2024-03-11T13:00:00Z".parse().unwrap());
        assert_eq!(detail["quota_daily_used"], 0);
        assert_eq!(extra["quota_daily_used"], 4);
    }
}
