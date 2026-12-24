use super::super::response_model::Observation;
use super::{Account, Error, Result, invalid, paid, wire::upstream};
use serde_json::{Map, Value};

pub(super) fn dial_timeout(account: &Account) -> Error {
    if account.ws_mode == crate::gemini_config::WsMode::Passthrough {
        Error::new(504, "ws_dial_timeout", "upstream websocket connect timeout")
    } else {
        upstream()
    }
}

pub(super) fn handshake_error(status: u16) -> Error {
    let error = match status {
        429 => Error::new(
            status,
            "ws_turn_capacity",
            "upstream websocket is busy, please retry later",
        ),
        401 | 403 => Error::new(
            status,
            "ws_handshake_rejected",
            "upstream websocket authentication failed",
        ),
        400..=499 => Error::new(
            status,
            "ws_handshake_rejected",
            "upstream websocket handshake rejected",
        ),
        _ => upstream(),
    };
    error.with_upstream_status(status)
}

pub(super) fn policy_rejection(event: &Value) -> bool {
    [&event["error"], &event["response"]["error"]]
        .iter()
        .any(|e| {
            e["code"].as_str().is_some_and(|s| {
                [
                    "cyber_policy",
                    "content_policy_violation",
                    "safety_violation",
                ]
                .iter()
                .any(|code| code.eq_ignore_ascii_case(s.trim()))
            })
        })
}

pub(super) fn request_fields(fields: &Map<String, Value>) -> bool {
    fields.iter().all(|(key, value)| match key.as_str() {
        "response" => {
            !fields.contains_key("output_modalities")
                && !fields.contains_key("modalities")
                && audio::response_output(value)
        }
        "output_modalities" => {
            !fields.contains_key("modalities") && audio::modalities(value, false)
        }
        "modalities" => audio::modalities(value, true),
        "metadata" => {
            value.is_null()
                || value
                    .as_object()
                    .is_some_and(|m| m.values().all(Value::is_string))
        }
        "text" => value.is_null() || value.is_object(),
        "include" => {
            value.is_null()
                || value
                    .as_array()
                    .is_some_and(|a| a.iter().all(Value::is_string))
        }
        "logprobs" => value.is_null() || value.is_boolean(),
        "top_logprobs" => value.is_null() || value.is_u64(),
        "temperature" | "top_p" => value.is_null() || value.is_number(),
        "truncation" | "user" => value.is_null() || value.is_string(),
        name if super::codex_adapter::codex_option(name) => {
            value.is_null()
                || match name {
                    "max_tokens" | "max_completion_tokens" => value.as_u64().is_some_and(|n| n > 0),
                    "frequency_penalty" | "presence_penalty" => value.is_number(),
                    "chat_template_kwargs" | "prompt_cache_options" => value.is_object(),
                    "stop_sequences" => value
                        .as_array()
                        .is_some_and(|items| items.iter().all(Value::is_string)),
                    "request_country" | "safety_identifier" => value.is_string(),
                    _ => false,
                }
        }
        _ => false,
    })
}

pub(super) fn session_model(body: &Map<String, Value>, paid: bool) -> Result<Option<&str>> {
    if !body
        .keys()
        .all(|k| matches!(k.as_str(), "type" | "event_id" | "session"))
        || body.get("event_id").is_some_and(|v| !v.is_string())
    {
        return Err(invalid());
    }
    let session = body
        .get("session")
        .and_then(Value::as_object)
        .ok_or_else(invalid)?;
    if session.is_empty()
        || !session.iter().all(|(key, value)| match key.as_str() {
            "model" => value
                .as_str()
                .is_some_and(|s| super::openai_ws::model_name(s.trim())),
            "type" if paid => value == "realtime",
            "audio" if paid => {
                audio::session_config(value)
                    && !(value.get("input").is_some()
                        && (session.contains_key("input_audio_format")
                            || session.contains_key("turn_detection")))
                    && !(value.get("output").is_some()
                        && (session.contains_key("output_audio_format")
                            || session.contains_key("voice")))
            }
            "turn_detection" if paid => value.is_null(),
            "input_audio_format" | "output_audio_format" if paid => audio::legacy_format(value),
            "voice" if paid => audio::voice(value),
            "output_modalities" if paid => {
                !session.contains_key("modalities") && audio::modalities(value, false)
            }
            "modalities" if paid => audio::modalities(value, true),
            _ => false,
        })
        || session.keys().all(|key| key == "type")
    {
        return Err(invalid());
    }
    Ok(session.get("model").and_then(Value::as_str).map(str::trim))
}

pub(super) mod audio;
mod conversation;
mod output;
pub(super) use conversation::{Conversation, ItemCommand};

// Both moderation policies consume Responses message content. Preserve the original
// tool result, including its call ID and representation, on the wire and receipt.
pub(super) fn audit_item(item: &Value) -> Value {
    if matches!(
        item["type"].as_str(),
        Some("function_call_output" | "custom_tool_call_output")
    ) {
        serde_json::json!({"type":"message","role":"user","content":item["output"]})
    } else {
        item.clone()
    }
}

pub(super) fn control(kind: Option<&str>) -> bool {
    matches!(
        kind,
        Some(
            "session.update"
                | "conversation.item.create"
                | "conversation.item.delete"
                | "conversation.item.retrieve"
                | "input_audio_buffer.append"
                | "input_audio_buffer.clear"
                | "input_audio_buffer.commit"
        )
    )
}

pub(super) fn starts_output(kind: &str) -> bool {
    !matches!(
        kind,
        "response.output_item.added" | "response.output_item.done"
    ) && (kind.contains(".delta") || kind.starts_with("response.output"))
}

pub(super) fn has_image_part(content: &Value) -> bool {
    content.as_array().is_some_and(|parts| {
        parts
            .iter()
            .any(|p| matches!(p["type"].as_str(), Some("input_image" | "image_url")))
    })
}

pub(super) fn notice(kind: &str) -> bool {
    matches!(
        kind,
        "session.created"
            | "session.updated"
            | "rate_limits.updated"
            | "conversation.item.created"
            | "conversation.item.added"
            | "conversation.item.retrieved"
            | "input_audio_buffer.committed"
            | "input_audio_buffer.cleared"
            | "conversation.item.deleted"
            | "conversation.item.done"
            | "conversation.item.input_audio_transcription.delta"
            | "conversation.item.input_audio_transcription.completed"
            | "conversation.item.input_audio_transcription.failed"
    )
}

// Unknown event fields can contain escaped JSON strings. Compare decoded names
// and values before returning an upstream frame to the holder of a personal Key.
pub(super) fn check_public(account: &Account, key: &str, event: &Value) -> Result<()> {
    let sensitive = |s: &str| account.echoes_credential(s) || s.contains(key);
    fn contains(value: &Value, sensitive: &impl Fn(&str) -> bool) -> bool {
        match value {
            Value::String(s) => sensitive(s),
            Value::Object(map) => map
                .iter()
                .any(|(k, v)| sensitive(k) || contains(v, sensitive)),
            Value::Array(items) => items.iter().any(|v| contains(v, sensitive)),
            _ => false,
        }
    }
    if contains(event, &sensitive) {
        return Err(upstream());
    }
    Ok(())
}

// A nonterminal top-level id can identify the event or an output item. Only
// use it when a terminal frame lacks both explicit response identity fields.
pub(super) fn bind_frame(raw: &Value, terminal: bool, active: &mut Option<String>) -> Result<bool> {
    fn read(value: Option<&Value>) -> Result<Option<&str>> {
        match value {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) if s.trim().is_empty() => Ok(None),
            Some(value) => value
                .as_str()
                .map(str::trim)
                .and_then(paid::valid_response_id)
                .map(Some)
                .ok_or_else(upstream),
        }
    }
    let nested = read(raw["response"].get("id"))?;
    let envelope = read(raw.get("response_id"))?;
    if nested
        .zip(envelope)
        .is_some_and(|(left, right)| left != right)
    {
        return Err(upstream());
    }
    let id = match nested.or(envelope) {
        None if terminal => read(raw.get("id"))?,
        id => id,
    };
    if let Some(id) = id {
        match active {
            Some(current) if current != id => return Err(upstream()),
            None => *active = Some(id.to_owned()),
            _ => {}
        }
    }
    Ok(id.is_some())
}

// Prepare the billing copy after saving the original envelope for delivery.
// An earlier event alone cannot assign an ID to an anonymous terminal receipt.
pub(super) fn terminal(
    raw: &mut Value,
    id: Option<&str>,
    account: &Account,
    key: &str,
    observed: &Observation,
) -> Result<Value> {
    check_public(account, key, raw)?;
    let public = raw.clone();
    if let Some(response) = raw.get_mut("response").and_then(Value::as_object_mut) {
        if !response.contains_key("status") && public["response"]["status_details"].is_null() {
            let status = match public["type"].as_str() {
                Some("response.done" | "response.completed") => Some("completed"),
                Some("response.incomplete") => Some("incomplete"),
                Some("response.cancelled" | "response.canceled") => Some("cancelled"),
                _ => None,
            };
            if let Some(status) = status {
                response.insert("status".into(), status.into());
            }
        }
        if let Some(id) = id
            && response.get("id").and_then(Value::as_str) != Some(id)
        {
            response.insert("id".into(), id.into());
        }
        if response
            .get("model")
            .is_none_or(|v| v.is_null() || v.as_str().is_some_and(|s| s.trim().is_empty()))
            && (!observed.conflict
                || public["model"]
                    .as_str()
                    .is_some_and(|s| !s.trim().is_empty()))
            && let Some(model) = observed.model()
        {
            response.insert("model".into(), model.into());
        }
    }
    // Realtime providers can use response.done for any terminal status. The
    // receipt and continuation follow that status; the client keeps the envelope.
    if public["type"] == "response.done" {
        let kind = match public["response"]["status"].as_str() {
            Some("failed") => Some("response.failed"),
            Some("incomplete") => Some("response.incomplete"),
            Some("cancelled" | "canceled") => Some("response.cancelled"),
            _ => None,
        };
        if kind == Some("response.failed")
            && raw["response"]["error"].is_null()
            && public["response"]["status_details"]["error"].is_object()
        {
            raw["response"]["error"] = public["response"]["status_details"]["error"].clone();
        }
        if let Some(kind) = kind {
            raw["type"] = kind.into();
        }
    }
    Ok(public)
}

pub(super) fn frame(text: String, binary: bool) -> tokio_tungstenite::tungstenite::Message {
    use tokio_tungstenite::tungstenite::Message;
    if binary {
        Message::binary(text.into_bytes())
    } else {
        Message::text(text)
    }
}
pub(super) fn client_frame(text: String, binary: bool) -> axum::extract::ws::Message {
    use axum::extract::ws::Message;
    if binary {
        Message::Binary(text.into_bytes().into())
    } else {
        Message::text(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn audio_settings_require_a_paid_session_and_preserve_manual_input() {
        for (session, valid) in [
            (
                json!({"modalities":["text","audio"],"voice":"alloy","output_audio_format":"pcm16"}),
                true,
            ),
            (
                json!({"audio":{"output":{"format":{"type":"audio/pcma"}}},"input_audio_format":"g711_ulaw"}),
                true,
            ),
            (
                json!({"audio":{"input":{"format":{"type":"audio/pcmu"}}},"output_audio_format":"g711_alaw"}),
                true,
            ),
            (
                json!({"audio":{"input":{"turn_detection":{"type":"server_vad"}},"output":{"voice":"alloy"}}}),
                false,
            ),
            (
                json!({"audio":{"output":{"format":{"type":"audio/pcm","rate":0}}}}),
                false,
            ),
            (json!({"audio":{"output":{"speed":2}}}), false),
            (
                json!({"audio":{"output":{"voice":"alloy"}},"voice":"echo"}),
                false,
            ),
            (
                json!({"modalities":["text"],"output_modalities":["audio"]}),
                false,
            ),
            (json!({"output_modalities":["audio","audio"]}), false),
        ] {
            let body = json!({"type":"session.update","session":session});
            let fields = body.as_object().unwrap();
            assert_eq!(session_model(fields, true).is_ok(), valid, "{session}");
            assert!(session_model(fields, false).is_err());
        }
        for (params, valid) in [
            (json!({"output_modalities":["audio"]}), true),
            (json!({"modalities":["text","audio"]}), true),
            (
                json!({"modalities":["audio"],"output_modalities":["audio"]}),
                false,
            ),
            (json!({"output_modalities":[]}), false),
            (
                json!({"response":{"output_modalities":["audio"],"audio":{"output":{"voice":"alloy"}}}}),
                true,
            ),
            (
                json!({"response":{"model":"unadmitted","output_modalities":["audio"]}}),
                false,
            ),
            (
                json!({"response":{"audio":{"input":{"turn_detection":null}}}}),
                false,
            ),
            (
                json!({"response":{"output_modalities":["audio"]},"modalities":["text"]}),
                false,
            ),
        ] {
            assert_eq!(request_fields(params.as_object().unwrap()), valid);
        }
    }

    #[test]
    fn only_terminal_frames_use_the_top_level_id_as_fallback() {
        let mut active = None;
        let unbound = json!({"id":"evt_not_a_response"});
        assert_eq!(bind_frame(&unbound, false, &mut active).ok(), Some(false));
        assert!(bind_frame(&unbound, true, &mut active).is_err());
        let first = json!({"id":"evt_message","response":{"id":"resp_a"}});
        assert_eq!(bind_frame(&first, false, &mut active).ok(), Some(true));
        assert_eq!(
            bind_frame(&json!({"event_id":"resp_a"}), true, &mut active).ok(),
            Some(false)
        );
        for bad in [
            json!({"id":"resp_b"}),
            json!({"response_id":"resp_b","response":{"id":"resp_a"}}),
        ] {
            assert!(bind_frame(&bad, true, &mut active).is_err());
        }
        let blank = json!({"id":" resp_a ","response_id":"","response":{"id":null}});
        assert_eq!(bind_frame(&blank, true, &mut active).ok(), Some(true));
        assert_eq!(active.as_deref(), Some("resp_a"));
    }
}
