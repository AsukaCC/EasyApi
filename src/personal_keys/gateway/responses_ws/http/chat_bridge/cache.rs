use crate::accounts::model_names::{astra, codex_model, gpt61_profile, gpt62_or_63_profile};
use axum::http::{HeaderMap, HeaderValue};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use xxhash_rust::xxh64::xxh64;

pub(in super::super) fn automatic(model: &str) -> bool {
    let lower = model.trim().to_ascii_lowercase();
    if astra(&lower)
        || gpt62_or_63_profile(model).is_some()
        || gpt61_profile(model) == Some("gpt-6.1-sol")
    {
        return true;
    }
    let normalized = codex_model(model);
    (lower.contains("gpt-5") || lower.contains("codex"))
        && (normalized.starts_with("gpt-5") || normalized.contains("codex"))
}

pub(in super::super) fn seed_json(v: &Value) -> String {
    let mut canonical = v.clone();
    if crate::accounts::go_json::normalize_numbers(&mut canonical).is_none() {
        return v.to_string();
    }
    crate::accounts::go_json::encode(&canonical).expect("JSON value")
}
fn derived(src: &Map<String, Value>, model: &str) -> String {
    let mut parts = vec![format!("model={}", codex_model(model))];
    if let Some(e) = src
        .get("reasoning_effort")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        parts.push(format!("reasoning_effort={}", e.trim()));
    }
    for field in ["tool_choice", "tools", "functions"] {
        if let Some(v) = src.get(field)
            && (field == "tool_choice" || v.as_array().is_some_and(|a| !a.is_empty()))
        {
            parts.push(format!("{field}={}", seed_json(v)));
        }
    }
    let mut first = true;
    for msg in src
        .get("messages")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let tag = match msg["role"].as_str().map(str::trim) {
            Some("system") => "system",
            Some("user") if first => {
                first = false;
                "first_user"
            }
            _ => continue,
        };
        parts.push(format!(
            "{tag}={}",
            msg.get("content").map(seed_json).unwrap_or_default()
        ));
    }
    format!(
        "compat_cc_{}",
        hex::encode(&Sha256::digest(parts.join("|").trim().as_bytes())[..8])
    )
}

pub(in super::super) fn apply(
    body: &mut Value,
    src: &Map<String, Value>,
    headers: &HeaderMap,
    key_id: &str,
    oauth: bool,
) -> Option<HeaderValue> {
    let model = body["model"].as_str()?;
    let explicit = super::super::encrypted::explicit(headers, src);
    let auto = explicit.is_none();
    let seed = match explicit {
        Some(seed) => seed.to_owned(),
        None if src.contains_key("messages") && automatic(model) => derived(src, model),
        None => return None,
    };
    let isolated = isolate(key_id, &seed);
    if body["prompt_cache_key"]
        .as_str()
        .is_none_or(|s| s.trim().is_empty())
    {
        body["prompt_cache_key"] = if auto && !oauth {
            isolated.as_str()
        } else {
            seed.as_str()
        }
        .into();
    }
    Some(session_header(&isolated))
}

pub(in super::super) fn isolate(key_id: &str, seed: &str) -> String {
    format!("{:016x}", xxh64(format!("k{key_id}:{seed}").as_bytes(), 0))
}

pub(in super::super) fn session_header(isolated: &str) -> HeaderValue {
    let digest = Sha256::digest(isolated);
    let mut bytes = [0; 16];
    bytes.copy_from_slice(&digest[..16]);
    let id = uuid::Builder::from_random_bytes(bytes).into_uuid();
    HeaderValue::from_str(&id.to_string()).expect("formatted UUID")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn automatic_cache_is_stable_across_followups_and_isolated_per_key() {
        let mut history = json!({"messages":[{"role":"system","content":"brief"},{"role":"user","content":"first"}]});
        let apply_to = |src: &Value, key: &str, oauth: bool| {
            let mut body = json!({"model":"gpt-5.6-sol"});
            let header = apply(
                &mut body,
                src.as_object().unwrap(),
                &HeaderMap::new(),
                key,
                oauth,
            )
            .unwrap();
            (
                header,
                body["prompt_cache_key"].as_str().unwrap().to_owned(),
            )
        };
        let first = apply_to(&history, "one", false);
        history["messages"]
            .as_array_mut()
            .unwrap()
            .push(json!({"role":"user","content":"next"}));
        assert_eq!(first, apply_to(&history, "one", false));
        let second = apply_to(&history, "two", false);
        assert_ne!(first.0, second.0);
        assert_ne!(first.1, second.1);
        let oauth = apply_to(&history, "one", true);
        assert_eq!(oauth.0, first.0);
        assert!(oauth.1.starts_with("compat_cc_"));
    }
}
