use super::models;
use reqwest::Url;
use serde_json::{Map, Value};

const SUPPORTED: &str = "openai_responses_supported";

pub(super) fn uses_chat(extra: Option<&Map<String, Value>>) -> bool {
    let Some(extra) = extra else {
        return false;
    };
    match extra.get(super::bulk_openai::MODE).and_then(Value::as_str) {
        Some("force_chat_completions") => true,
        Some("force_responses") => false,
        _ => extra.get(SUPPORTED).and_then(Value::as_bool) == Some(false),
    }
}

pub(super) fn endpoint(
    policy: &crate::gemini_config::UpstreamPolicy,
    credentials: &Map<String, Value>,
    path: &str,
) -> Option<Url> {
    let base = credentials
        .get("base_url")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("https://api.openai.com");
    Some(models::openai_endpoint(policy.validated_base(base)?, path))
}
