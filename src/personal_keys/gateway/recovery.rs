//! One retry budget per logical generation, independent of credential refresh and user billing.
use crate::gemini_config::openai_gateway::Policy;
use axum::http::HeaderMap;
use serde_json::Value;
use std::{
    collections::HashMap,
    time::{Duration, SystemTime},
};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Reason {
    #[default]
    Ordinary,
    Capacity,
    Service,
    Ineligible,
    Stop,
}
#[derive(Default, Clone, Copy)]
pub(super) struct Advice {
    pub reason: Reason,
    pub after: Option<Duration>,
}
impl Advice {
    pub fn read(status: u16, json: &Value, capacity: bool, headers: &HeaderMap) -> Self {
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
        Self { reason, after }
    }
}

#[derive(Default)]
pub(super) struct Budget {
    per_account: HashMap<String, u8>,
    retries: u8,
    rotations: usize,
}
pub(super) enum Action {
    Wait(Duration),
    Rotate,
    Return,
}
impl Budget {
    pub fn next(&mut self, p: &Policy, id: &str, advice: Advice, legacy: u8) -> Action {
        if self.retries >= 31 || advice.reason == Reason::Stop {
            return Action::Return;
        }
        let used = self.per_account.entry(id.into()).or_default();
        let limit = match advice.reason {
            Reason::Capacity | Reason::Service => p.same_account_retries,
            Reason::Ordinary => legacy.min(p.same_account_retries),
            _ => 0,
        };
        if *used < limit
            && advice
                .after
                .is_none_or(|d| d <= Duration::from_secs(p.max_retry_after_seconds))
        {
            let delay = advice.after.unwrap_or_else(|| {
                let base = 500u64 << (*used).min(4);
                let ms = if advice.reason == Reason::Service {
                    base.min(2000) + 50 + rand::random::<u64>() % 200
                } else {
                    base
                };
                Duration::from_millis(ms)
            });
            *used += 1;
            self.retries += 1;
            return Action::Wait(delay);
        }
        if advice.reason == Reason::Service {
            return Action::Return;
        }
        if advice.reason != Reason::Ineligible {
            if self.rotations >= p.max_rotations {
                return Action::Return;
            }
            self.rotations += 1;
        }
        self.retries += 1;
        Action::Rotate
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn service_never_rotates_and_overlong_retry_after_is_not_shortened() {
        let mut headers = HeaderMap::new();
        headers.insert("retry-after", "241".parse().unwrap());
        let policy = Policy::default();
        let advice = Advice::read(
            503,
            &json!({"error":{"type":"server_error"}}),
            false,
            &headers,
        );
        let mut budget = Budget::default();
        assert!(matches!(
            budget.next(&policy, "a", advice, 3),
            Action::Return
        ));
        let capacity = Advice::read(503, &Value::Null, true, &headers);
        assert!(matches!(
            budget.next(&policy, "a", capacity, 3),
            Action::Rotate
        ));
    }

    #[test]
    fn per_account_and_overall_bounds_are_independent() {
        let policy = Policy {
            same_account_retries: 1,
            max_rotations: 1,
            ..Default::default()
        };
        let mut budget = Budget::default();
        let capacity = Advice {
            reason: Reason::Capacity,
            after: Some(Duration::from_millis(350)),
        };
        for id in ["a", "b"] {
            assert!(
                matches!(budget.next(&policy,id,capacity,0),Action::Wait(t) if t==Duration::from_millis(350))
            );
            let next = budget.next(&policy, id, capacity, 0);
            assert_eq!(matches!(next, Action::Rotate), id == "a");
        }
        let quota = Advice {
            reason: Reason::Ineligible,
            after: None,
        };
        for _ in 3..31 {
            assert!(matches!(
                budget.next(&policy, "c", quota, 0),
                Action::Rotate
            ));
        }
        assert!(matches!(
            budget.next(&policy, "d", quota, 0),
            Action::Return
        ));
    }
}
