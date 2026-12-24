// Adapted from Codex Proxy RS 63955e6d (Apache-2.0), providers/openai/tests/compat/request.rs.
// Original inputs and expected JSON. Use EasyApi's selected model and shared adapter.
use serde_json::{Value, json};

fn encode(mut body: Value, model: &str) -> Value {
    body["model"] = model.into();
    super::normalize(body.as_object_mut().unwrap(), false);
    body
}

fn encode_downstream_request(body: Value) -> Value {
    encode(body, "gpt-test")
}

#[test]
fn encoder_should_preserve_lite_input_without_top_level_instructions_or_tools() {
    let body = json!({
        "model": "gpt-test",
        "store": false,
        "input": [
            {"type": "message", "role": "developer", "content": [
                {"type": "input_text", "text": "Base instructions."}
            ]},
            {"type": "additional_tools", "tools": [
                {"type": "function", "name": "lookup", "parameters": {"type": "object"}}
            ]},
            {"type": "message", "role": "assistant", "phase": "partial_answer",
             "content": [{"type": "output_text", "text": "Still working."}]},
            {"type": "message", "role": "user", "content": "Continue."}
        ]
    });
    let encoded = encode_downstream_request(body.clone());

    let mut expected = body;
    expected["request_country"] = Value::Null;
    assert_eq!(encoded, expected);
    let websocket = super::websocket_frame(encoded.as_object().unwrap()).unwrap();
    expected["type"] = json!("response.create");
    assert_eq!(serde_json::from_str::<Value>(&websocket).unwrap(), expected);
}

#[test]
fn encoder_should_adapt_pi_responses_parameters_without_losing_codex_fields() {
    // 对照本机 Pi 0.79.0 普通 Responses 适配在 onPayload 阶段生成的正文；
    // maxTokens、temperature 和长缓存选项最终会产生下面三个顶层字段
    let body = json!({
        "model": "client-model",
        "input": [{"role": "user", "content": [{"type": "input_text", "text": "hello"}]}],
        "stream": true,
        "store": false,
        "prompt_cache_key": "client-session",
        "prompt_cache_retention": "24h",
        "max_output_tokens": 512,
        "temperature": 0.2,
        "reasoning": {"effort": "high", "summary": "auto"},
        "include": ["reasoning.encrypted_content"]
    });
    let encoded = encode(body.clone(), "gpt-test");

    assert_eq!(
        encoded,
        json!({
            "model": "gpt-test",
            "input": body["input"],
            "stream": true,
            "store": false,
            "prompt_cache_key": "client-session",
            "request_country": null,
            "reasoning": {"effort": "high", "summary": "auto"},
            "include": ["reasoning.encrypted_content"]
        })
    );
}

#[test]
fn encoder_should_expand_string_input_into_user_message_item() {
    // 公开 Responses API 的字符串 input 等价于一条 user 文本消息；
    // 目标形状对照 codex-rs/protocol/src/models.rs 的 ResponseItem::Message + ContentItem::InputText
    let encoded = encode_downstream_request(json!({"model": "gpt-test", "input": "hello"}));

    assert_eq!(
        encoded,
        json!({
            "model": "gpt-test",
            "input": [{
                "type": "message",
                "role": "user",
                "content": [{"type": "input_text", "text": "hello"}]
            }],
            "store": false,
            "request_country": null
        })
    );
    assert_eq!(encoded["input"].as_array().unwrap().len(), 1);
}

#[test]
fn encoder_should_keep_non_string_input_shapes_untouched() {
    // 数组按原样透传；空串仍展开为空文本消息，语义由上游判定
    // null、对象等既不是官方形状也没有公开 API 的等价定义，不猜测语义
    let items = json!([{"type": "message", "role": "user", "content": [
        {"type": "input_text", "text": "hi"},
        {"type": "input_image", "image_url": "data:image/png;base64,AA=="}
    ]}]);
    for input in [items, Value::Null, json!({"text": "hello"}), json!(42)] {
        let body =
            json!({"model": "gpt-test", "input": input, "store": false, "request_country": null});
        let encoded = encode_downstream_request(body.clone());

        assert_eq!(encoded, body);
    }

    let encoded = encode_downstream_request(json!({"model": "gpt-test", "input": ""}));
    assert_eq!(
        encoded["input"],
        json!([{"type": "message", "role": "user", "content": [{"type": "input_text", "text": ""}]}])
    );
}

#[test]
fn encoder_should_default_missing_store_without_changing_unknown_or_nested_fields() {
    let mut body = json!({
        "model": "client-model",
        "input": [{"role": "user", "content": [{
            "type": "input_text", "text": "temperature and max_output_tokens are tool parameter names"
        }]}],
        "future_options": {"temperature": 0.7},
        "client_metadata": {"prompt_cache_retention": "business-value", "store": true},
        "tools": [{
            "type": "function", "name": "configure_sampler",
            "parameters": {
                "type": "object",
                "properties": {
                    "temperature": {"type": "number"},
                    "max_output_tokens": {"type": "integer"},
                    "prompt_cache_retention": {"type": "string"}
                }
            }
        }]
    });
    let encoded = encode(body.clone(), "client-model");

    body["store"] = json!(false);
    body["request_country"] = Value::Null;
    assert_eq!(encoded, body);
}

#[test]
fn encoder_should_preserve_explicit_store_values() {
    for store in [json!(false), json!(true), Value::Null, json!("false")] {
        let body = json!({
            "model": "gpt-test",
            "input": [{"role": "user", "content": [{"type": "input_text", "text": "hello"}]}],
            "store": store,
            "request_country": null
        });
        let encoded = encode_downstream_request(body.clone());

        assert_eq!(encoded, body);
    }
}

#[test]
fn encoder_should_convert_system_messages_to_developer_without_changing_content() {
    let body = json!({
        "model": "client-model",
        "instructions": "Keep the existing instructions.",
        "input": [
            {
                "type": "message",
                "role": "system",
                "content": "You are a pirate.",
                "future_item_field": {"keep": true}
            },
            {
                "type": "message",
                "role": "system",
                "content": [{"type": "input_text", "text": "Be concise.", "role": "system"}]
            },
            {
                "type": "message",
                "role": "user",
                "content": [{"type": "input_text", "text": "Say hello."}]
            },
            {"type": "message", "role": "developer", "content": "Existing guidance."},
            {"role": "system", "content": "Shorthand message."},
            {"type": "computer_screenshot", "role": "system"},
            "opaque-item"
        ],
        "future_top_level_field": {"keep": true}
    });
    let encoded = encode_downstream_request(body);

    assert_eq!(
        encoded,
        json!({
            "model": "gpt-test",
            "instructions": "Keep the existing instructions.",
            "input": [
                {
                    "type": "message",
                    "role": "developer",
                    "content": "You are a pirate.",
                    "future_item_field": {"keep": true}
                },
                {
                    "type": "message",
                    "role": "developer",
                    "content": [{"type": "input_text", "text": "Be concise.", "role": "system"}]
                },
                {
                    "type": "message",
                    "role": "user",
                    "content": [{"type": "input_text", "text": "Say hello."}]
                },
                {"type": "message", "role": "developer", "content": "Existing guidance."},
                {"role": "system", "content": "Shorthand message."},
                {"type": "computer_screenshot", "role": "system"},
                "opaque-item"
            ],
            "store": false,
            "request_country": null,
            "future_top_level_field": {"keep": true}
        })
    );
}
