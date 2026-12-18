//! Convert InvokeModel JSON and AWS EventStream chunk envelopes to Anthropic Messages.
use crate::gemini_config::SseLimits;
use axum::http::{HeaderMap, HeaderValue, header};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Map, Value};

pub(super) fn response_headers(source: &HeaderMap, stream: bool) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(if stream {
            "text/event-stream"
        } else {
            "application/json"
        }),
    );
    if let Some(id) = source.get("x-amzn-requestid") {
        headers.insert("x-request-id", id.clone());
    }
    headers
}

pub(super) fn invocation_usage(doc: &mut Value) {
    let Some(body) = doc.as_object_mut() else {
        return;
    };
    if !body
        .get("amazon-bedrock-invocationMetrics")
        .is_some_and(Value::is_object)
    {
        return;
    }
    let Some(Value::Object(mut metrics)) = body.remove("amazon-bedrock-invocationMetrics") else {
        return;
    };
    if body.contains_key("usage") {
        return;
    }
    let mut usage = Map::new();
    for (from, to) in [
        ("inputTokenCount", "input_tokens"),
        ("outputTokenCount", "output_tokens"),
    ] {
        if let Some(count) = metrics.remove(from) {
            usage.insert(to.into(), count);
        }
    }
    if !usage.is_empty() {
        body.insert("usage".into(), usage.into());
    }
}

#[derive(Default)]
pub(super) struct Decoder {
    frame: Vec<u8>,
}

impl Decoder {
    pub(super) fn incomplete(&self) -> bool {
        !self.frame.is_empty()
    }

    // Consume at most one frame. Retain partial data across network chunks
    // and heartbeat ticks; validate the prelude before buffering the payload.
    pub(super) fn next(
        &mut self,
        chunk: &mut &[u8],
        limits: SseLimits,
    ) -> Result<Option<Vec<u8>>, &'static str> {
        self.fill(chunk, 12);
        if self.frame.len() < 12 {
            return Ok(None);
        }
        let prelude = &self.frame[..12];
        let total = word(&prelude[..4]) as usize;
        let headers = word(&prelude[4..8]) as usize;
        if word(&prelude[8..]) != crc32fast::hash(&prelude[..8])
            || headers > 128 * 1024
            || total
                .checked_sub(16 + headers)
                .is_none_or(|len| len > 16 * 1024 * 1024)
        {
            return Err("invalid Bedrock prelude");
        }
        self.fill(chunk, total);
        if self.frame.len() < total {
            return Ok(None);
        }
        let frame = &self.frame[..total - 4];
        if crc32fast::hash(frame) != word(&self.frame[total - 4..]) {
            return Err("invalid Bedrock checksum");
        }
        let event = if chunk_event(&frame[12..12 + headers])? {
            let payload: Value = serde_json::from_slice(&frame[12 + headers..])
                .map_err(|_| "invalid Bedrock envelope")?;
            let encoded = payload["bytes"].as_str().ok_or("missing Bedrock chunk")?;
            let raw = STANDARD
                .decode(encoded)
                .map_err(|_| "invalid Bedrock chunk")?;
            if raw.len() > limits.line() {
                return Err("Bedrock event too large");
            }
            let mut doc: Value =
                serde_json::from_slice(&raw).map_err(|_| "invalid Bedrock event")?;
            invocation_usage(&mut doc);
            let kind = doc["type"].as_str().unwrap_or("");
            if !kind
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            {
                return Err("invalid Bedrock event type");
            }
            let mut event = Vec::new();
            if !kind.is_empty() {
                event.extend_from_slice(b"event: ");
                event.extend_from_slice(kind.as_bytes());
                event.push(b'\n');
            }
            let event_header_len = event.len();
            event.extend_from_slice(b"data: ");
            serde_json::to_writer(&mut event, &doc).map_err(|_| "invalid Bedrock event")?;
            event.push(b'\n');
            if event_header_len > limits.line()
                || event.len() - event_header_len > limits.line()
                || event.len() > limits.event()
                || 1 + usize::from(event_header_len != 0) > limits.lines()
            {
                return Err("Bedrock event too large");
            }
            event.push(b'\n');
            Some(event)
        } else {
            None
        };
        self.frame.clear();
        Ok(event)
    }

    fn fill(&mut self, chunk: &mut &[u8], target: usize) {
        let (part, rest) = chunk.split_at(chunk.len().min(target.saturating_sub(self.frame.len())));
        self.frame.extend_from_slice(part);
        *chunk = rest;
    }
}

fn word(bytes: &[u8]) -> u32 {
    u32::from_be_bytes(bytes.try_into().expect("four bytes from a complete frame"))
}

fn chunk_event(mut headers: &[u8]) -> Result<bool, &'static str> {
    fn take<'a>(bytes: &mut &'a [u8], len: usize) -> Result<&'a [u8], &'static str> {
        let (field, rest) = bytes
            .split_at_checked(len)
            .ok_or("invalid Bedrock header length")?;
        *bytes = rest;
        Ok(field)
    }
    let mut chunk = false;
    while !headers.is_empty() {
        let size = take(&mut headers, 1)?[0];
        let name = take(&mut headers, usize::from(size))?;
        let kind = take(&mut headers, 1)?[0];
        let len = match kind {
            0 | 1 => 0,
            2 => 1,
            3 => 2,
            4 => 4,
            5 | 8 => 8,
            9 => 16,
            6 | 7 => {
                let n = take(&mut headers, 2)?;
                usize::from(u16::from_be_bytes([n[0], n[1]]))
            }
            _ => return Err("invalid Bedrock header type"),
        };
        let value = take(&mut headers, len)?;
        if name == b":exception-type"
            || name == b":message-type" && matches!(value, b"exception" | b"error")
        {
            return Err("Bedrock reported a stream error");
        }
        if name == b":event-type" {
            chunk = kind == 7 && value == b"chunk";
        }
    }
    Ok(chunk)
}

pub(super) fn content_filter(body: &[u8]) -> Option<String> {
    super::super::count::response::upstream_message(body).filter(|msg| {
        msg.to_lowercase()
            .contains("blocked by content filtering policy")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn frame(doc: &Value) -> Vec<u8> {
        let headers = b"\x0b:event-type\x07\x00\x05chunk";
        let payload = json!({"bytes": STANDARD.encode(doc.to_string())}).to_string();
        let size = (16 + headers.len() + payload.len()) as u32;
        let mut bytes = size.to_be_bytes().to_vec();
        bytes.extend_from_slice(&(headers.len() as u32).to_be_bytes());
        bytes.extend_from_slice(&crc32fast::hash(&bytes).to_be_bytes());
        bytes.extend_from_slice(headers);
        bytes.extend_from_slice(payload.as_bytes());
        bytes.extend_from_slice(&crc32fast::hash(&bytes).to_be_bytes());
        bytes
    }

    #[test]
    fn fragmented_stop_preserves_explicit_usage_and_translates_metrics() {
        let stop = json!({"type":"message_stop","amazon-bedrock-invocationMetrics":{
            "inputTokenCount":4,"outputTokenCount":3
        }});
        for explicit in [None, Some(json!({"output_tokens":7}))] {
            let mut input = stop.clone();
            if let Some(usage) = &explicit {
                input["usage"] = usage.clone();
            }
            let frame = frame(&input);
            let mut decoder = Decoder::default();
            let mut output = None;
            for mut part in frame.chunks(3) {
                assert!(output.is_none());
                output = decoder.next(&mut part, SseLimits::default()).unwrap();
                assert!(part.is_empty());
            }
            let event = output.unwrap();
            let data = event
                .strip_prefix(b"event: message_stop\ndata: ")
                .unwrap()
                .strip_suffix(b"\n\n")
                .unwrap();
            let doc: Value = serde_json::from_slice(data).unwrap();
            assert_eq!(
                doc["usage"],
                explicit.unwrap_or(json!({"input_tokens":4,"output_tokens":3}))
            );
            assert!(doc.get("amazon-bedrock-invocationMetrics").is_none());
            assert!(!decoder.incomplete());
        }
    }

    #[test]
    fn rejects_corrupt_frame_and_oversized_prelude() {
        let mut bytes = frame(&json!({"type":"ping"}));
        *bytes.last_mut().unwrap() ^= 1;
        assert!(
            Decoder::default()
                .next(&mut bytes.as_slice(), SseLimits::default())
                .is_err()
        );
        let mut prelude = u32::MAX.to_be_bytes().to_vec();
        prelude.extend_from_slice(&0u32.to_be_bytes());
        prelude.extend_from_slice(&crc32fast::hash(&prelude).to_be_bytes());
        assert!(
            Decoder::default()
                .next(&mut prelude.as_slice(), SseLimits::default())
                .is_err()
        );
    }
}
