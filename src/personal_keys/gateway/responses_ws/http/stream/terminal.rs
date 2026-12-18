//! Repair missing terminal output using the deltas the text client has received.
use super::super::buffered::output::Deltas;
use super::{Result, upstream};
use serde_json::Value;

pub(super) struct Output {
    deltas: Option<Deltas>,
    remaining: usize,
}

impl Output {
    pub(super) fn new(limit: usize) -> Self {
        Self {
            deltas: Some(Deltas::default()),
            remaining: limit,
        }
    }

    pub(super) fn observe(&mut self, kind: &str, event: &Value, bytes: usize) {
        let Some(deltas) = self.deltas.as_mut() else {
            return;
        };
        let retained = match kind {
            "response.output_text.delta"
            | "response.reasoning_summary_text.delta"
            | "response.function_call_arguments.delta" => {
                event["delta"].as_str().map_or(0, str::len)
            }
            "response.output_item.added"
                if matches!(
                    event["item"]["type"].as_str(),
                    Some("function_call" | "custom_tool_call")
                ) =>
            {
                bytes
            }
            _ => return,
        };
        if let Some(remaining) = self.remaining.checked_sub(retained) {
            self.remaining = remaining;
            deltas.add(event);
        } else {
            // The provider may still supply an authoritative output at completion.
            self.deltas = None;
        }
    }

    pub(super) fn finish(&mut self, upstream_output: &Value) -> Result<Option<Value>> {
        if upstream_output.as_array().is_some_and(|a| !a.is_empty()) {
            return Ok(None);
        }
        let items = self.deltas.take().ok_or_else(upstream)?.finish();
        if items.is_empty() && upstream_output.is_array() {
            Ok(None)
        } else {
            Ok(Some(items.into()))
        }
    }
}

// EventBuffer has already enforced its line and byte limits. Store only the
// boundaries between complete data documents. Ordinary frames need no allocation.
pub(super) fn adjacent_boundaries(frame: &str) -> Vec<usize> {
    let mut cuts = Vec::new();
    let mut offset = 0;
    let mut previous: Option<(&str, usize)> = None;
    for line in frame.split_inclusive('\n') {
        offset += line.len();
        let Some(value) = line
            .strip_prefix("data:")
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if let Some((first, end)) = previous {
            if cuts.is_empty()
                && !(first == "[DONE]"
                    || first.starts_with('{')
                        && serde_json::from_str::<serde::de::IgnoredAny>(first).is_ok())
            {
                break;
            }
            cuts.push(end);
        }
        previous = Some((value, offset));
    }
    cuts
}

// Preserve the SSE envelope (id, retry, comments, event name and line endings).
pub(super) fn replace_data(frame: &str, event: &Value) -> serde_json::Result<Vec<u8>> {
    encode_data(frame, event, None)
}

pub(super) fn encode_data(
    frame: &str,
    event: &Value,
    rename: Option<&str>,
) -> serde_json::Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut wrote = false;
    for line in frame.split_inclusive('\n') {
        if line.starts_with("data:") {
            if !wrote {
                out.extend_from_slice(b"data: ");
                serde_json::to_writer(&mut out, event)?;
                let content = line.trim_end_matches(['\r', '\n']);
                out.extend_from_slice(&line.as_bytes()[content.len()..]);
                wrote = true;
            }
        } else if let Some(name) = rename.filter(|_| line.starts_with("event:")) {
            out.extend_from_slice(b"event: ");
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(&line.as_bytes()[line.trim_end_matches(['\r', '\n']).len()..]);
        } else {
            out.extend_from_slice(line.as_bytes());
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn authoritative_output_can_finish_after_local_budget_is_exhausted() {
        let delta = json!({"type":"response.output_text.delta","delta":"four"});
        let mut output = Output::new(3);
        output.observe("response.output_text.delta", &delta, 100);
        assert!(matches!(
            output.finish(&json!([{"type":"message"}])),
            Ok(None)
        ));
        assert!(output.finish(&json!([])).is_err());
    }

    #[test]
    fn rewrite_preserves_event_metadata_around_multiline_payloads() {
        let frame = ": begin\r\nevent: response.created\r\ndata: {\r\nid: x\r\ndata: }\r\nretry: 10\r\n\r\n";
        assert_eq!(
            replace_data(frame, &json!({})).unwrap(),
            b": begin\r\nevent: response.created\r\ndata: {}\r\nid: x\r\nretry: 10\r\n\r\n"
        );
    }
}
