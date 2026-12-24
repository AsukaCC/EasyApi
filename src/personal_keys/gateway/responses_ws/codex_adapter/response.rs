// Adapted from Codex Proxy RS 63955e6d (Apache-2.0), modified for EasyApi.
use serde_json::Value;

pub(crate) fn is_replaceable_response_prelude(event_type: &str, value: &Value) -> bool {
    match event_type {
        // 两类官方元数据都不代表输出，轮次与安全状态仍随原始事件交付
        "codex.response.metadata" | "response.metadata" | "codex.rate_limits" => true,
        "response.created" | "response.in_progress" => value
            .pointer("/response/output")
            .is_none_or(|output| output.as_array().is_some_and(Vec::is_empty)),
        _ => false,
    }
}
