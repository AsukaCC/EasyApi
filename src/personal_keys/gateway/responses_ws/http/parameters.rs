//! Client dialect affects the wire body only. The receipt retains the incoming payload.
use axum::http::{HeaderMap, header};
use serde_json::Value;
use std::collections::BTreeMap;

const CLIENTS: [&str; 9] = [
    "codex_cli_rs/",
    "codex-tui/",
    "codex_vscode/",
    "codex_vscode_copilot/",
    "codex_app/",
    "codex_chatgpt_desktop/",
    "codex_atlas/",
    "codex_exec/",
    "codex_sdk_ts/",
];

pub(in crate::personal_keys::gateway::responses_ws) fn codex_dialect(headers: &HeaderMap) -> bool {
    let normalized = |name| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase()
    };
    let is_name =
        |s: &str| CLIENTS.iter().any(|p| p.strip_suffix('/') == Some(s)) || s.starts_with("codex ");
    let ua = normalized(header::USER_AGENT);
    let trailer = ua
        .rsplit_once('(')
        .and_then(|(_, s)| s.split_once(')'))
        .map(|(inner, _)| inner.split(';').next().unwrap_or("").trim());
    ua.starts_with("codex ")
        || CLIENTS.iter().any(|prefix| ua.contains(prefix))
        || trailer.is_some_and(is_name)
        || is_name(&normalized(header::HeaderName::from_static("originator")))
}

pub(super) fn normalize(body: &mut BTreeMap<&str, &Value>) {
    if let Some(legacy) = body.remove("max_tokens") {
        body.entry("max_output_tokens").or_insert(legacy);
    }
    for name in [
        "max_completion_tokens",
        "prompt_cache_retention",
        "safety_identifier",
        "prompt_cache_options",
    ] {
        body.remove(name);
    }
}

pub(super) fn filtered_text(model: &str, text: Option<&Value>) -> Option<Value> {
    let text = text?.as_object()?;
    if !text.contains_key("verbosity") || crate::accounts::model_names::supports_verbosity(model) {
        return None;
    }
    let mut filtered = text.clone();
    filtered.remove("verbosity");
    Some(Value::Object(filtered))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn replayed_search_reaches_codex_projection() {
        let mut body = json!({"model":"gpt-4.1-mini","input":[{"type":"web_search_call","status":"completed"},{"role":"user","content":"next"}]});
        assert!(
            super::super::validate_text(
                body.as_object().unwrap(),
                &body["input"],
                false,
                true,
                true,
                false
            )
            .is_ok()
        );
        super::super::super::codex_adapter::normalize(body.as_object_mut().unwrap(), false);
        assert_eq!(body["tools"][0]["external_web_access"], false);
        assert_eq!(body["tool_choice"], "none");
    }

    #[test]
    fn verbosity_uses_the_mapped_model_and_preserves_text_format() {
        let text = json!({"format":{"type":"json_object"},"verbosity":"low"});
        assert_eq!(
            filtered_text("gpt-4.1-mini", Some(&text)),
            Some(json!({"format":{"type":"json_object"}}))
        );
        assert_eq!(filtered_text("gpt-5.3", Some(&text)), None);
        assert_eq!(text["verbosity"], "low");
    }

    #[test]
    fn codex_legacy_limit_is_not_a_guaranteed_output_cap() {
        let input = json!({"model":"gpt-4.1-mini","input":"hello","max_tokens":1});
        let body = input.as_object().unwrap();
        assert_eq!(
            super::super::validate_text(body, &body["input"], false, true, false, false).ok(),
            Some((Some(1), false))
        );
        assert_eq!(
            super::super::validate_text(body, &body["input"], false, false, false, false).ok(),
            Some((None, false))
        );
    }

    #[test]
    fn native_limit_wins_and_normalization_leaves_client_fields_intact() {
        let input = json!({"max_tokens":2,"max_output_tokens":8,"safety_identifier":"example","max_completion_tokens":4,
            "prompt_cache_retention":"24h","prompt_cache_options":{},"prompt_cache_key":"example"});
        let mut wire: BTreeMap<_, _> = input
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.as_str(), v))
            .collect();
        normalize(&mut wire);
        assert_eq!(wire.len(), 2);
        assert_eq!(*wire["max_output_tokens"], 8);
        assert_eq!(*wire["prompt_cache_key"], "example");
        assert_eq!(input["max_tokens"], 2);
    }
    #[test]
    fn client_dialect_follows_headers_for_body_formatting() {
        for (ua, origin, expected) in [
            ("SDK/1", "", false),
            ("Codex Desktop/1", "", true),
            ("app/1 (codex-tui; 1)", "", true),
            ("cli/1", "codex_vscode", true),
            ("codex/1", "codex", false),
        ] {
            let mut headers = HeaderMap::new();
            headers.insert("user-agent", ua.parse().unwrap());
            headers.insert("originator", origin.parse().unwrap());
            assert_eq!(codex_dialect(&headers), expected);
        }
    }
}
