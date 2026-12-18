//! Decode a bounded SSE response from an upstream even when the client requested JSON.
pub(super) mod output;
use serde_json::Value;

pub(super) enum Terminal {
    Response {
        kind: String,
        value: Value,
    },
    Failed {
        event: Value,
        billable: bool,
        receipt: Option<Value>,
    },
    Missing,
}

pub(super) fn has_framing(body: &[u8]) -> bool {
    body.split(|b| *b == b'\n')
        .any(|line| line.starts_with(b"data:") || line.starts_with(b"event:"))
}

use crate::responses_sse::{data, events};

pub(super) fn decode(text: &str) -> Terminal {
    decode_with(text, false, |_| {})
}

pub(super) fn track_response_id(active: &mut Option<String>, event: &Value) -> super::Result<()> {
    for id in [&event["response"]["id"], &event["response_id"]]
        .into_iter()
        .filter_map(Value::as_str)
    {
        if active.as_deref().is_some_and(|current| current != id) {
            return Err(super::upstream());
        }
        active.get_or_insert_with(|| id.to_owned());
    }
    Ok(())
}

pub(super) fn decode_with(text: &str, grok: bool, mut observe: impl FnMut(&mut Value)) -> Terminal {
    let mut first = None;
    let mut completed = None;
    let mut observed_usage = false;
    let mut await_quota_receipt = false;
    // End the Grok response at the SSE sentinel, including when the provider
    // leaves additional bytes in a buffered HTTP body.
    let text = if grok {
        let mut end = 0;
        for line in text.split_inclusive('\n') {
            if data(line).is_some_and(|v| v.trim() == "[DONE]") {
                break;
            }
            end += line.len();
        }
        &text[..end]
    } else {
        text
    };
    events(text, |mut event| {
        if grok && matches!(first, Some(Terminal::Failed { .. })) && !await_quota_receipt {
            return;
        }
        observe(&mut event);
        let kind = event["type"].as_str().unwrap_or("");
        let success = matches!(kind, "response.completed" | "response.done");
        if await_quota_receipt
            && let Some(Terminal::Failed {
                billable, receipt, ..
            }) = &mut first
        {
            *billable |= [&event["usage"], &event["response"]["usage"]]
                .into_iter()
                .any(super::stream::has_usage);
            if matches!(
                kind,
                "response.failed"
                    | "response.completed"
                    | "response.done"
                    | "response.incomplete"
                    | "response.cancelled"
                    | "response.canceled"
            ) {
                await_quota_receipt = false;
                *receipt = Some(event);
            }
            return;
        }
        if first.is_none() {
            observed_usage |= [&event["usage"], &event["response"]["usage"]]
                .into_iter()
                .any(super::stream::has_usage);
            if matches!(kind, "error" | "response.failed") {
                await_quota_receipt = grok
                    && kind == "error"
                    && super::stream::failure::Failure::parse(&event, true)
                        .is_ok_and(|f| f.rate_limited());
                first = Some(Terminal::Failed {
                    event,
                    billable: observed_usage,
                    receipt: None,
                });
                return;
            }
            if matches!(
                kind,
                "response.incomplete" | "response.canceled" | "response.cancelled"
            ) {
                first = Some(if event["response"].is_object() {
                    Terminal::Response {
                        kind: kind.to_owned(),
                        value: event["response"].take(),
                    }
                } else {
                    Terminal::Missing
                });
                return;
            }
            if success {
                first = Some(Terminal::Missing);
            }
        }
        if success && completed.is_none() && event["response"].is_object() {
            completed = Some((kind.to_owned(), event["response"].take()));
        }
    });
    if let Some(failure @ Terminal::Failed { .. }) = first {
        return failure;
    }
    let (kind, mut response) = match (completed, first) {
        (Some(pair), _) => pair,
        (_, Some(Terminal::Response { kind, value })) => (kind, value),
        _ => return Terminal::Missing,
    };
    if response["output"].as_array().is_none_or(Vec::is_empty) {
        let mut output = output::Output::default();
        events(text, |event| output.add(event));
        let items = output.finish();
        if !items.is_empty() {
            response["output"] = items.into();
        }
    }
    if let Some(items) = response["output"].as_array_mut() {
        for item in items {
            output::normalize_image(item);
            output::fix_arguments(item);
        }
    }
    Terminal::Response {
        kind,
        value: response,
    }
}

pub(super) fn remap_lines(text: &str, model: &str) -> Option<Vec<u8>> {
    let mut output = Vec::new();
    let mut copied = 0;
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let end = offset + line.len();
        let content = line.trim_end_matches(['\r', '\n']);
        if let Some(field) = data(content)
            && let Ok(mut event) = serde_json::from_str::<Value>(field)
        {
            let mut changed = false;
            for path in ["/model", "/response/model"] {
                if let Some(v) = event.pointer_mut(path)
                    && v.is_string()
                    && v != model
                {
                    *v = model.into();
                    changed = true;
                }
            }
            if changed {
                output.extend_from_slice(&text.as_bytes()[copied..offset]);
                output.extend_from_slice(b"data: ");
                serde_json::to_writer(&mut output, &event).expect("writing a JSON value to memory");
                output.extend_from_slice(&line.as_bytes()[content.len()..]);
                copied = end;
            }
        }
        offset = end;
    }
    if copied == 0 {
        return None;
    }
    output.extend_from_slice(&text.as_bytes()[copied..]);
    Some(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn response(events: &[Value], terminal: Value) -> Value {
        let mut wire = String::new();
        for e in events.iter().chain([&terminal]) {
            wire.push_str(&format!("data: {e}\r\n\r\n"));
        }
        match decode(&wire) {
            Terminal::Response { value, .. } => value,
            _ => panic!("expected final JSON"),
        }
    }

    #[test]
    fn done_items_take_priority_and_preserve_unknown_fields() {
        let item = json!({"type":"function_call","id":"call","name":"reader","arguments":"{\"n\":1}{\"n\":1}","extra":[null,7]});
        let compact = json!({"type":"compaction","id":"c","encrypted_content":"fixture"});
        let events = [
            json!({"type":"response.output_item.added","item":compact}),
            json!({"type":"response.output_text.delta","delta":"partial"}),
            json!({"type":"response.output_item.done","item":item}),
            json!({"type":"response.output_item.done","item":item}),
        ];
        let end = json!({"type":"response.incomplete","response":{"status":"incomplete","output":[],"incomplete_details":{"reason":"max_output_tokens"}}});
        let value = response(&events, end);
        assert_eq!(value["status"], "incomplete");
        let output = value["output"].as_array().unwrap();
        assert_eq!(output.len(), 2);
        assert_eq!(output[0]["arguments"], "{\"n\":1}");
        assert_eq!(output[0]["extra"], json!([null, 7]));
        assert_eq!(output[1], compact);
        let authoritative = json!([{"type":"message","content":["final"]}]);
        assert_eq!(
            response(
                &events,
                json!({"type":"response.done","response":{"output":authoritative}})
            )["output"],
            authoritative
        );
    }

    #[test]
    fn interleaved_tool_deltas_and_summary_keep_wire_order() {
        let call = |i, name| json!({"type":"response.output_item.added","output_index":i,"item":{"type":"function_call","name":name,"encrypted_function_args":null}});
        let delta = |i, text| json!({"type":"response.function_call_arguments.delta","output_index":i,"delta":text});
        let value = response(
            &[
                call(8, "one"),
                call(2, "two"),
                delta(2, "[]"),
                delta(8, "{}"),
                json!({"type":"response.reasoning_summary_text.delta","delta":"summary"}),
                json!({"type":"response.output_text.delta","delta":"text"}),
            ],
            json!({"type":"response.cancelled","response":{"output":null}}),
        );
        assert_eq!(value["output"][0]["summary"][0]["text"], "summary");
        assert_eq!(value["output"][1]["role"], "assistant");
        assert_eq!(value["output"][2]["arguments"], "{}");
        assert_eq!(value["output"][3]["arguments"], "[]");
        assert!(
            value["output"][2]
                .get("encrypted_function_args")
                .unwrap()
                .is_null()
        );
    }

    #[test]
    fn multiline_terminal_and_embedded_framing_marker_are_distinct() {
        let text = "event: response.done\r\ndata: {\"type\":\"response.done\",\r\ndata: \"response\":{\"output\":[1]}}\r\n";
        assert!(
            matches!(decode(text),Terminal::Response {kind, value:v} if kind=="response.done" && v["output"]==json!([1]))
        );
        assert!(!has_framing(br#"{"text":"data: event: foo"}"#));
        let partial = "data: {\"response\":{\"model\":\"mapped\"},\"delta\":\"mapped\"}\r\n\r\n";
        let bytes = remap_lines(partial, "visible").unwrap();
        assert_eq!(
            bytes,
            b"data: {\"delta\":\"mapped\",\"response\":{\"model\":\"visible\"}}\r\n\r\n"
        );
    }
}

#[cfg(test)]
mod receipt_identity_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn provider_ids_must_match_across_buffered_events() {
        let mut id = None;
        assert!(track_response_id(&mut id, &json!({"response":{"id":"provider:1"}})).is_ok());
        assert!(track_response_id(&mut id, &json!({"item_id":"item:8"})).is_ok());
        assert!(track_response_id(&mut id, &json!({"response_id":"provider:1"})).is_ok());
        assert!(track_response_id(&mut id, &json!({"response":{"id":"provider:2"}})).is_err());
        assert!(
            track_response_id(
                &mut id,
                &json!({"response":{"id":"provider:1"},"response_id":"provider:2"})
            )
            .is_err()
        );
    }
}
