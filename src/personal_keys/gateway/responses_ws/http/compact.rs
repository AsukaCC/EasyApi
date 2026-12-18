//! Legacy compact subpaths are decoded once before use in the upstream URL.
use super::*;

pub(in crate::personal_keys::gateway) struct Compact {
    pub suffix: String,
    pub explicit: bool,
    bridge: bool,
}

impl Compact {
    pub(super) fn explicit(path: &str) -> Result<Option<Self>> {
        let invalid = || Error::new(404, "not_found_error", "Unsupported responses subpath");
        let suffix = [
            "/backend-api/codex/responses",
            "/v1/responses",
            "/responses",
        ]
        .iter()
        .find_map(|base| path.strip_prefix(base))
        .ok_or_else(invalid)?;
        let decoded = percent_encoding::percent_decode_str(suffix)
            .decode_utf8()
            .map_err(|_| invalid())?;
        let suffix = decoded.trim_end_matches('/');
        if suffix.is_empty() {
            return Ok(None);
        }
        let mut segments = suffix.strip_prefix('/').ok_or_else(invalid)?.split('/');
        if segments.next() != Some("compact") {
            return Err(invalid());
        }
        for (index, part) in segments.enumerate() {
            if index >= 7 || !crate::gemini_config::safe_path_segment(part) {
                return Err(invalid());
            }
        }
        Ok(Some(Self {
            suffix: suffix.to_owned(),
            explicit: true,
            bridge: false,
        }))
    }

    pub(super) fn bridge(&self) -> bool {
        self.bridge
    }

    pub(super) fn promoted(stream: Option<&Value>) -> Self {
        let bridge = match stream {
            Some(Value::String(s)) => {
                s == "1" || s.eq_ignore_ascii_case("true") || s.eq_ignore_ascii_case("t")
            }
            Some(Value::Number(n)) => n.as_f64().is_some_and(|v| v != 0.0),
            _ => false,
        };
        Self {
            suffix: "/compact".into(),
            explicit: false,
            bridge,
        }
    }

    pub(super) fn normalize(body: &mut Map<String, Value>) {
        // The session seed is consumed locally and removed when building the wire body.
        body.retain(|key, _| {
            matches!(
                key.as_str(),
                "model"
                    | "input"
                    | "instructions"
                    | "tools"
                    | "parallel_tool_calls"
                    | "reasoning"
                    | "service_tier"
                    | "text"
                    | "previous_response_id"
                    | "prompt_cache_key"
            )
        });
    }
}

pub(super) async fn while_waiting<F: Future>(
    work: F,
    ticks: &mut Option<tokio::time::Interval>,
    out: &mut messages::stream::Output<'_>,
) -> F::Output {
    let Some(ticks) = ticks else {
        return work.await;
    };
    tokio::pin!(work);
    loop {
        tokio::select! {
            biased;
            result = &mut work => return result,
            _ = ticks.tick(), if out.connected() => out.send(b": keepalive\n\n".to_vec(),false).await,
        }
    }
}

pub(super) async fn send_bridge(mut response: Value, out: &mut messages::stream::Output<'_>) {
    response["object"] = "response".into();
    if response["created_at"].as_i64().is_none_or(|v| v <= 0) {
        response["created_at"] =
            chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now())
                .timestamp()
                .into();
    }
    if response["status"]
        .as_str()
        .is_none_or(|s| s.trim().is_empty())
    {
        response["status"] = "completed".into();
    }
    if !response["output"].is_array() {
        response["output"] = json!([]);
    }
    // Older compatible upstreams omit total_tokens. Codex cannot deserialize that usage.
    if !["input_tokens", "output_tokens", "total_tokens"]
        .iter()
        .all(|key| response["usage"][key].is_number())
    {
        response
            .as_object_mut()
            .expect("validated Responses object")
            .remove("usage");
    }
    for (index, item) in response["output"]
        .as_array()
        .expect("array above")
        .iter()
        .filter(|v| v.is_object())
        .enumerate()
    {
        let event = json!({"type":"response.output_item.done","output_index":index,"item":item});
        out.send(
            format!("event: response.output_item.done\ndata: {event}\n\n").into_bytes(),
            false,
        )
        .await;
    }
    let event = json!({"type":"response.completed","response":response});
    out.send(
        format!("event: response.completed\ndata: {event}\n\n").into_bytes(),
        true,
    )
    .await;
}
