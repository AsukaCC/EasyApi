use axum::http::HeaderMap;
use chrono::{DateTime, Utc};
use serde_json::{Map, Value};

const REASON: &str = "anthropic_7d_oi_window_exhausted";
const MODEL: &str = "claude-fable-5";

pub(super) fn recovered(headers: &HeaderMap) -> bool {
    let header = |name: &str| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
    };
    header("anthropic-ratelimit-unified-7d_oi-utilization")
        .parse::<f64>()
        .is_ok_and(|u| (0.0..0.95).contains(&u))
        && !header("anthropic-ratelimit-unified-7d_oi-status")
            .trim()
            .eq_ignore_ascii_case("rejected")
        && !header("anthropic-ratelimit-unified-7d_oi-surpassed-threshold")
            .eq_ignore_ascii_case("true")
}

pub(super) fn clear_snapshot(extra: &mut Map<String, Value>, now: DateTime<Utc>) {
    if let Some(limits) = extra
        .get_mut("model_rate_limits")
        .and_then(Value::as_object_mut)
        && let Some(entry) = limits.get(MODEL)
        && entry["reason"].as_str() == Some(REASON)
        && entry["rate_limit_reset_at"]
            .as_str()
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .is_some_and(|reset| reset > now)
    {
        limits.remove(MODEL);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn recovery_needs_a_fresh_low_reading_without_a_block_signal() {
        let mut h = HeaderMap::new();
        for (value, expected) in [
            ("0", true),
            ("0.949", true),
            ("0.95", false),
            ("-1", false),
            ("NaN", false),
        ] {
            h.insert(
                "anthropic-ratelimit-unified-7d_oi-utilization",
                value.parse().unwrap(),
            );
            assert_eq!(recovered(&h), expected);
        }
        h.insert(
            "anthropic-ratelimit-unified-7d_oi-utilization",
            "0.1".parse().unwrap(),
        );
        h.insert(
            "anthropic-ratelimit-unified-7d_oi-status",
            "Rejected".parse().unwrap(),
        );
        assert!(!recovered(&h));
        h.remove("anthropic-ratelimit-unified-7d_oi-status");
        h.insert(
            "anthropic-ratelimit-unified-7d_oi-surpassed-threshold",
            "TRUE".parse().unwrap(),
        );
        assert!(!recovered(&h));
    }

    #[test]
    fn clears_only_the_active_window_reason() {
        let now = DateTime::from_timestamp(100, 0).unwrap();
        for (reason, time, keep) in [
            (REASON, "1970-01-01T00:01:41Z", false),
            (REASON, "1970-01-01T00:01:40Z", true),
            ("manual", "1970-01-01T00:01:41Z", true),
        ] {
            let mut extra = json!({"model_rate_limits":{"claude-fable-5":{"reason":reason,"rate_limit_reset_at":time},"other":{"reason":"other"}}});
            clear_snapshot(extra.as_object_mut().unwrap(), now);
            assert_eq!(
                extra["model_rate_limits"].get("claude-fable-5").is_some(),
                keep
            );
            assert_eq!(extra["model_rate_limits"]["other"]["reason"], "other");
        }
    }
}
