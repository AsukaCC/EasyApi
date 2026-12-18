//! Responses admission uses explicit image selection. A client may advertise
//! the image_gen namespace on every text turn.
use super::Error;
use serde_json::{Map, Value};

pub(super) const DENIED: &str = "Image generation is not enabled for this group";

pub(in crate::personal_keys::gateway) fn denied() -> Error {
    Error::new(403, "permission_error", DENIED)
}

pub(super) use crate::image_request::native_model as image_model;

fn field<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default().trim()
}

fn function_reference(v: &Value) -> bool {
    match field(v, "name") {
        "imagegen" => field(v, "namespace") == "image_gen",
        "image_gen.imagegen" | "image_gen__imagegen" => true,
        _ => false,
    }
}

fn selected(mut choice: &Value, named_functions: bool) -> bool {
    loop {
        if choice.as_str().map(str::trim) == Some("image_generation") {
            return true;
        }
        if !choice.is_object() {
            return false;
        }
        let kind = field(choice, "type");
        if kind == "image_generation"
            || kind == "namespace"
                && (field(choice, "name") == "image_gen"
                    || field(choice, "namespace") == "image_gen")
            || named_functions
                && (function_reference(choice) || function_reference(&choice["function"]))
            || field(&choice["function"], "name") == "image_generation"
        {
            return true;
        }
        match choice.get("tool").filter(|v| v.is_object()) {
            Some(inner) => choice = inner,
            None => return false,
        }
    }
}

pub(in crate::personal_keys::gateway) fn hosted(body: &Map<String, Value>) -> Option<&Value> {
    body.get("tools")?
        .as_array()?
        .iter()
        .find(|t| t["type"] == "image_generation")
}

pub(in crate::personal_keys::gateway) fn hosted_size<'a>(
    body: &'a Map<String, Value>,
    tool: &'a Value,
) -> &'a str {
    [tool.get("size"), body.get("size")]
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::trim)
        .find(|v| !v.is_empty())
        .unwrap_or("")
}

pub(super) fn routed(body: &Map<String, Value>, model: &str) -> bool {
    image_model(model) || explicit(body)
}

pub(super) fn explicit(body: &Map<String, Value>) -> bool {
    body.get("model")
        .and_then(Value::as_str)
        .is_some_and(image_model)
        || body
            .get("tools")
            .and_then(Value::as_array)
            .is_some_and(|tools| {
                tools
                    .iter()
                    .any(|tool| field(tool, "type") == "image_generation")
            })
        || body
            .get("tool_choice")
            .is_some_and(|choice| selected(choice, true))
}

/// The fixed forwarder keeps an explicit hosted declaration even on Spark or
/// accounts which strip the passive client image namespace.
pub(super) fn filtered_request(
    body: &Map<String, Value>,
    input_override: Option<&Value>,
) -> Option<Map<String, Value>> {
    let top = body.get("tools").and_then(Value::as_array);
    if top.is_some_and(|a| a.iter().any(|v| v["type"] == "image_generation"))
        || body
            .get("tool_choice")
            .is_some_and(|v| v["type"] == "image_generation")
    {
        return None;
    }
    fn declaration(v: &Value) -> bool {
        field(v, "type") == "image_generation"
            || field(v, "type") == "namespace" && field(v, "name") == "image_gen"
    }
    fn has_declaration(v: &Value) -> bool {
        field(v, "type") == "additional_tools"
            && v["tools"]
                .as_array()
                .is_some_and(|a| a.iter().any(declaration))
    }
    let input = input_override.or_else(|| body.get("input"));
    let clean_input = input
        .and_then(Value::as_array)
        .is_some_and(|a| a.iter().any(has_declaration));
    let clean_top = top.is_some_and(|a| a.iter().any(declaration));
    let clean_choice = body
        .get("tool_choice")
        .is_some_and(|choice| selected(choice, false));
    if !(clean_input || clean_top || clean_choice) {
        return None;
    }
    let mut result = body.clone();
    if let Some(input) = input_override {
        result.insert("input".into(), input.clone());
    }
    if clean_top && let Some(a) = result.get_mut("tools").and_then(Value::as_array_mut) {
        a.retain(|v| !declaration(v));
        if a.is_empty() {
            result.remove("tools");
        }
    }
    if clean_input && let Some(items) = result.get_mut("input").and_then(Value::as_array_mut) {
        items.retain_mut(|item| {
            if !has_declaration(item) {
                return true;
            }
            let list = item["tools"].as_array_mut().expect("additional_tools list");
            list.retain(|v| !declaration(v));
            !list.is_empty()
        });
    }
    if clean_choice {
        result.remove("tool_choice");
    }
    Some(result)
}

pub(super) fn strip_for(account: &super::Account, codex_client: bool, websocket: bool) -> bool {
    account.platform == "openai"
        && account.protocol == super::openai_ws::Protocol::Responses
        && (codex_client && account.strip_image_tools
            || crate::accounts::model_names::codex_model(&account.model) == "gpt-5.3-codex-spark"
                && (websocket || !account.passthrough))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn account_policy_removes_only_client_image_declarations() {
        let namespace = json!({"type":"namespace","name":"image_gen"});
        let other = json!({"type":"function","name":"imagegen"});
        let mut body = json!({"tools":[other,namespace],"tool_choice":{"tool":{"type":"namespace","name":"image_gen"}},
            "input":[{"type":"additional_tools","tools":[namespace]},
                {"type":"additional_tools","tools":[other,namespace]},
                {"type":"message","role":"user","content":"fixture"}]});
        let cleaned = filtered_request(body.as_object().unwrap(), None).unwrap();
        assert_eq!(cleaned["tools"], json!([other]));
        assert_eq!(cleaned["input"].as_array().unwrap().len(), 2);
        assert_eq!(cleaned["input"][0]["tools"], json!([other]));
        assert!(!cleaned.contains_key("tool_choice"));
        body["tools"]
            .as_array_mut()
            .unwrap()
            .push(json!({"type":"image_generation"}));
        assert!(filtered_request(body.as_object().unwrap(), None).is_none());
        let choice = json!({"tool_choice":{"type":"function","name":"image_gen.imagegen"}});
        assert!(filtered_request(choice.as_object().unwrap(), None).is_none());
    }

    #[test]
    fn passive_namespace_and_image_inputs_do_not_request_generation() {
        for body in [
            json!({"tools":[{"type":"namespace","name":"image_gen","tools":[{"type":"function","name":"imagegen"}]}]}),
            json!({"input":[{"type":"additional_tools","tools":[{"type":"namespace","name":"image_gen"}]}]}),
            json!({"input":[{"role":"user","content":[{"type":"input_image"}]}]}),
            json!({"model":"grok-imagine-video"}),
            json!({"tool_choice":{"function":{"namespace":"example","name":"imagegen"}}}),
        ] {
            assert!(!explicit(body.as_object().unwrap()), "{body}");
        }
        for body in [
            json!({"model":" GROK-IMAGINE-IMAGE-edit "}),
            json!({"tool_choice":"image_generation"}),
            json!({"tool_choice":{"type":"namespace","namespace":"image_gen"}}),
            json!({"tool_choice":{"tool":{"name":"image_gen__imagegen"}}}),
        ] {
            assert!(explicit(body.as_object().unwrap()), "{body}");
        }
    }
}
