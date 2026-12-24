use super::*;
use serde_json::json;

fn convert(request: &Value) -> Value {
    let body = request
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, v)| (k.as_str(), v))
        .collect();
    translate_chat(&body).unwrap()
}

#[test]
fn direct_chat_conversion_preserves_pairing_and_model_options() {
    let chat = json!({
        "model":"synthetic", "stream":true, "max_completion_tokens":2,
        "messages":[
            {"role":"system","content":"Respond briefly."},
            {"role":"user","content":"query"},
            {"role":"assistant","content":null,"tool_calls":[{"id":"call_1","type":"function",
                "function":{"name":"file/read","arguments":"{}"}}]},
            {"role":"tool","tool_call_id":"call_1","content":"ok"}],
        "tools":[{"type":"function","function":{"name":"file/read","parameters":{"type":"object"}}}],
        "tool_choice":{"type":"function","function":{"name":"file/read"}},
        "reasoning_effort":"high", "response_format":{"type":"json_object"}
    });
    let mut body = convert(&chat);
    let aliases = super::super::http_body(body.as_object_mut().unwrap(), false, false, true);
    assert_eq!(body["input"][0]["role"], "developer");
    assert_eq!(body["input"][2]["type"], "function_call");
    assert_eq!(body["input"][3]["type"], "function_call_output");
    assert_eq!(body["input"][2]["call_id"], "call_1");
    assert_eq!(body["input"][3]["call_id"], "call_1");
    assert_eq!(body["tools"][0]["name"], body["tool_choice"]["name"]);
    assert_eq!(body["input"][2]["name"], body["tools"][0]["name"]);
    assert_eq!(
        aliases[body["tools"][0]["name"].as_str().unwrap()],
        "file/read"
    );
    assert_eq!(body["reasoning"]["effort"], "high");
    assert_eq!(body["text"]["format"]["type"], "json_object");
    assert!(body.get("max_output_tokens").is_none());
    assert_eq!(chat["max_completion_tokens"], 2);
}

#[test]
fn completion_and_stream_have_the_same_usage_and_only_one_terminal() {
    let reply = json!({"id":"resp_fixture","model":"mapped","status":"completed",
        "output":[{"id":"msg_fixture","type":"message","role":"assistant",
            "content":[{"type":"output_text","text":"ok"}]}],
        "usage":{"input_tokens":10,"output_tokens":4,"total_tokens":14,
            "input_tokens_details":{"cached_tokens":3},"output_tokens_details":{"reasoning_tokens":2}}});
    let start = Instant::now();
    let json = completion(&reply, "receipt", start, "alias").unwrap();
    assert_eq!(json["model"], "alias");
    assert_eq!(json["id"], "chatcmpl-receipt");
    assert_eq!(json["choices"][0]["message"]["content"], "ok");
    assert_eq!(json["usage"]["prompt_tokens_details"]["cached_tokens"], 3);
    assert_eq!(
        json["usage"]["completion_tokens_details"]["reasoning_tokens"],
        2
    );
    let mut stream = Stream::new("receipt", start, "alias", true);
    let event = json!({"type":"response.completed","response":reply});
    let bytes = stream.encode(&event, true).unwrap();
    let data = String::from_utf8(bytes).unwrap();
    assert_eq!(data.matches("data: [DONE]").count(), 1);
    let frames: Vec<Value> = data
        .lines()
        .filter_map(|s| s.strip_prefix("data: "))
        .filter(|&s| s != "[DONE]")
        .map(|s| serde_json::from_str(s).unwrap())
        .collect();
    assert_eq!(
        frames.first().unwrap()["choices"][0]["delta"]["role"],
        "assistant"
    );
    assert_eq!(frames.last().unwrap()["usage"], json["usage"]);
    assert!(
        frames
            .iter()
            .all(|c| c["id"] == json["id"] && c["model"] == "alias")
    );
    assert!(stream.encode(&event, true).is_none());
    let mut broken = Stream::new("receipt", start, "alias", false);
    assert!(
        broken
            .encode(&json!({"type":"response.created"}), true)
            .is_none()
    );
}

#[test]
fn invalid_chat_and_ambiguous_usage_are_not_reported_as_success() {
    let mut body = json!({"model":"synthetic","messages":[{"role":"user","content":"test"}],"n":2});
    assert!(request::convert_request(body.as_object().unwrap().clone()).is_err());
    body = json!({"status":"completed","output":[],"usage":{"input_tokens":3,"output_tokens":4,"total_tokens":8}});
    let usage = super::super::usage::extract_usage(&body).unwrap();
    assert!(!super::super::usage::billable_usage_is_complete(
        &body, usage
    ));

    assert!(!super::super::complete_usage(&body["usage"]));
    assert!(!super::super::complete_usage(&json!({"output_tokens":0})));
    assert!(!super::super::complete_usage(
        &json!({"input_tokens":5,"output_tokens":2,"cached_tokens":4,"cache_write_tokens":2})
    ));
    assert!(super::super::complete_usage(
        &json!({"prompt_tokens":5,"completion_tokens":2,"total_tokens":7})
    ));
}
