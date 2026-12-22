//! Map OpenAI rejection codes and retry headers to gateway-core recovery facts.
use axum::http::HeaderMap;
pub(super) use gateway_core::engine::{Advice, Reason};
use serde_json::Value;
use std::time::{Duration, SystemTime};

pub(super) fn read(status: u16, json: &Value, capacity: bool, headers: &HeaderMap) -> Advice {
    let error = if json["error"].is_object() {
        &json["error"]
    } else {
        &json["response"]["error"]
    };
    let matches = |names: &[&str]| {
        [&error["code"], &error["type"], &json["code"], &json["type"]]
            .iter()
            .filter_map(|s| s.as_str())
            .any(|s| names.contains(&s.trim()))
    };
    let reason = if matches(&[
        "billing_hard_limit_reached",
        "billing_not_active",
        "insufficient_quota",
        "content_policy_violation",
        "invalid_request_error_context_length",
        "context_length_exceeded",
        "previous_response_not_found",
    ]) {
        Reason::Stop
    } else if matches(&[
        "model_not_supported",
        "unsupported_model",
        "model_quota_exhausted",
        "model_rate_limit_exceeded",
        "usage_limit_reached",
        "model_usage_limit_reached",
    ]) {
        Reason::Ineligible
    } else if capacity {
        Reason::Capacity
    } else if status == 503 && matches(&["server_error"]) {
        Reason::Service
    } else if matches!(status, 402 | 403 | 405 | 413) {
        Reason::Stop
    } else {
        Reason::Ordinary
    };
    let after = ["retry-after", "retry-after-ms"].iter().find_map(|&name| {
        let raw = headers
            .get(name)
            .and_then(|h| h.to_str().ok())
            .map(str::to_owned)
            .or_else(|| match &error["headers"][name] {
                Value::String(x) => Some(x.clone()),
                Value::Number(n) => Some(n.to_string()),
                _ => None,
            })?;
        if name.ends_with("-ms") {
            return Some(Duration::from_millis(raw.trim().parse().ok()?));
        }
        if let Ok(n) = raw.trim().parse() {
            return Some(Duration::from_secs(n));
        }
        Some(
            httpdate::parse_http_date(raw.trim())
                .ok()?
                .duration_since(SystemTime::now())
                .unwrap_or_default(),
        )
    });
    Advice { reason, after }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_preserves_retry_after() {
        let mut headers = HeaderMap::new();
        headers.insert("retry-after", "241".parse().unwrap());
        let advice = read(
            503,
            &serde_json::json!({"error":{"type":"server_error"}}),
            false,
            &headers,
        );
        assert!(advice.reason == Reason::Service);
        assert_eq!(advice.after, Some(Duration::from_secs(241)));
    }
}
