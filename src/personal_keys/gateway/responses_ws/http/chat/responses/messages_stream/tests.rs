use super::*;

fn frames(bytes: &[u8]) -> Vec<Value> {
    std::str::from_utf8(bytes)
        .unwrap()
        .lines()
        .filter_map(|line| line.strip_prefix("data: "))
        .map(|s| serde_json::from_str(s).unwrap())
        .collect()
}

#[test]
fn consecutive_text_parts_and_client_tools_keep_their_announced_indices() {
    let mut tools = response_input::ToolNames::default();
    tools
        .namespaces
        .insert("files__read".into(), ("files".into(), "read".into()));
    tools.search = true;
    let mut stream = MessagesStream::new("fixture", &tools, 8192);
    let mut bytes = stream
        .accept(&json!({"type":"message_start","message":{"id":"msg_fixture"}}))
        .ok()
        .unwrap();
    for (index, (block, delta)) in [
        (
            json!({"type":"text","text":"initial"}),
            json!({"type":"text_delta","text":" A"}),
        ),
        (
            json!({"type":"text"}),
            json!({"type":"text_delta","text":"B"}),
        ),
        (
            json!({"type":"thinking"}),
            json!({"type":"thinking_delta","thinking":"why"}),
        ),
        (
            json!({"type":"tool_use","id":"call_1","name":"files__read"}),
            json!({"type":"input_json_delta","partial_json":r#"{"path":"fixture"}"#}),
        ),
        (
            json!({"type":"tool_use","id":"call_2","name":"tool_search"}),
            json!({"type":"input_json_delta","partial_json":r#"{"query":"tools"}"#}),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        for v in [
            json!({"type":"content_block_start","index":index,"content_block":block}),
            json!({"type":"content_block_delta","index":index,"delta":delta}),
            json!({"type":"content_block_stop","index":index}),
        ] {
            bytes.extend(stream.accept(&v).ok().unwrap());
        }
    }
    bytes.extend(stream.finish(&json!({"status":"completed"}), TextTokens::default()));
    let events = frames(&bytes);
    let terminal = events.last().unwrap();
    assert_eq!(terminal["type"], "response.completed");
    let out = terminal["response"]["output"].as_array().unwrap();
    assert_eq!(out.len(), 4);
    assert_eq!(out[0]["content"][0]["text"], "initial A");
    assert_eq!(out[0]["content"][1]["text"], "B");
    assert_eq!(out[1]["summary"][0]["text"], "why");
    assert_eq!(out[2]["namespace"], "files");
    assert_eq!(out[2]["name"], "read");
    assert_eq!(out[3]["type"], "tool_search_call");
    assert_eq!(out[3]["execution"], "client");
    assert_eq!(out[3]["arguments"], json!({"query":"tools"}));
    for (seq, e) in events.iter().enumerate() {
        assert_eq!(e["sequence_number"], seq);
        if let Some(index) = e["output_index"].as_u64() {
            let item = &out[index as usize];
            if !e["item_id"].is_null() {
                assert_eq!(e["item_id"], item["id"]);
            }
            if e["type"] == "response.output_item.done" {
                assert_eq!(&e["item"], item);
            }
            if e["type"] == "response.function_call_arguments.delta" {
                assert_eq!(e["name"], "read");
                assert!(e.get("namespace").is_none());
            }
        }
    }
}

#[test]
fn failed_partial_frame_continues_after_last_delivered_sequence() {
    let tools = response_input::ToolNames::default();
    let mut stream = MessagesStream::new("model", &tools, 256);
    let created = frames(
        &stream
            .accept(&json!({"type":"message_start","message":{"id":"msg_1"}}))
            .ok()
            .unwrap(),
    );
    let Err(error)=stream.accept(&json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":"large"}})) else {panic!("expected size limit")};
    let failed = frames(&stream.failure(&error));
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0]["response"]["id"], created[0]["response"]["id"]);
    assert_eq!(failed[0]["sequence_number"], 1);
    assert_eq!(failed[0]["response"]["error"]["code"], "response_too_large");
}
