use super::count::{Failure, Usage};
use crate::accounts::dispatch::public_response_body;
use serde_json::{Value, json};

#[derive(Default)]
struct Collected {
    antigravity: bool,
    images: Vec<Value>,
    image_bytes: usize,
    first_ms: Option<i64>,
    last: Option<Value>,
    last_with_parts: Option<Value>,
    text: String,
    usage: Option<Usage>,
}

impl Collected {
    fn line(
        &mut self,
        line: &[u8],
        start: std::time::Instant,
        limit: usize,
        secret: &impl Fn(&str) -> bool,
    ) -> Result<bool, Failure> {
        if self.antigravity
            && line
                .strip_prefix(b"event:")
                .is_some_and(|event| event.trim_ascii() == b"error")
        {
            return Err(Failure::Read);
        }
        let Some(payload) = line.strip_prefix(b"data:").map(<[u8]>::trim_ascii) else {
            return Ok(false);
        };
        if payload == b"[DONE]" {
            return Ok(true);
        }
        let Ok(mut event) = serde_json::from_slice::<Value>(payload) else {
            return Ok(false);
        };
        if !public_response_body(payload, secret) {
            return Err(Failure::PrivateResponse);
        }
        if let Some(inner) = event
            .get_mut("response")
            .filter(|v| v.is_object() || v.is_array())
        {
            event = inner.take();
        }
        if !event.is_object() {
            return Ok(false);
        }
        if self.antigravity && event.get("error").is_some_and(|e| !e.is_null()) {
            return Err(Failure::Read);
        }
        if self.antigravity && self.first_ms.is_none() {
            self.first_ms = Some(
                start
                    .elapsed()
                    .as_millis()
                    .try_into()
                    .map_err(|_| Failure::Read)?,
            );
        }
        if let Some(metadata) = event.get("usageMetadata").filter(|v| !v.is_null()) {
            self.usage = Some(Usage::from_metadata(metadata)?);
        }
        if let Some(parts) = event
            .pointer("/candidates/0/content/parts")
            .and_then(Value::as_array)
            .filter(|parts| parts.iter().any(Value::is_object))
        {
            for part in parts {
                if self.antigravity && part["inlineData"].is_object() {
                    let size = serde_json::to_vec(part).map_err(|_| Failure::Read)?.len();
                    if size
                        > limit
                            .saturating_sub(self.image_bytes)
                            .saturating_sub(self.text.len())
                    {
                        return Err(Failure::TooLarge);
                    }
                    self.image_bytes += size;
                    self.images.push(part.clone());
                }
                if !self.antigravity && part["thought"] == true {
                    continue;
                }

                if let Some(text) = part["text"].as_str() {
                    if text.len()
                        > limit
                            .saturating_sub(self.image_bytes)
                            .saturating_sub(self.text.len())
                    {
                        return Err(Failure::TooLarge);
                    }
                    self.text.push_str(text);
                }
            }
            self.last_with_parts = Some(event);
            self.last = None;
        } else if self.last_with_parts.is_none() {
            self.last = Some(event);
        }
        Ok(false)
    }

    fn finish(
        self,
        limit: usize,
        secret: &impl Fn(&str) -> bool,
    ) -> Result<(Vec<u8>, Option<Usage>, Option<i64>), Failure> {
        if self.antigravity && self.last_with_parts.is_none() && self.last.is_none() {
            return Err(Failure::EmptyStream);
        }
        let mut result = self
            .last_with_parts
            .or(self.last)
            .unwrap_or_else(|| json!({}));
        if !self.text.is_empty() || !self.images.is_empty() {
            let parts = result
                .pointer_mut("/candidates/0/content/parts")
                .and_then(Value::as_array_mut)
                .ok_or(Failure::Read)?;
            if !self.images.is_empty() && !parts.iter().any(|part| part.get("inlineData").is_some())
            {
                parts.extend(self.images);
            }
            if !self.text.is_empty() {
                if let Some(part) = parts.iter_mut().find(|part| {
                    (self.antigravity || part["thought"] != true) && part.get("text").is_some()
                }) {
                    part["text"] = self.text.into();
                } else {
                    parts.insert(0, json!({"text":self.text}));
                }
            }
        }
        let bytes = serde_json::to_vec(&result).map_err(|_| Failure::Read)?;
        if bytes.len() > limit {
            return Err(Failure::TooLarge);
        }
        if !public_response_body(&bytes, secret) {
            return Err(Failure::PrivateResponse);
        }
        Ok((bytes, self.usage, self.first_ms))
    }
}

pub(super) async fn response(
    upstream: &mut reqwest::Response,
    line_limit: usize,
    limit: usize,
    antigravity: bool,
    start: std::time::Instant,
    secret: impl Fn(&str) -> bool,
) -> Result<(Vec<u8>, Option<Usage>, Option<i64>), Failure> {
    let mut collected = Collected {
        antigravity,
        ..Default::default()
    };
    let mut line = Vec::new();
    while let Some(chunk) = upstream.chunk().await.map_err(|_| Failure::Read)? {
        for part in chunk.split_inclusive(|&byte| byte == b'\n') {
            let segment = part.strip_suffix(b"\n").unwrap_or(part);
            if segment.len() > line_limit.saturating_sub(line.len()) {
                return Err(Failure::TooLarge);
            }
            line.extend_from_slice(segment);
            if part.ends_with(b"\n") {
                if collected.line(&line, start, limit, &secret)? {
                    return collected.finish(limit, &secret);
                }
                line.clear();
            }
        }
    }
    collected.line(&line, start, limit, &secret)?;
    collected.finish(limit, &secret)
}
