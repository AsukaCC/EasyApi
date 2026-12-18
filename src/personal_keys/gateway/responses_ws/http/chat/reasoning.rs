//! Field aliases for raw Chat only. Keep provider fields and explicit nulls intact.
use serde_json::Value;

fn text(value: &Value) -> Option<&str> {
    value.as_str().filter(|s| !s.is_empty())
}

pub(super) fn request(message: &Value) -> Option<&str> {
    if message["role"] != "assistant"
        || text(&message["reasoning"]).is_some()
        || text(&message["thinking"]).is_some()
    {
        return None;
    }
    text(&message["reasoning_content"])
}

pub(super) fn response(body: &mut Value) -> bool {
    let mut changed = false;
    for choice in body
        .get_mut("choices")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        for key in ["message", "delta"] {
            let Some(obj) = choice.get_mut(key).and_then(Value::as_object_mut) else {
                continue;
            };
            if !obj.contains_key("reasoning_content")
                && let Some(source) = ["reasoning", "thinking"]
                    .into_iter()
                    .find_map(|k| text(obj.get(k)?))
            {
                obj.insert("reasoning_content".into(), Value::String(source.into()));
                changed = true;
            }
        }
    }
    changed
}

#[test]
fn raw_chat_aliases_preserve_provider_and_explicit_fields() {
    use serde_json::json;
    let mut body = json!({"choices":[{"message":{"role":"assistant","reasoning":"first","thinking":"other"},"delta":{"thinking":"next"}},{"delta":{"reasoning_content":null,"reasoning":"existing"}}]});
    assert!(response(&mut body));
    assert_eq!(body["choices"][0]["message"]["reasoning_content"], "first");
    assert_eq!(body["choices"][0]["delta"]["reasoning_content"], "next");
    assert!(body["choices"][1]["delta"]["reasoning_content"].is_null());
    assert!(!response(&mut body));
    assert_eq!(request(&body["choices"][0]["message"]), None);
    assert_eq!(
        request(&json!({"role":"assistant","reasoning_content":"x"})),
        Some("x")
    );
    assert_eq!(
        request(&json!({"role":"user","reasoning_content":"x"})),
        None
    );
}
