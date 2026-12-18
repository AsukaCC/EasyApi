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

pub(super) fn codex_wire(
    mut body: BTreeMap<&str, &Value>,
    compact: bool,
    wrap_object: bool,
) -> serde_json::Result<Vec<u8>> {
    for key in [
        "user",
        "metadata",
        "prompt_cache_retention",
        "safety_identifier",
        "stream_options",
    ] {
        body.remove(key);
    }
    let input = body.get("input").and_then(|v| match v {
        Value::String(text) if text.trim().is_empty() => Some(serde_json::json!([])),
        Value::String(text) => {
            Some(serde_json::json!([{"type":"message","role":"user","content":text}]))
        }
        Value::Object(_) if wrap_object => Some(serde_json::json!([v])),
        _ => None,
    });
    // Only borrow the rest of the incoming body. A large input array remains shared.
    let mut wire = body;
    if let Some(input) = &input {
        wire.insert("input", input);
    }
    if compact {
        wire.remove("stream");
        wire.remove("store");
    } else {
        wire.insert("store", &Value::Bool(false));
        wire.insert("stream", &Value::Bool(true));
    }
    serde_json::to_vec(&wire)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn oauth_wire_input_and_stream_options_preserve_client_payload() {
        let message = json!({"type":"message","role":"user","content":"hello"});
        for (input, expected) in [
            (json!("hello"), json!([message])),
            (json!("  "), json!([])),
            (message.clone(), json!([message])),
            (json!([message]), json!([message])),
        ] {
            let original = json!({"input":input,"store":true,"stream":false,"metadata":{"a":1},"model":"gpt-4.1-mini"});
            for compact in [false, true] {
                let borrowed = original
                    .as_object()
                    .unwrap()
                    .iter()
                    .map(|(k, v)| (k.as_str(), v))
                    .collect();
                let bytes = codex_wire(borrowed, compact, true).unwrap();
                let wire: Value = serde_json::from_slice(&bytes).unwrap();
                assert_eq!(wire["input"], expected);
                assert_eq!(wire["model"], original["model"]);
                assert!(wire.get("metadata").is_none());
                assert_eq!(wire.get("store"), (!compact).then_some(&Value::Bool(false)));
                assert_eq!(wire.get("stream"), (!compact).then_some(&Value::Bool(true)));
            }
            assert_eq!(original["input"], input);
            assert_eq!(original["metadata"]["a"], 1);
            assert_eq!(original["store"], true);
            assert_eq!(original["stream"], false);
        }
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
