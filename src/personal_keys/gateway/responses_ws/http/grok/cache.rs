//! Derive xAI conversation IDs from the first request, scoped to the key and mapped model.
use super::super::{
    chat_bridge::cache::{seed_json, session_header},
    encrypted,
};
use axum::http::{HeaderMap, HeaderValue};
use serde_json::{Map, Value};

pub(in crate::personal_keys::gateway::responses_ws) enum Seed {
    Stable(String),
    // Suffix of the content-derived seed. The mapped model can change between WS turns.
    Anchored(String),
    Missing,
}

fn metadata_session(src: &Map<String, Value>) -> Option<String> {
    let user = src.get("metadata")?.get("user_id")?.as_str()?.trim();
    if let Some((_, session)) = user.rsplit_once("_session_")
        && !session.is_empty()
        && session
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b) || b == b'-')
    {
        return Some(session.to_owned());
    }
    let meta: Value = serde_json::from_str(user).ok()?;
    Some(meta["session_id"].as_str()?.trim().to_owned()).filter(|s| !s.is_empty())
}

fn nonempty(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
        _ => true,
    }
}

fn meaningful(content: &Value) -> bool {
    if let Some(parts) = content.as_array() {
        return parts.iter().any(|part| {
            if let Some(text) = part.as_str() {
                !text.trim().is_empty()
            } else if let Some(text) = part.get("text") {
                text.as_str()
                    .map_or_else(|| nonempty(text), |s| !s.trim().is_empty())
            } else {
                nonempty(part)
            }
        });
    }
    content
        .as_str()
        .map_or_else(|| nonempty(content), |s| !s.trim().is_empty())
}

pub(in crate::personal_keys::gateway::responses_ws) fn previous_seed(
    body: &Map<String, Value>,
) -> Option<String> {
    let id = body.get("previous_response_id")?.as_str()?.trim();
    let suffix = id.strip_prefix("resp_")?;
    ((1..=256).contains(&suffix.len())
        && suffix
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')))
    .then(|| format!("grok-prev-resp:{id}"))
}

impl Seed {
    pub(super) fn read(
        body: &Map<String, Value>,
        src: &Map<String, Value>,
        headers: &HeaderMap,
    ) -> Self {
        let header = |name| {
            headers
                .get(name)?
                .to_str()
                .ok()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        };
        let explicit = header("x-claude-code-session-id")
            .map(str::to_owned)
            .or_else(|| metadata_session(src))
            .or_else(|| {
                encrypted::explicit(headers, src)
                    .or_else(|| header("x-grok-conv-id"))
                    .map(str::to_owned)
            })
            .or_else(|| previous_seed(body));
        if let Some(explicit) = explicit {
            return Self::Stable(explicit);
        }
        let messages = body.get("messages").and_then(Value::as_array);
        let input = body.get("input").unwrap_or(&Value::Null);
        let items = messages
            .or_else(|| input.as_array())
            .map(Vec::as_slice)
            .unwrap_or_default();
        let mut prefix = String::new();
        let mut append = |label: &str, value: &Value| {
            if nonempty(value) {
                prefix.push('|');
                prefix.push_str(label);
                prefix.push('=');
                prefix.push_str(&seed_json(value));
            }
        };
        for key in ["tools", "functions"] {
            if let Some(tools) = body.get(key).filter(|v| v.is_array()) {
                append(key, tools);
            }
        }
        let instructions = body
            .get("instructions")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !instructions.trim().is_empty() {
            append("instructions", &body["instructions"]);
        }
        for item in items {
            if let Some(role @ ("system" | "developer")) = item["role"].as_str().map(str::trim) {
                append(role, &item["content"]);
            }
        }
        if !prefix.is_empty() {
            return Self::Stable(format!("compat_csp_{prefix}"));
        }

        // With no reusable prefix, an empty first user message must not cause
        // unrelated requests to share a model-wide identity.
        let mut suffix = String::new();
        if !instructions.is_empty() {
            suffix.push_str("|instructions=");
            suffix.push_str(instructions);
        }
        if messages.is_none()
            && let Some(text) = input.as_str()
        {
            if text.trim().is_empty() {
                return Self::Missing;
            }
            suffix.push_str("|input=");
            suffix.push_str(text);
            return Self::Anchored(suffix);
        }
        let mut system_prefix = true;
        let mut anchored = false;
        for item in items {
            match item["role"].as_str() {
                Some("system" | "developer") if system_prefix || messages.is_some() => {
                    suffix.push_str("|system=");
                    if let Some(content) = item.get("content") {
                        suffix.push_str(&seed_json(content));
                    }
                }
                Some("user") if !anchored => {
                    if !meaningful(&item["content"]) {
                        return Self::Missing;
                    }
                    suffix.push_str("|first_user=");
                    suffix.push_str(&seed_json(&item["content"]));
                    anchored = true;
                    system_prefix = false;
                }
                _ => system_prefix = false,
            }
            if !anchored && messages.is_none() && item["type"] == "input_text" {
                let text = item["text"].as_str().unwrap_or_default();
                if text.trim().is_empty() {
                    return Self::Missing;
                }
                suffix.push_str("|first_user=");
                suffix.push_str(text);
                anchored = true;
            }
        }
        if anchored {
            Self::Anchored(suffix)
        } else {
            Self::Missing
        }
    }

    pub(super) fn header(
        &self,
        key: &str,
        mapped_model: &str,
        seed_model: &str,
    ) -> Option<HeaderValue> {
        let mapped = mapped_model.trim().to_ascii_lowercase();
        if key.is_empty() || mapped.is_empty() {
            return None;
        }
        let mut isolated = format!("grok-prompt-cache:v1:{key}:{mapped}:");
        match self {
            Self::Missing => return None,
            Self::Stable(seed) => isolated.push_str(seed),
            Self::Anchored(suffix) => {
                isolated.push_str("compat_cs_");
                if !seed_model.is_empty() {
                    isolated.push_str("model=");
                    isolated.push_str(seed_model);
                }
                isolated.push_str(suffix);
            }
        }
        Some(session_header(&isolated))
    }
}

pub(super) fn identity(
    body: &Map<String, Value>,
    src: &Map<String, Value>,
    model: &str,
    headers: &HeaderMap,
    key: &str,
) -> Option<HeaderValue> {
    Seed::read(body, src, headers).header(
        key,
        model,
        body.get("model")
            .and_then(Value::as_str)
            .unwrap_or_default(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_meaningful_content_or_reusable_prefix_derives_a_session() {
        let header = |v: Value| {
            let body = v.as_object().unwrap();
            identity(body, body, "Grok-4.5", &HeaderMap::new(), "fixture")
        };
        for content in [json!({}), json!([null, "", {"type":"text","text":" "}])] {
            assert!(header(json!({"input":[{"role":"user","content":content}]})).is_none());
        }
        let id = header(json!({"model":"Grok-4.5","input":[{"type":"input_text","text":"hello"}]}));
        assert_eq!(
            id,
            Some(session_header(
                "grok-prompt-cache:v1:fixture:grok-4.5:compat_cs_model=Grok-4.5|first_user=hello"
            ))
        );
        let with_tool = |n: Value, text: &str| json!({"tools":[{"type":"function","name":"lookup","parameters":{"minimum":n}}],"input":text});
        let first = header(with_tool(json!(1.0), "first"));
        assert!(first.is_some());
        assert_eq!(first, header(with_tool(json!(1), "next")));
        assert_ne!(first, header(with_tool(json!(2), "next")));
        assert!(
            previous_seed(
                json!({"previous_response_id":"msg_private"})
                    .as_object()
                    .unwrap()
            )
            .is_none()
        );
    }
}
