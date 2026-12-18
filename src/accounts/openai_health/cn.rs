//! Provider-specific quota signals that precede ordinary 403 and 429 handling.
use crate::accounts::{dto::PrivateFields, scheduling_threshold};
use serde_json::Value;

const KIMI_CONCURRENCY: &str = "You've reached your concurrent request limit. Please wait for your ongoing requests to finish and try again.";

pub(super) fn concurrency(platform: &str, message: &str) -> bool {
    platform == "kimi" && message.trim() == KIMI_CONCURRENCY
}

fn coding(fields: &PrivateFields) -> bool {
    fields
        .credentials
        .get("account_mode")
        .and_then(Value::as_str)
        .is_some_and(|v| v.trim() == "coding")
}

pub(super) fn exhausted(fields: &PrivateFields, message: &str, error: &Value) -> bool {
    let message = message.to_lowercase();
    coding(fields)
        && (message.contains("usage limit")
            || message.contains("quota will reset")
            || error["type"]
                .as_str()
                .is_some_and(|s| s.trim().eq_ignore_ascii_case("access_terminated_error")))
}

fn frequency(text: &str) -> bool {
    [
        "速率限制",
        "请求频率",
        "访问频率",
        "请求过于频繁",
        "请求太频繁",
        "too many requests",
        "rate limit exceeded",
        "rate_limit_exceeded",
        "ratelimit exceeded",
    ]
    .iter()
    .any(|m| text.contains(m))
        && ![
            "额度",
            "已用尽",
            "用完",
            "quota",
            "usage limit",
            "insufficient",
            "balance",
        ]
        .iter()
        .any(|m| text.contains(m))
}

pub(super) fn window_reset(
    platform: &str,
    fields: &PrivateFields,
    raw: &str,
    now: i64,
) -> Option<i64> {
    let extra = fields.extra.as_ref()?;
    if platform != "opencode_go" {
        if !coding(fields) {
            return None;
        }
        if frequency(raw) {
            let mut usage = ["5h", "weekly"]
                .into_iter()
                .filter_map(|w| {
                    let value = extra.get(&format!("{platform}_{w}_used_percent"))?;
                    value
                        .as_f64()
                        .or_else(|| value.as_str()?.trim().parse::<f64>().ok())
                        .filter(|n| n.is_finite())
                })
                .peekable();
            if usage.peek().is_some() && usage.all(|n| n < 90.0) {
                return None;
            }
        }
    }
    ["5h", "weekly", "monthly"]
        .into_iter()
        .filter(|w| *w != "monthly" || platform == "opencode_go")
        .filter_map(|w| {
            scheduling_threshold::reset(extra.get(&format!("{platform}_{w}_reset_at"))?)
                .map(|t| t.timestamp())
        })
        .filter(|t| *t > now)
        .min()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn exhausted_windows_and_frequency_have_distinct_cooldowns() {
        let mut fields:PrivateFields=serde_json::from_value(json!({"credentials":{"account_mode":"coding"},"notes":null,"extra":{
            "kimi_5h_used_percent":14, "kimi_5h_reset_at":200, "kimi_weekly_reset_at":300,"kimi_monthly_reset_at":110
        }})).unwrap();
        assert!(concurrency("kimi", KIMI_CONCURRENCY));
        assert!(!concurrency("zhipu", KIMI_CONCURRENCY));
        assert!(exhausted(
            &fields,
            "",
            &json!({"type":"access_terminated_error"})
        ));
        assert_eq!(
            window_reset("kimi", &fields, "rate limit exceeded", 100),
            None
        );
        assert_eq!(
            window_reset("kimi", &fields, "rate limit exceeded: quota", 100),
            Some(200)
        );
        fields
            .extra
            .as_mut()
            .unwrap()
            .insert("kimi_5h_used_percent".into(), 90.into());
        assert_eq!(
            window_reset("kimi", &fields, "too many requests", 100),
            Some(200)
        );
        fields
            .credentials
            .insert("account_mode".into(), "payg".into());
        assert!(!exhausted(&fields, "usage limit", &Value::Null));
        assert_eq!(window_reset("kimi", &fields, "quota", 100), None);
    }
}
