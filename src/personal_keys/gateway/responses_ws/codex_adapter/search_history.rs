// Adapted from Codex Proxy RS 63955e6d (Apache-2.0), modified for EasyApi.
use super::search_tools::tools_declare_search;
use serde_json::{Map, Value, json};

pub(super) fn normalize_body(body: &mut Map<String, Value>, lite: bool) -> bool {
    // 原生续接的历史声明可能仅在上游连接中，不能从本轮增量推断工具缺失
    if body
        .get("previous_response_id")
        .is_some_and(|id| !id.is_null())
    {
        return false;
    }
    let Some(input) = body.get("input").and_then(Value::as_array) else {
        return false;
    };
    if !input.iter().any(|item| item["type"] == "web_search_call") {
        return false;
    }
    let tools = match body.get("tools") {
        None | Some(Value::Null) => &[][..],
        Some(Value::Array(tools)) => tools.as_slice(),
        _ => return false,
    };
    if tools_declare_search(tools) {
        return false;
    }
    let mut has_tools = !tools.is_empty();
    for item in input {
        if matches!(
            item.get("type").and_then(Value::as_str),
            Some("additional_tools" | "tool_search_output")
        ) {
            let Some(tools) = item.get("tools").and_then(Value::as_array) else {
                // 不修补非法工具结构，保留上游原有校验
                return false;
            };
            if tools_declare_search(tools) {
                return false;
            }
            has_tools |= !tools.is_empty();
        }
    }
    let disable_tools = !has_tools;
    if disable_tools
        && !body
            .get("tool_choice")
            .is_none_or(|choice| matches!(choice.as_str(), Some("auto" | "none")))
    {
        return false;
    }
    let insert_at = input.len()
        - usize::from(
            input
                .last()
                .is_some_and(|item| item["type"] == "compaction_trigger"),
        );
    let tool = json!({"type":"web_search", "external_web_access":false});
    if lite {
        let Some(input) = body.get_mut("input").and_then(Value::as_array_mut) else {
            return false;
        };
        // 独立追加声明，不改写已有历史项及其 ID，且保留末尾压缩触发项的位置
        input.insert(
            insert_at,
            json!({"type":"additional_tools", "role":"developer", "tools":[tool]}),
        );
    } else if let Some(Value::Array(tools)) = body.get_mut("tools") {
        tools.push(tool);
    } else {
        body.insert("tools".to_owned(), json!([tool]));
    }
    // 无工具请求只获得历史解释声明；已有工具请求保留调用方的工具选择，新增搜索仅可读缓存
    if disable_tools {
        body.insert("tool_choice".to_owned(), json!("none"));
    }
    true
}
