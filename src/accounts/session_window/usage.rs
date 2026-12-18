use super::*;
use serde_json::{Map, Value};

pub(super) fn readings(headers: &HeaderMap) -> Map<String, Value> {
    let mut fields = Map::new();
    for (window, utilization, reset) in [
        ("5h", "session_window_utilization", None),
        (
            "7d",
            "passive_usage_7d_utilization",
            Some("passive_usage_7d_reset"),
        ),
        (
            "7d_oi",
            "passive_usage_7d_oi_utilization",
            Some("passive_usage_7d_oi_reset"),
        ),
    ] {
        let read = |field: &str| {
            headers
                .get(format!("anthropic-ratelimit-unified-{window}-{field}"))?
                .to_str()
                .ok()
        };
        if let Some(n) = read("utilization")
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|n| n.is_finite())
        {
            fields.insert(utilization.into(), n.into());
        }
        if let Some(key) = reset
            && let Some(n) = read("reset").and_then(|s| s.parse::<i64>().ok())
        {
            fields.insert(
                key.into(),
                (if n > 100_000_000_000 { n / 1000 } else { n }).into(),
            );
        }
    }
    fields
}

pub(in crate::accounts) fn merge(
    extra: &mut Map<String, Value>,
    updates: Map<String, Value>,
    rollover: bool,
    now: DateTime<Utc>,
) {
    if rollover {
        extra.insert("session_window_utilization".into(), Value::Null);
        let mut kept_weekly = false;
        for (usage, reset) in [
            ("passive_usage_7d_utilization", "passive_usage_7d_reset"),
            (
                "passive_usage_7d_oi_utilization",
                "passive_usage_7d_oi_reset",
            ),
        ] {
            let stamp = extra
                .get(reset)
                .and_then(|v| v.as_f64().or_else(|| v.as_str()?.trim().parse().ok()));
            if stamp.is_some_and(|s| s.is_finite() && s as i64 > now.timestamp()) {
                kept_weekly = true;
            } else {
                extra.insert(usage.into(), Value::Null);
                extra.insert(reset.into(), Value::Null);
            }
        }
        if !kept_weekly {
            extra.insert("passive_usage_sampled_at".into(), Value::Null);
        }
    }
    if !updates.is_empty() {
        extra.extend(updates);
        extra.insert(
            "passive_usage_sampled_at".into(),
            now.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
                .into(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn weekly_only_headers_and_rollover_keep_independent_windows() {
        let now = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        let mut headers = HeaderMap::new();
        headers.insert(
            "anthropic-ratelimit-unified-7d_oi-utilization",
            "0.375".parse().unwrap(),
        );
        headers.insert(
            "anthropic-ratelimit-unified-7d_oi-reset",
            "1800000060000".parse().unwrap(),
        );
        let mut extra = json!({"session_window_utilization":0.9,"passive_usage_7d_reset":1799999999,"passive_usage_7d_utilization":0.7}).as_object().unwrap().clone();
        merge(&mut extra, readings(&headers), false, now);
        assert_eq!(extra["passive_usage_7d_oi_reset"], 1800000060);
        assert_eq!(extra["passive_usage_7d_oi_utilization"], 0.375);
        assert_eq!(extra["session_window_utilization"], 0.9);
        merge(&mut extra, Map::new(), true, now);
        assert!(
            extra
                .get("session_window_utilization")
                .is_none_or(Value::is_null)
        );
        assert!(
            extra
                .get("passive_usage_7d_reset")
                .is_none_or(Value::is_null)
        );
        assert_eq!(extra["passive_usage_7d_oi_utilization"], 0.375);
        assert!(extra["passive_usage_sampled_at"].is_string());
    }
}
