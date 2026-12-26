mod observations;

use super::{Error, dto::PrivateFields};
use axum::http::StatusCode;
use serde_json::{Map, Value};

pub(super) const KEY: &str = "grok_media_eligible";
pub(super) fn normalize(
    platform: &str,
    extra: &mut Map<String, Value>,
) -> std::result::Result<(), &'static str> {
    if platform == "grok" {
        match extra.get(KEY) {
            Some(Value::Null) => {
                extra.remove(KEY);
            }
            Some(Value::Bool(_)) | None => {}
            _ => return Err("grok_media_eligible must be a boolean or null"),
        }
    }
    Ok(())
}
pub(super) fn invalid(message: &'static str) -> Error {
    Error::ProxyFailure(
        StatusCode::BAD_REQUEST,
        "GROK_MEDIA_ELIGIBILITY_INVALID",
        message,
    )
}
pub(super) fn set_override(fields: &mut PrivateFields, enabled: Option<bool>) {
    if let Some(enabled) = enabled {
        fields
            .extra
            .get_or_insert_with(Map::new)
            .insert(KEY.into(), enabled.into());
    } else if let Some(extra) = &mut fields.extra {
        extra.remove(KEY);
    }
}

pub(super) fn eligibility(fields: &PrivateFields, oauth: bool) -> (bool, &'static str) {
    let manual = fields
        .extra
        .as_ref()
        .and_then(|m| m.get(KEY))
        .and_then(Value::as_bool);
    match manual {
        Some(true) => (true, "override_enabled"),
        Some(false) => (false, "override_disabled"),
        None if !oauth => (true, "non_oauth"),
        None => observations::decision(fields),
    }
}
