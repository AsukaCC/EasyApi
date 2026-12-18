use crate::settings::ops::QuotaDefaults;
use chrono::{DateTime, Duration, Utc};
use serde_json::{Map, Value};

/// Only trusted OAuth parent snapshots may use a balance to pass inherited gates.
pub(super) fn credit(extra: &Map<String, Value>, now: DateTime<Utc>) -> Option<bool> {
    let snapshot = extra.get("codex_credits_snapshot")?;
    let age = now
        .timestamp()
        .checked_sub(snapshot["fetched_at"].as_i64()?)?;
    if !(0..300).contains(&age) {
        return None;
    }
    let credits = &snapshot["credits"];
    if credits["unlimited"] == true {
        return Some(true);
    }
    let value = &credits["balance"];
    let balance = value
        .as_f64()
        .or_else(|| value.as_str()?.trim().parse().ok())?;
    balance.is_finite().then_some(balance > 0.0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Gate {
    Allow,
    Pause,
    NeedCredit,
}

pub(super) fn decision(
    extra: &Map<String, Value>,
    defaults: QuotaDefaults,
    now: DateTime<Utc>,
    eligible: bool,
) -> Gate {
    let observed = extra
        .get("codex_usage_updated_at")
        .and_then(Value::as_str)
        .and_then(|v| v.parse::<DateTime<Utc>>().ok());
    let stale = observed.is_some_and(|at| now - at >= Duration::hours(2));
    let windows = super::openai_quota::passive_windows(Some(extra), now);
    let mut inherited = false;
    for (window, key, default) in [
        ("5h", "five_hour", defaults.default_threshold_5h),
        ("7d", "seven_day", defaults.default_threshold_7d),
    ] {
        let Some(usage) = windows[key]["utilization"].as_f64() else {
            continue;
        };
        // A stale exhausted weekly sample still requires credit until its own reset.
        inherited |= eligible && usage >= 100.0;
        if stale
            || extra
                .get(&format!("auto_pause_{window}_disabled"))
                .is_some_and(|v| {
                    v == true
                        || v.as_f64().is_some_and(|n| n != 0.0)
                        || v.as_str().is_some_and(|s| {
                            matches!(s.trim(), "true" | "True" | "TRUE" | "1" | "t" | "T")
                        })
                })
        {
            continue;
        }
        let explicit = extra
            .get(&format!("auto_pause_{window}_threshold"))
            .and_then(|v| v.as_f64().or_else(|| v.as_str()?.trim().parse().ok()))
            .filter(|v| *v > 0.0 && v.is_finite());
        let threshold = explicit.unwrap_or(default).clamp(0.0, 1.0);
        if threshold > 0.0 && usage / 100.0 >= threshold {
            if explicit.is_some() && threshold < 1.0 {
                return Gate::Pause;
            }
            inherited = true;
        }
    }
    if !inherited {
        return Gate::Allow;
    }
    if !eligible {
        return Gate::Pause;
    }
    match credit(extra, now) {
        Some(true) => Gate::Allow,
        Some(false) => Gate::Pause,
        None => Gate::NeedCredit,
    }
}

pub(super) fn by_quota(
    extra: Option<&Map<String, Value>>,
    defaults: QuotaDefaults,
    now: DateTime<Utc>,
    eligible: bool,
) -> bool {
    extra.is_some_and(|extra| decision(extra, defaults, now, eligible) != Gate::Allow)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn codex_quota_pause_obeys_reset_and_snapshot_age() {
        let now = DateTime::from_timestamp(1800000000, 0).unwrap();
        let mut extra = json!({"auto_pause_5h_threshold":"0.8", "codex_5h_used_percent":80});
        assert!(by_quota(extra.as_object(), Default::default(), now, false));
        extra["auto_pause_5h_disabled"] = json!("true");
        assert!(!by_quota(extra.as_object(), Default::default(), now, false));
        extra["auto_pause_5h_disabled"] = json!(false);
        extra["codex_usage_updated_at"] = json!(now - Duration::hours(2));
        assert!(!by_quota(extra.as_object(), Default::default(), now, false));
        extra["codex_usage_updated_at"] = json!(now - Duration::seconds(11));
        extra["codex_5h_reset_after_seconds"] = json!(10);
        assert!(!by_quota(extra.as_object(), Default::default(), now, false));
        extra["codex_5h_reset_at"] = json!(now + Duration::seconds(3));
        assert!(by_quota(extra.as_object(), Default::default(), now, false));
    }
}

#[test]
fn credit_relief_obeys_identity_expiry_hard_limits_and_reset() {
    let now = DateTime::from_timestamp(1800000000, 0).unwrap();
    let mut v = serde_json::json!({"codex_usage_updated_at":now-Duration::days(1),"codex_7d_used_percent":100,"codex_7d_reset_at":now+Duration::hours(1),"codex_credits_snapshot":{"fetched_at":now.timestamp(),"credits":{"balance":"0.00001"}}});
    let gate = |v: &Value| decision(v.as_object().unwrap(), Default::default(), now, true);
    assert_eq!(gate(&v), Gate::Allow);
    for (age, expected) in [
        (-1, Gate::NeedCredit),
        (299, Gate::Allow),
        (300, Gate::NeedCredit),
    ] {
        v["codex_credits_snapshot"]["fetched_at"] = (now.timestamp() - age).into();
        assert_eq!(gate(&v), expected);
    }
    v["codex_credits_snapshot"]["fetched_at"] = now.timestamp().into();
    v["codex_credits_snapshot"]["credits"]["balance"] = "0".into();
    assert_eq!(gate(&v), Gate::Pause);
    v["codex_7d_reset_at"] = serde_json::json!(now);
    assert_eq!(gate(&v), Gate::Allow);
    v["codex_usage_updated_at"] = serde_json::json!(now);
    v["codex_5h_used_percent"] = 95.into();
    v["auto_pause_5h_threshold"] = 0.9.into();
    v["codex_credits_snapshot"]["credits"]["unlimited"] = true.into();
    assert_eq!(gate(&v), Gate::Pause);
    v["auto_pause_5h_threshold"] = 1.0.into();
    v["codex_5h_used_percent"] = 100.into();
    assert_eq!(gate(&v), Gate::Allow);
    assert_eq!(
        decision(v.as_object().unwrap(), Default::default(), now, false),
        Gate::Pause
    );
}
