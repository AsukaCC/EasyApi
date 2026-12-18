//! Audio configuration, buffered input and usage details on a private Responses socket.
use super::{Result, Value, upstream};
use crate::personal_keys::gateway::responses_ws::text_usage::{count, integer};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use sha2::{Digest, Sha256};

fn format(value: &Value) -> bool {
    let Some(obj) = value.as_object() else {
        return false;
    };
    match value["type"].as_str() {
        Some("audio/pcm") => obj.len() == 2 && value["rate"].as_u64() == Some(24_000),
        Some("audio/pcmu" | "audio/pcma") => obj.len() == 1,
        _ => false,
    }
}

pub(super) fn legacy_format(value: &Value) -> bool {
    matches!(value.as_str(), Some("pcm16" | "g711_alaw" | "g711_ulaw"))
}

pub(super) fn modalities(value: &Value, legacy: bool) -> bool {
    match value.as_array().map(Vec::as_slice) {
        Some([one]) => matches!(one.as_str(), Some("text" | "audio")),
        Some([a, b]) if legacy => (a == "audio" && b == "text") || (a == "text" && b == "audio"),
        _ => false,
    }
}

pub(super) fn response_output(value: &Value) -> bool {
    let Some(response) = value.as_object() else {
        return false;
    };
    !response.is_empty()
        && response.iter().all(|(k, v)| match k.as_str() {
            "modalities" => modalities(v, true),
            "output_modalities" => !response.contains_key("modalities") && modalities(v, false),
            "voice" => voice(v),
            "output_audio_format" => legacy_format(v),
            "audio" => {
                v.get("input").is_none()
                    && session_config(v)
                    && !response.contains_key("output_audio_format")
                    && !response.contains_key("voice")
            }
            _ => false,
        })
}

pub(super) fn voice(value: &Value) -> bool {
    value.as_str().is_some_and(|s| !s.trim().is_empty())
}

// Output settings can change independently of input. Only manual input turn
// detection keeps new generations under response.create admission.
pub(super) fn session_config(value: &Value) -> bool {
    let Some(audio) = value.as_object() else {
        return false;
    };
    !audio.is_empty()
        && audio.iter().all(|(direction, value)| {
            let Some(options) = value.as_object() else {
                return false;
            };
            !options.is_empty()
                && options
                    .iter()
                    .all(|(key, v)| match (direction.as_str(), key.as_str()) {
                        ("input", "turn_detection") => v.is_null(),
                        ("input" | "output", "format") => format(v),
                        ("output", "voice") => voice(v),
                        ("output", "speed") => {
                            v.as_f64().is_some_and(|n| (0.25..=1.5).contains(&n))
                        }
                        _ => false,
                    })
        })
}

pub(in super::super) enum BufferCommand {
    Append(Vec<u8>),
    Clear,
    Commit,
}

// Retain only the digest and length across append frames. The provider receives
// the original chunks; the digest distinguishes the next generation's receipt.
#[derive(Default)]
pub(super) struct Buffer {
    hash: Sha256,
    bytes: usize,
    pub(super) pending_clears: usize,
}

impl Buffer {
    pub(super) fn command(&self, body: &super::Map<String, Value>) -> Result<BufferCommand> {
        let append = body["type"] == "input_audio_buffer.append";
        if !body
            .keys()
            .all(|k| matches!(k.as_str(), "type" | "event_id") || append && k == "audio")
        {
            return Err(super::invalid());
        }
        match body["type"].as_str() {
            Some("input_audio_buffer.append") => body
                .get("audio")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .and_then(|s| STANDARD.decode(s).ok())
                .map(BufferCommand::Append)
                .ok_or_else(super::invalid),
            Some("input_audio_buffer.clear") => Ok(BufferCommand::Clear),
            Some("input_audio_buffer.commit") if self.bytes > 0 => Ok(BufferCommand::Commit),
            _ => Err(super::invalid()),
        }
    }

    pub(super) fn size(&self, extra: usize) -> usize {
        let bytes = self.bytes.saturating_add(extra);
        bytes.div_ceil(3).saturating_mul(4)
    }

    pub(super) fn append(&mut self, chunk: &[u8]) {
        self.hash.update(chunk);
        self.bytes += chunk.len();
    }

    pub(super) fn take(&mut self) -> ([u8; 32], usize) {
        let bytes = self.size(0);
        self.bytes = 0;
        (self.hash.finalize_reset().into(), bytes)
    }
}

pub(super) fn matches_buffered(item: &Value, digest: &[u8; 32]) -> bool {
    if item["type"] != "message" || item["role"] != "user" {
        return false;
    }
    let Some([part]) = item["content"].as_array().map(Vec::as_slice) else {
        return false;
    };
    part["type"] == "input_audio"
        && (part["transcript"].is_null() || part["transcript"].is_string())
        && part.as_object().is_some_and(|fields| {
            fields
                .keys()
                .all(|k| matches!(k.as_str(), "type" | "audio" | "transcript"))
        })
        && (part["audio"].is_null()
            || part["audio"]
                .as_str()
                .and_then(|s| STANDARD.decode(s).ok())
                .is_some_and(|bytes| <[u8; 32]>::from(Sha256::digest(bytes)) == *digest))
}

pub(in super::super) fn message(item: &Value) -> bool {
    item["role"] == "user"
        && item["content"]
            .as_array()
            .is_some_and(|parts| parts.iter().any(|p| p["type"] == "input_audio"))
}

pub(in super::super) fn input(part: &Value) -> bool {
    let Some(obj) = part.as_object() else {
        return false;
    };
    if part["type"] != "input_audio" {
        return false;
    }
    let data = if let Some(audio) = part.get("input_audio") {
        if obj.len() != 2
            || !audio.as_object().is_some_and(|a| a.len() == 2)
            || !matches!(audio["format"].as_str(), Some("wav" | "mp3"))
        {
            return false;
        }
        audio["data"].as_str()
    } else {
        if !obj
            .keys()
            .all(|k| matches!(k.as_str(), "type" | "audio" | "transcript"))
            || !(part["transcript"].is_null() || part["transcript"].is_string())
        {
            return false;
        }
        part["audio"].as_str()
    };
    data.is_some_and(|s| !s.is_empty() && STANDARD.decode(s).is_ok())
}

// The fixed relay bills aggregate input, output and cache counts. Audio and
// text modality counts describe those totals and must not become extra charges.
#[derive(Default)]
pub(in super::super) struct Details {
    realtime: Vec<(&'static str, Value)>,
    fields: Vec<(&'static str, bool, &'static str, u64)>,
}

// Realtime uses singular "token_details" for descriptive counters. The
// fixed relay prices the aggregate totals and the plural Responses cache fields.
fn realtime_parts(detail: &Value, total: u64, input: bool) -> bool {
    let Some(obj) = detail.as_object() else {
        return detail.is_null();
    };
    let mut remaining = total;
    for (key, value) in obj {
        match key.as_str() {
            "text_tokens" | "audio_tokens" | "image_tokens" => {
                let Some(left) = integer(value).and_then(|n| remaining.checked_sub(n)) else {
                    return false;
                };
                remaining = left;
            }
            "cached_tokens" if input && integer(value).is_some_and(|n| n <= total) => (),
            "cached_tokens_details" if input => {
                let limit = detail
                    .get("cached_tokens")
                    .and_then(integer)
                    .unwrap_or(total);
                if !realtime_parts(value, limit, false) {
                    return false;
                }
                if let Some(parts) = value.as_object()
                    && parts.iter().any(|(key, hit)| {
                        obj.get(key)
                            .and_then(integer)
                            .is_some_and(|all| integer(hit).is_some_and(|n| n > all))
                    })
                {
                    return false;
                }
            }
            _ => return false,
        }
    }
    true
}

impl Details {
    pub(in super::super) fn take(usage: &mut Value) -> Result<Self> {
        let mut out = Self::default();
        for (key, primary, alias, input) in [
            ("input_token_details", "input_tokens", "prompt_tokens", true),
            (
                "output_token_details",
                "output_tokens",
                "completion_tokens",
                false,
            ),
        ] {
            if let Some(value) = usage.as_object_mut().and_then(|obj| obj.remove(key)) {
                let total = count(usage, primary, alias).ok_or_else(upstream)?;
                if !realtime_parts(&value, total, input) {
                    return Err(upstream());
                }
                out.realtime.push((key, value));
            }
        }
        let buckets = [
            ("input_tokens_details", "input_tokens", "prompt_tokens"),
            ("prompt_tokens_details", "input_tokens", "prompt_tokens"),
            (
                "output_tokens_details",
                "output_tokens",
                "completion_tokens",
            ),
            (
                "completion_tokens_details",
                "output_tokens",
                "completion_tokens",
            ),
        ];
        if !buckets.iter().any(|(bucket, _, _)| {
            let d = &usage[*bucket];
            d.get("audio_tokens").is_some()
                || d["cached_tokens_details"].get("audio_tokens").is_some()
        }) {
            return Ok(out);
        }
        for (bucket, primary, alias) in buckets {
            let detail = &usage[bucket];
            if !detail.is_object() {
                continue;
            }
            let total = count(usage, primary, alias).ok_or_else(upstream)?;
            if let Some(split) = detail
                .get("cached_tokens_details")
                .filter(|v| v.get("audio_tokens").is_some())
            {
                if primary != "input_tokens" {
                    return Err(upstream());
                }
                for key in ["audio_tokens", "text_tokens", "image_tokens"] {
                    if let (Some(hit), Some(all)) = (split.get(key), detail.get(key))
                        && integer(hit).ok_or_else(upstream)? > integer(all).ok_or_else(upstream)?
                    {
                        return Err(upstream());
                    }
                }
                let cached = match detail.get("cached_tokens") {
                    Some(v) if !v.is_null() => integer(v).ok_or_else(upstream)?,
                    _ => total,
                };
                if cached > total {
                    return Err(upstream());
                }
                out.extract(
                    &mut usage[bucket]["cached_tokens_details"],
                    bucket,
                    true,
                    cached,
                )?;
            }
            out.extract(&mut usage[bucket], bucket, false, total)?;
        }
        Ok(out)
    }

    fn extract(
        &mut self,
        detail: &mut Value,
        bucket: &'static str,
        cached: bool,
        total: u64,
    ) -> Result<()> {
        let obj = detail.as_object_mut().ok_or_else(upstream)?;
        let mut remaining = total;
        for key in ["audio_tokens", "text_tokens", "image_tokens"] {
            if let Some(v) = obj.get(key) {
                let n = integer(v).ok_or_else(upstream)?;
                remaining = remaining.checked_sub(n).ok_or_else(upstream)?;
                // Image counters feed the existing image tariff.
                if key != "image_tokens" {
                    self.fields.push((bucket, cached, key, n));
                    if !cached || key != "text_tokens" {
                        obj.remove(key);
                    }
                }
            }
        }
        Ok(())
    }

    pub(in super::super) fn restore(self, public_usage: &mut Value) {
        for (key, detail) in self.realtime {
            public_usage[key] = detail;
        }
        for (bucket, cached, key, n) in self.fields {
            if cached {
                public_usage[bucket]["cached_tokens_details"][key] = n.into();
            } else {
                public_usage[bucket][key] = n.into();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_complete_inline_audio_is_accepted() {
        for part in [
            json!({"type":"input_audio","audio":"!"}),
            json!({"type":"input_audio","audio":"","transcript":"empty"}),
            json!({"type":"input_audio","input_audio":{"format":"ogg","data":"AAEC"}}),
            json!({"type":"input_audio","audio":"AAEC","input_audio":{"format":"wav","data":"AAEC"}}),
        ] {
            assert!(!input(&part));
        }
    }

    #[test]
    fn realtime_breakdowns_are_descriptive_and_bounded_by_their_aggregates() {
        let totals = json!({"input_tokens":5,"output_tokens":2});
        let mut usage = totals.clone();
        usage["input_token_details"] = json!({
            "audio_tokens":3,"text_tokens":2,"cached_tokens":2,
            "cached_tokens_details":{"audio_tokens":1,"text_tokens":1}
        });
        usage["output_token_details"] = json!({"audio_tokens":2,"text_tokens":0});
        let original = usage.clone();
        let Ok(details) = Details::take(&mut usage) else {
            panic!("realtime breakdown rejected");
        };
        assert_eq!(usage, totals);
        details.restore(&mut usage);
        assert_eq!(usage, original);

        for (key, invalid) in [
            ("input_token_details", json!({"text_tokens":-1})),
            (
                "output_token_details",
                json!({"audio_tokens":2,"text_tokens":1}),
            ),
            ("output_token_details", json!({"cached_tokens":1})),
            ("input_token_details", json!({"cached_tokens":6})),
            (
                "input_token_details",
                json!({"audio_tokens":1,"cached_tokens_details":{"audio_tokens":2}}),
            ),
            (
                "input_token_details",
                json!({"cached_tokens":1,"cached_tokens_details":{"audio_tokens":1,"text_tokens":1}}),
            ),
            (
                "input_token_details",
                json!({"cached_tokens_details":{"unexpected":"private"}}),
            ),
        ] {
            let mut usage = totals.clone();
            usage[key] = invalid;
            assert!(Details::take(&mut usage).is_err());
        }
    }

    #[test]
    fn audio_breakdowns_must_fit_reported_totals() {
        for detail in [
            json!({"audio_tokens":-1}),
            json!({"audio_tokens":2,"text_tokens":2}),
            json!({"audio_tokens":1,"cached_tokens":2,"cached_tokens_details":{"audio_tokens":2}}),
            json!({"audio_tokens":2,"cached_tokens":1,"cached_tokens_details":{"audio_tokens":1,"text_tokens":1}}),
        ] {
            let mut usage =
                json!({"input_tokens":3,"output_tokens":0,"input_tokens_details":detail});
            assert!(Details::take(&mut usage).is_err());
        }
        let mut usage = json!({"input_tokens":3,"output_tokens":0,"input_tokens_details":{"audio_tokens":2,"cached_tokens_details":{"audio_tokens":1}}});
        let original = usage.clone();
        let Ok(details) = Details::take(&mut usage) else {
            panic!("valid audio breakdown was rejected");
        };
        assert!(usage["input_tokens_details"].get("cached_tokens").is_none());
        details.restore(&mut usage);
        assert_eq!(usage, original);
    }
}
