use super::Report;
use serde_json::Value;

#[derive(Default)]
pub(super) enum Failure {
    #[default]
    None,
    Temporary(i64, &'static str),
    Spending,
    Free,
}
impl Report {
    pub fn classify_failure(&mut self, body: &str) {
        let low = body.to_lowercase();
        let any = |terms: &[&str]| terms.iter().any(|s| low.contains(s));
        if self.status == 403 && content_rejection(&low) {
            return;
        }
        if free_usage(&low) {
            self.failure = Failure::Free;
            return;
        }
        let billing = billing_quota(&low);
        self.failure = if (billing || self.status == 402)
            && any(&["spending limit", "spending-limit", "credit"])
        {
            Failure::Spending
        } else {
            match self.status {
                401 if !body.is_empty() => Failure::Temporary(600, "grok oauth token unauthorized"),
                402 => Failure::Temporary(1800, "grok payment required"),
                403 if !body.is_empty() => {
                    Failure::Temporary(1800, "grok entitlement or subscription tier denied")
                }
                500..=599 if !body.is_empty() => {
                    Failure::Temporary(120, "grok upstream temporary error")
                }
                _ if billing => Failure::Temporary(1800, "grok payment required"),
                _ => Failure::None,
            }
        };
    }
}

pub(super) fn free_usage(low: &str) -> bool {
    let any = |terms: &[&str]| terms.iter().any(|s| low.contains(s));
    any(&[
        "free-usage-exhausted",
        "free_usage_exhausted",
        "subscription:free-usage",
        "usage-limit-exceeded",
        "usage_limit_exceeded",
        "free-tier-limit",
        "free_tier_limit",
        "free usage",
        "used all the included free",
        "free quota",
        "no remaining free",
        "out of free",
        "usage resets over a rolling",
        "额度耗尽",
        "额度用完",
        "额度不足",
        "额度已用尽",
        "额度已耗尽",
        "免费额度",
        "免费用量",
        "用量用完",
        "用量耗尽",
        "用量超限",
        "用量已用尽",
        "配额耗尽",
        "配额已用尽",
        "配额不足",
        "配额超限",
        "配额用完",
        "没有额度",
        "没额度",
        "无额度",
        "可用额度不足",
        "模型额度",
        "临时额度",
        "额度已满",
        "额度超限",
        "额度达到上限",
        "模型额度用完",
        "模型额度耗尽",
        "账号额度用完",
        "账号额度耗尽",
        "额度不够",
        "没额度了",
        "额度没了",
        "用完额度",
        "耗尽额度",
    ]) || (any(&["free-tier", "free tier", "free_usage", "free-usage"])
        && any(&["exhaust", "exceed", "limit"]))
        || ((low.contains("quota") && any(&["exhaust", "exceed", "limit"])
            || low.contains("usage")
                && any(&["exhaust", "exceed"])
                && any(&["limit", "free", "model"]))
            && any(&[
                "free",
                "rolling",
                "24-hour",
                "24 hour",
                "model",
                "subscription",
                "included",
                "tokens",
            ]))
        || (any(&[
            "free",
            "subscription",
            "included",
            "model",
            "usage",
            "quota",
            "rolling",
        ]) && exhausted_tokens(low))
}

pub(super) fn billing_quota(low: &str) -> bool {
    let any = |terms: &[&str]| terms.iter().any(|s| low.contains(s));
    any(&[
        "spending limit",
        "out of credits",
        "spending-limit",
        "insufficient_quota",
        "余额不足",
        "欠费",
        "需要付费",
    ]) || (low.contains("billing") && low.contains("quota"))
        || (low.contains("payment") && any(&["required", "fail"]))
}

pub(crate) fn content_rejection(low: &str) -> bool {
    fn flags(node: &Value, blocked: &mut bool, content: &mut bool) {
        match node {
            Value::Object(map) => {
                for (key, child) in map {
                    if matches!(
                        key.trim().replace(['-', ' '], "_").as_str(),
                        "code" | "error_code" | "type" | "category" | "reason"
                    ) && let Some(marker) = child.as_str()
                    {
                        let normalized = marker.trim().replace(['-', ' '], "_");
                        *blocked |= ACCESS_CODES.contains(&normalized.as_str());
                        *content |= CONTENT_CODES.contains(&normalized.as_str());
                    }
                    flags(child, blocked, content);
                }
            }
            Value::Array(items) => {
                for item in items {
                    flags(item, blocked, content)
                }
            }
            _ => {}
        }
    }
    const ACCESS_CODES: &[&str] = &[
        "account_suspended",
        "account_disabled",
        "user_suspended",
        "user_disabled",
        "subscription_required",
        "entitlement_required",
        "not_entitled",
        "plan_required",
        "permission_denied",
    ];
    const CONTENT_CODES: &[&str] = &[
        "content_filter",
        "content_policy",
        "content_policy_violation",
        "content_moderation",
        "cyber_policy",
        "new_sensitive",
    ];
    let mut blocked = [
        "account suspended",
        "account has been suspended",
        "account disabled",
        "account has been disabled",
        "user suspended",
        "user has been suspended",
        "subscription required",
        "entitlement required",
        "not entitled",
    ]
    .iter()
    .any(|s| low.contains(s));
    let mut content = [
        "the moderation feature is not available",
        "image is sensitive",
        "text is sensitive",
        "prohibited content",
        "forbidden content",
        "content policy violation",
        "content policy rejection",
        "content policy rejected",
        "content moderation rejection",
        "content moderation rejected",
        "content moderation blocked",
        "request blocked by content moderation",
        "request rejected by content moderation",
        "request blocked by policy",
        "request rejected by policy",
        "request violates policy",
        "prompt violates content policy",
        "prompt violates policy",
        "input violates content policy",
        "input violates policy",
    ]
    .iter()
    .any(|s| low.contains(s));
    if let Ok(root) = serde_json::from_str(low) {
        flags(&root, &mut blocked, &mut content);
    }
    !blocked && content
}

fn exhausted_tokens(low: &str) -> bool {
    static PAIR: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"tokens?\s*(?:\(actual\s*/\s*limit\))?\s*[:=]?\s*(\d+)\s*/\s*(\d+)")
            .unwrap()
    });
    let Some(c) = PAIR.captures(low) else {
        return false;
    };
    matches!((c[1].parse::<i64>(),c[2].parse::<i64>()),(Ok(used),Ok(limit)) if limit>0 && used>=limit)
}
