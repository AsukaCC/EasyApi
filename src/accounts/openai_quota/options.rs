//! Operator settings only. Provider snapshots and cooldowns are never form input.
use super::{Error, Object, StatusCode, Value};
use crate::accounts::Result;
use chrono::{DateTime, Utc};

const ENABLED: &str = "auto_reset_credit_enabled";
const WEEKLY_DISABLED: &str = "auto_reset_credit_7d_disabled";
const WEEKLY_THRESHOLD: &str = "auto_reset_credit_7d_threshold";
pub(super) const LEAD_MINUTES: &str = "auto_reset_credit_lead_minutes";
const MIN_RESET_DAYS: &str = "auto_reset_credit_7d_min_reset_days";
pub(in crate::accounts) const KEYS: [&str; 5] = [
    ENABLED,
    WEEKLY_DISABLED,
    WEEKLY_THRESHOLD,
    LEAD_MINUTES,
    MIN_RESET_DAYS,
];
// Older account envelopes may still contain these keys during routing.
pub(in crate::accounts) const RETIRED: [&str; 2] = [
    "auto_reset_credit_5h_disabled",
    "auto_reset_credit_5h_threshold",
];

fn invalid(code: &'static str, message: &'static str) -> Error {
    Error::ProxyFailure(StatusCode::BAD_REQUEST, code, message)
}

fn discard_legacy(extra: &mut Object) {
    extra.remove("codex_auto_reset_credit_state");
    for key in RETIRED {
        extra.remove(key);
    }
}

pub(in crate::accounts) fn normalize(
    platform: &str,
    kind: &str,
    shadow: bool,
    extra: &mut Object,
) -> Result<()> {
    discard_legacy(extra);
    if !KEYS.iter().any(|key| extra.contains_key(*key)) {
        return Ok(());
    }
    if platform != "openai" || kind != "oauth" || shadow {
        return Err(invalid(
            "OPENAI_AUTO_RESET_CREDIT_ACCOUNT_INVALID",
            "automatic reset credits require an OpenAI OAuth parent account",
        ));
    }
    for key in [WEEKLY_THRESHOLD, LEAD_MINUTES, MIN_RESET_DAYS] {
        if extra
            .get(key)
            .is_some_and(|value| value.is_null() || value == "")
        {
            extra.remove(key);
        }
    }
    for (key, max) in [(LEAD_MINUTES, 10080), (MIN_RESET_DAYS, 7)] {
        if extra
            .get(key)
            .is_some_and(|v| v.as_u64().is_none_or(|n| n > max))
        {
            return Err(invalid(
                "OPENAI_AUTO_RESET_CREDIT_TIME_INVALID",
                "lead minutes must be 0-10080 and weekly reset days must be 0-7",
            ));
        }
    }
    if extra.get(ENABLED).is_some_and(|v| !v.is_boolean()) {
        return Err(invalid(
            "OPENAI_AUTO_RESET_CREDIT_ENABLED_INVALID",
            "auto_reset_credit_enabled must be a boolean",
        ));
    }
    if extra.get(WEEKLY_DISABLED).is_some_and(|v| !v.is_boolean()) {
        return Err(invalid(
            "OPENAI_AUTO_RESET_CREDIT_CONDITION_INVALID",
            "weekly disabled flag must be a boolean",
        ));
    }
    if let Some(value) = extra.get(WEEKLY_THRESHOLD) {
        let threshold = value
            .as_f64()
            .or_else(|| value.as_str()?.trim().parse().ok())
            .filter(|v| (0.0..=1.0).contains(v))
            .ok_or_else(|| {
                invalid(
                    "OPENAI_AUTO_RESET_CREDIT_THRESHOLD_INVALID",
                    "weekly reset threshold must be between 0 and 1",
                )
            })?;
        extra.insert(WEEKLY_THRESHOLD.into(), threshold.into());
    }
    Ok(())
}

pub(in crate::accounts) fn merge(
    platform: &str,
    kind: &str,
    shadow: bool,
    saved: &mut Object,
    incoming: &mut Object,
) -> Result<()> {
    discard_legacy(incoming);
    if !KEYS.iter().any(|key| incoming.contains_key(*key)) {
        return Ok(());
    }
    let mut config = Object::new();
    for key in KEYS {
        if let Some(v) = incoming.remove(key).or_else(|| saved.get(key).cloned()) {
            config.insert(key.into(), v);
        }
    }
    normalize(platform, kind, shadow, &mut config)?;
    for key in KEYS {
        saved.remove(key);
    }
    discard_legacy(saved);
    saved.extend(config);
    Ok(())
}

pub(super) fn triggered(
    extra: &Object,
    snapshot: &Object,
    now: DateTime<Utc>,
    config: &crate::settings::platform_gateway::Settings,
) -> bool {
    if extra.get(ENABLED) != Some(&Value::Bool(true))
        || extra.get(WEEKLY_DISABLED) == Some(&Value::Bool(true))
    {
        return false;
    }
    let threshold = match extra.get(WEEKLY_THRESHOLD).and_then(Value::as_f64) {
        Some(used) => used,
        None if config.reset_weekly => f64::from(100 - config.weekly_remaining) / 100.0,
        None => return false,
    };
    let platform_days = if config.reset_weekly {
        config.weekly_min_reset_days
    } else {
        0
    };
    let days = extra
        .get(MIN_RESET_DAYS)
        .and_then(Value::as_u64)
        .unwrap_or(u64::from(platform_days));
    if snapshot
        .get("codex_usage_updated_at")
        .and_then(Value::as_str)
        .and_then(|v| v.parse::<DateTime<Utc>>().ok())
        .is_some_and(|v| now - v >= chrono::Duration::hours(2))
    {
        return false;
    }
    let windows = super::windows::view(Some(snapshot), now);
    let week = &windows["seven_day"];
    days <= 7
        && week["remaining_seconds"].as_u64().unwrap_or(0) >= days * 86_400
        && week["utilization"]
            .as_f64()
            .is_some_and(|used| used > 0.0 && used / 100.0 >= threshold)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn reset_opt_in_only_for_parent_and_selected_unexpired_window() {
        let now = DateTime::from_timestamp(1800000000, 0).unwrap();
        let mut snapshot = json!({"codex_5h_used_percent":100,"codex_7d_used_percent":80});
        let mut config = Object::new();
        let mut gateway = crate::settings::platform_gateway::Settings::default();
        gateway.reset_weekly = true;
        gateway.weekly_remaining = 5;
        gateway.weekly_min_reset_days = 4;
        assert!(!triggered(
            &config,
            snapshot.as_object().unwrap(),
            now,
            &gateway
        ));
        config.insert(ENABLED.into(), true.into());
        config.insert(WEEKLY_THRESHOLD.into(), "0.8".into());
        assert!(normalize("openai", "oauth", true, &mut config).is_err());
        assert!(normalize("openai", "apikey", false, &mut config).is_err());
        assert!(normalize("openai", "oauth", false, &mut config).is_ok());
        assert!(!triggered(
            &config,
            snapshot.as_object().unwrap(),
            now,
            &gateway
        ));
        config.insert(MIN_RESET_DAYS.into(), json!(0));
        assert!(triggered(
            &config,
            snapshot.as_object().unwrap(),
            now,
            &gateway
        ));
        snapshot["codex_7d_reset_at"] = json!(now);
        assert!(!triggered(
            &config,
            snapshot.as_object().unwrap(),
            now,
            &gateway
        ));
        for invalid in [json!(-1), json!(1.1), json!("NaN")] {
            config.insert(WEEKLY_THRESHOLD.into(), invalid);
            assert!(normalize("openai", "oauth", false, &mut config).is_err());
        }
    }
}
