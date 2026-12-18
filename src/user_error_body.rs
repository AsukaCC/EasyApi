/// Only a recognized classification may leave the raw provider response, even for its owner.
pub fn public_provider_error_type(raw: &[u8]) -> Option<&'static str> {
    if raw.len() > 8192 {
        return None;
    }
    let json: serde_json::Value = serde_json::from_slice(raw).ok()?;
    let kind = json.get("error")?.get("type")?.as_str()?;
    [
        "invalid_request_error",
        "authentication_error",
        "permission_error",
        "not_found_error",
        "request_too_large",
        "rate_limit_error",
        "api_error",
        "overloaded_error",
        "billing_error",
    ]
    .into_iter()
    .find(|&s| s == kind)
}
