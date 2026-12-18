//! Operator settings only. Provider snapshots and cooldowns are never form input.
use super::{Error, Object, StatusCode, Value};
use crate::accounts::Result;
use chrono::{DateTime, Utc};

pub(in crate::accounts) const KEYS: [&str; 5] = [
    "auto_reset_credit_enabled",
    "auto_reset_credit_5h_disabled",
    "auto_reset_credit_7d_disabled",
    "auto_reset_credit_5h_threshold",
    "auto_reset_credit_7d_threshold",
];
fn invalid(code: &'static str, message: &'static str) -> Error {
    Error::ProxyFailure(StatusCode::BAD_REQUEST, code, message)
}
pub(in crate::accounts) fn normalize(
    platform: &str,
    kind: &str,
    shadow: bool,
    extra: &mut Object,
) -> Result<()> {
    extra.remove("codex_auto_reset_credit_state");
    if !KEYS.iter().any(|key| extra.contains_key(*key)) {
        return Ok(());
    }
    if platform != "openai" || kind != "oauth" || shadow {
        return Err(invalid(
            "OPENAI_AUTO_RESET_CREDIT_ACCOUNT_INVALID",
            "automatic reset credits require an OpenAI OAuth parent account",
        ));
    }
    let [enabled, short, long, short_at, long_at] = KEYS;
    if extra.get(enabled).is_some_and(|v| !v.is_boolean()) {
        return Err(invalid(
            "OPENAI_AUTO_RESET_CREDIT_ENABLED_INVALID",
            "auto_reset_credit_enabled must be a boolean",
        ));
    }
    if [short, long]
        .iter()
        .any(|k| extra.get(*k).is_some_and(|v| !v.is_boolean()))
    {
        return Err(invalid(
            "OPENAI_AUTO_RESET_CREDIT_CONDITION_INVALID",
            "disabled flags must be booleans",
        ));
    }
    let active = extra.get(enabled) == Some(&Value::Bool(true));
    if active
        && [short, long]
            .iter()
            .all(|k| extra.get(*k) == Some(&Value::Bool(true)))
    {
        return Err(invalid(
            "OPENAI_AUTO_RESET_CREDIT_CONDITION_REQUIRED",
            "select at least one reset window",
        ));
    }
    for key in [short_at, long_at] {
        if let Some(value) = extra.get(key) {
            let threshold = value
                .as_f64()
                .or_else(|| value.as_str()?.trim().parse().ok())
                .filter(|v| (0.001..=1.0).contains(v))
                .ok_or_else(|| {
                    invalid(
                        "OPENAI_AUTO_RESET_CREDIT_THRESHOLD_INVALID",
                        "reset threshold must be between 0.001 and 1.0",
                    )
                })?;
            extra.insert(key.into(), threshold.into());
        } else if active {
            extra.insert(key.into(), 1.0.into());
        }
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
    incoming.remove("codex_auto_reset_credit_state");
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
    saved.extend(config);
    Ok(())
}

pub(super) fn triggered(extra: &Object, snapshot: &Object, now: DateTime<Utc>) -> bool {
    let [enabled, short, long, short_at, long_at] = KEYS;
    if extra.get(enabled) != Some(&Value::Bool(true)) {
        return false;
    }
    if snapshot
        .get("codex_usage_updated_at")
        .and_then(Value::as_str)
        .and_then(|v| v.parse::<DateTime<Utc>>().ok())
        .is_some_and(|v| now - v >= chrono::Duration::hours(2))
    {
        return false;
    }
    let windows = super::windows::view(Some(snapshot), now);
    [(short, short_at, "five_hour"), (long, long_at, "seven_day")]
        .into_iter()
        .any(|(disabled, threshold, window)| {
            let at = extra.get(threshold).and_then(Value::as_f64).unwrap_or(1.0);
            extra.get(disabled) != Some(&Value::Bool(true))
                && (0.001..=1.0).contains(&at)
                && windows[window]["utilization"]
                    .as_f64()
                    .is_some_and(|percent| percent / 100.0 >= at)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn reset_opt_in_only_for_parent_and_selected_unexpired_window() {
        let now = DateTime::from_timestamp(1800000000, 0).unwrap();
        let mut snapshot = json!({"codex_5h_used_percent":80,"codex_7d_used_percent":100});
        let mut config = Object::new();
        assert!(!triggered(&config, snapshot.as_object().unwrap(), now));
        config.insert(KEYS[0].into(), true.into());
        config.insert(KEYS[2].into(), true.into());
        config.insert(KEYS[3].into(), "0.8".into());
        assert!(normalize("openai", "oauth", true, &mut config).is_err());
        assert!(normalize("openai", "apikey", false, &mut config).is_err());
        assert!(normalize("openai", "oauth", false, &mut config).is_ok());
        assert_eq!(config[KEYS[4]], 1.0);
        assert!(triggered(&config, snapshot.as_object().unwrap(), now));
        snapshot["codex_5h_reset_at"] = json!(now);
        assert!(!triggered(&config, snapshot.as_object().unwrap(), now));
        config.insert(KEYS[1].into(), true.into());
        assert!(normalize("openai", "oauth", false, &mut config).is_err());
        config.remove(KEYS[1]);
        for invalid in [
            json!(-1),
            json!(0.0001),
            json!(1.1),
            json!("NaN"),
            json!(null),
        ] {
            config.insert(KEYS[3].into(), invalid);
            assert!(normalize("openai", "oauth", false, &mut config).is_err());
        }
    }
}
