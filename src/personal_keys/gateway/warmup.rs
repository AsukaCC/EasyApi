use axum::{
    Json,
    response::{IntoResponse, Response, Sse, sse::Event},
};
use futures_util::{StreamExt, stream};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::{convert::Infallible, time::Duration};

pub(super) enum Probe {
    Warmup,
    Suggestion,
    Haiku,
}

#[derive(Deserialize)]
struct Block {
    #[serde(rename = "type")]
    kind: Option<String>,
    text: Option<String>,
}

#[derive(Deserialize)]
struct Message {
    role: Option<String>,
    content: Option<Vec<Option<Block>>>,
}

#[derive(Deserialize)]
struct Prompt {
    text: Option<String>,
}

#[derive(Deserialize)]
struct Request {
    messages: Option<Vec<Option<Message>>>,
    system: Option<Vec<Option<Prompt>>>,
}

pub(super) fn detect(
    raw: &[u8],
    body: &Map<String, Value>,
    model: &str,
    cli: bool,
) -> Option<Probe> {
    if body.get("stream").is_some_and(|v| !v.is_boolean()) {
        return None;
    }
    if cli
        && model.to_ascii_lowercase().contains("haiku")
        && body.get("max_tokens").and_then(Value::as_u64) == Some(1)
    {
        return Some(Probe::Haiku);
    }
    let wire = std::str::from_utf8(raw).ok()?;
    let suggestion = wire.contains("[SUGGESTION MODE:");
    let warmup = wire.contains("title") || wire.contains("Warmup");
    if !suggestion && !warmup {
        return None;
    }
    let req: Request = serde_json::from_slice(raw).ok()?;
    let messages = req.messages.as_deref().unwrap_or_default();
    if suggestion
        && let Some(Some(last)) = messages.last()
        && last.role.as_deref() == Some("user")
        && let Some(Some(first)) = last.content.as_ref().and_then(|blocks| blocks.first())
        && first.kind.as_deref() == Some("text")
        && first
            .text
            .as_deref()
            .is_some_and(|s| s.starts_with("[SUGGESTION MODE:"))
    {
        return Some(Probe::Suggestion);
    }
    if !warmup {
        return None;
    }
    const TITLE: &str = "Please write a 5-10 word title for the following conversation:";
    const TOPIC: &str = "nalyze if this message indicates a new conversation topic. If it does, extract a 2-3 word title";
    for msg in messages.iter().flatten() {
        for block in msg.content.as_deref().unwrap_or_default().iter().flatten() {
            if block.kind.as_deref() == Some("text")
                && block
                    .text
                    .as_deref()
                    .is_some_and(|s| s == "Warmup" || s.contains(TITLE))
            {
                return Some(Probe::Warmup);
            }
        }
    }
    req.system
        .unwrap_or_default()
        .iter()
        .flatten()
        .any(|block| block.text.as_deref().is_some_and(|s| s.contains(TOPIC)))
        .then_some(Probe::Warmup)
}

impl Probe {
    pub(super) fn reply(&self, model: &str, streaming: bool) -> Response {
        let mut bytes = [0; 22];
        let mut id = String::from("msg_01");
        if getrandom::fill(&mut bytes).is_ok() {
            const ALPHABET: &[u8] =
                b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
            id.extend(
                bytes
                    .iter()
                    .map(|b| char::from(ALPHABET[usize::from(*b) % ALPHABET.len()])),
            );
        } else {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default();
            id.push_str(&now.as_nanos().to_string());
        }
        let mut message = json!({"type":"message","role":"assistant","model":model,"id":id,"content":[],"stop_reason":null,"stop_sequence":null,"stop_details":null,"usage":{"input_tokens":10,"cache_creation_input_tokens":0,"cache_read_input_tokens":0,"output_tokens":0}});
        if !streaming {
            let (text, stop, tokens) = match self {
                Self::Warmup => ("New Conversation", "end_turn", 2),
                Self::Suggestion => ("", "end_turn", 1),
                Self::Haiku => ("#", "max_tokens", 1),
            };
            message["content"] = json!([{"type":"text","text":text}]);
            message["stop_reason"] = stop.into();
            message["usage"]["output_tokens"] = tokens.into();
            message["usage"]["cache_creation"] =
                json!({"ephemeral_5m_input_tokens":0,"ephemeral_1h_input_tokens":0});
            return Json(message).into_response();
        }
        let deltas: &[&str] = match self {
            Self::Suggestion => &[""],
            Self::Warmup | Self::Haiku => &["New", " Conversation"],
        };
        let mut frames = vec![
            json!({"type":"message_start","message":message}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
        ];
        frames.extend(deltas.iter().map(|text| json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":text}})));
        frames.extend([
            json!({"type":"content_block_stop","index":0}),
            json!({"type":"message_delta","delta":{"stop_reason":"end_turn","stop_sequence":null,"stop_details":null},"usage":{"output_tokens":deltas.len()}}),
            json!({"type":"message_stop"}),
        ]);
        let events =
            stream::iter(frames.into_iter().enumerate()).then(|(index, frame)| async move {
                if index > 0 {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                Ok::<_, Infallible>(
                    Event::default()
                        .event(frame["type"].as_str().unwrap())
                        .data(frame.to_string()),
                )
            });
        (
            [
                ("cache-control", "no-cache"),
                ("connection", "keep-alive"),
                ("x-accel-buffering", "no"),
            ],
            Sse::new(events),
        )
            .into_response()
    }
}
