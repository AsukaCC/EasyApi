//! Forward the selected account's Messages request while retaining the client's original payload for retries.
use super::*;
use crate::accounts::model_names::{compat_requested_model, gpt61_profile, gpt62_or_63_profile};
use crate::accounts::openai_ws::Protocol;
use crate::personal_keys::gateway::responses_ws::{Selection, effort};

fn suffix_effort(model: &str, normalized: &str) -> Option<&'static str> {
    let lower = model.trim().to_ascii_lowercase();
    if gpt62_or_63_profile(model)
        .or_else(|| gpt61_profile(model))
        .is_some()
    {
        return [
            "none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra",
        ]
        .into_iter()
        .find(|s| lower.ends_with(&format!("-{s}")));
    }
    if normalized == model {
        return None;
    }
    match effort::effective(None, &[model]) {
        Some("xhigh") => Some("max"),
        Some(level @ ("low" | "medium" | "high")) => Some(level),
        _ => None,
    }
}

pub(in super::super) fn convert(
    selection: &Selection,
    route: &str,
    original: &Map<String, Value>,
    headers: &HeaderMap,
    floor: u64,
) -> Result<Map<String, Value>> {
    let account = &selection.account;
    let name = original["model"]
        .as_str()
        .ok_or_else(|| invalid("model is required"))?;
    let forward = selection
        .channel_model
        .as_deref()
        .or(selection.forwarded_model.as_deref())
        .unwrap_or(name);
    let normalized = compat_requested_model(forward);
    let mut body = original.clone();
    if account.protocol == Protocol::Responses {
        body.remove("prompt_cache_key");
    }
    let configured = account.effort(route);
    let supplied = original
        .get("output_config")
        .and_then(|v| v["effort"].as_str())
        .filter(|s| !s.trim().is_empty());
    let explicit = configured.or(supplied);
    let resolved = explicit.or_else(|| suffix_effort(forward, &normalized));
    if let Some(level) = resolved {
        body.entry("output_config")
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .ok_or_else(|| invalid("invalid output_config"))?
            .insert("effort".into(), level.into());
    }
    body.insert("model".into(), normalized.into());
    let fields = body.iter().map(|(k, v)| (k.as_str(), v)).collect();
    let chat = account.protocol == Protocol::Chat;
    chat_bridge::validate_model(&fields, route, false)?;
    chat_bridge::validate_model(&fields, &account.model, chat)?;
    let mut result = if chat {
        to_chat(account, &body, headers, floor)?
    } else {
        to_responses(account, &body, headers, floor)?
    };
    let value = if chat {
        result.get_mut("reasoning_effort")
    } else {
        result
            .get_mut("reasoning")
            .and_then(|r| r.get_mut("effort"))
    };
    if let Some(value) = value
        && let Some(converted) = value.as_str()
    {
        let level = if resolved.is_some_and(|s| s.trim().eq_ignore_ascii_case("max")) {
            effort::effective(Some("max"), &[&account.model]).unwrap_or(converted)
        } else {
            converted
        };
        let level = if explicit.is_some() {
            selection
                .reasoning
                .apply(level, name)
                .map_err(|msg| Error::new(403, "forbidden_error", &msg))?
        } else {
            level
        };
        *value = Value::String(level.to_owned());
    }
    Ok(result)
}
