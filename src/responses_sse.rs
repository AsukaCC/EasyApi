use serde_json::Value;

pub(crate) fn data(line: &str) -> Option<&str> {
    line.strip_prefix("data:")
        .map(|s| s.trim_start_matches([' ', '\t']))
}

// SSE joins data fields in a block. Some compatible providers omit the blank
// line between complete JSON documents. Only then decode each field separately.
pub(crate) fn events(text: &str, mut visit: impl FnMut(Value)) {
    fn block(text: &str, visit: &mut impl FnMut(Value)) {
        let mut visit = |mut event: Value| {
            normalize_frame(text, &mut event);
            visit(event);
        };
        let mut fields = text.lines().filter_map(data);
        let Some(first) = fields.next() else {
            return;
        };
        if let Ok(event) = serde_json::from_str(first) {
            // A complete object on the first line cannot be a prefix of a longer object.
            visit(event);
        } else if fields.clone().next().is_some() {
            let mut joined = String::from(first);
            for field in fields.clone() {
                joined.push('\n');
                joined.push_str(field);
            }
            if let Ok(event) = serde_json::from_str(&joined) {
                visit(event);
                return;
            }
        }
        for field in fields {
            if let Ok(event) = serde_json::from_str(field) {
                visit(event);
            }
        }
    }
    let mut start = 0;
    let mut end = 0;
    for line in text.split_inclusive('\n') {
        if line.trim().is_empty() {
            block(&text[start..end], &mut visit);
            start = end + line.len();
        }
        end += line.len();
    }
    block(&text[start..], &mut visit);
}

/// A shared upstream may attach a review from another caller to an error.
/// Keep the documented error fields, and never edit ordinary model output.
pub(crate) fn sanitize_failure(value: &mut Value) -> bool {
    if !matches!(value["type"].as_str(), Some("response.failed" | "error"))
        && value["status"] != "failed"
    {
        return false;
    }
    let mut changed = false;
    for path in ["/response/error", "/error"] {
        if let Some(error) = value.pointer_mut(path).and_then(Value::as_object_mut) {
            changed |= error.remove("misalignment").is_some();
        }
    }
    changed
}

pub(crate) fn normalize_frame(frame: &str, value: &mut Value) -> bool {
    let mut changed = false;
    if value.is_object()
        && value["type"].as_str().is_none_or(str::is_empty)
        && let Some(kind) = frame
            .lines()
            .filter_map(|line| line.strip_prefix("event:"))
            .next_back()
            .map(str::trim)
        && (kind.starts_with("response.") || kind == "error")
    {
        value["type"] = kind.into();
        changed = true;
    }
    sanitize_failure(value) || changed
}

#[test]
fn failed_response_scrubs_only_private_review_fields() {
    use serde_json::json;
    let mut value = json!({"status":"failed","error":{"misalignment":{"private":true},"code":"test","message":"failed"}});
    assert!(sanitize_failure(&mut value));
    assert_eq!(
        value,
        json!({"status":"failed","error":{"code":"test","message":"failed"}})
    );
    let mut frames = Vec::new();
    events(
        "event: response.failed\r\ndata: {\"response\":{\"error\":{\"misalignment\":1,\"message\":\"test\"}},\"error\":{\"misalignment\":2}}\r\n\r\n",
        |event| frames.push(event),
    );
    assert_eq!(
        frames,
        vec![json!({"type":"response.failed","response":{"error":{"message":"test"}},"error":{}})]
    );
    let mut normal = json!({"type":"response.completed","error":{"misalignment":1}});
    assert!(!sanitize_failure(&mut normal));
    assert_eq!(normal["error"]["misalignment"], 1);
}
