//! Final-model checks shared by HTTP, replay and native response.create.
use serde_json::{Map, Value, json};

pub(super) fn configuration_update(item: &Value) -> bool {
    item["type"] == "configuration_update"
        && item["reasoning"]["effort"].is_string()
        && item.as_object().is_some_and(|fields| {
            fields
                .keys()
                .all(|k| matches!(k.as_str(), "type" | "reasoning" | "id"))
        })
        && item["reasoning"]
            .as_object()
            .is_some_and(|fields| fields.len() == 1)
}

fn active(input: &Value) -> Option<usize> {
    input.as_array()?.iter().rposition(|item| {
        item["type"] == "configuration_update"
            && item["reasoning"]["effort"].as_str().is_some_and(|v| {
                crate::groups::normalized_effort(v).is_some()
                    || matches!(
                        v.trim().to_ascii_lowercase().as_str(),
                        "none" | "disabled" | "persistent"
                    )
            })
    })
}

pub(super) fn validate(fields: &Map<String, Value>, model: &str) -> Result<(), &'static str> {
    if !crate::accounts::model_names::astra63(model) {
        return Ok(());
    }
    let invalid = |v: &str| {
        ["none", "minimal"]
            .iter()
            .any(|level| v.trim().eq_ignore_ascii_case(level))
    };
    if [
        fields
            .get("input")
            .and_then(|v| Some(&v[active(v)?]["reasoning"]["effort"])),
        fields.get("reasoning").and_then(|v| v.get("effort")),
        fields.get("reasoning_effort"),
        fields.get("output_config").and_then(|v| v.get("effort")),
    ]
    .into_iter()
    .flatten()
    .filter_map(Value::as_str)
    .any(invalid)
        || fields
            .get("model")
            .and_then(Value::as_str)
            .is_some_and(|s| s.trim().rsplit(['-', '_', ' ']).next().is_some_and(invalid))
        || model
            .trim()
            .rsplit(['-', '_', ' '])
            .next()
            .is_some_and(invalid)
        || fields
            .get("thinking")
            .and_then(|v| v.get("type"))
            .and_then(Value::as_str)
            .is_some_and(|v| v.eq_ignore_ascii_case("disabled"))
    {
        return Err("gpt-6.3-astra requires reasoning effort low, medium, high, xhigh or max");
    }
    Ok(())
}

pub(super) fn prepare(fields: &mut Map<String, Value>, model: &str) -> Result<(), &'static str> {
    validate(fields, model)?;
    if !crate::accounts::model_names::astra63(model) {
        return Ok(());
    }
    for field in ["temperature", "top_p", "top_logprobs", "logprobs"] {
        fields.remove(field);
    }
    if let Some(Value::Array(include)) = fields.get_mut("include") {
        include.retain(|item| item != "message.output_text.logprobs");
    }
    Ok(())
}

pub(super) fn codex_input(fields: &mut Map<String, Value>) {
    if let Some(input @ Value::String(_)) = fields.get_mut("input") {
        *input = if input.as_str().unwrap().trim().is_empty() {
            json!([])
        } else {
            json!([{"type":"message", "role":"user", "content":input}])
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filter_final_astra_model_only() {
        let model = "gpt-6.3-astra-2026-12-01";
        let mut fields = json!({"temperature":0,"top_p":0,"top_logprobs":3,"logprobs":false,"reasoning":{"effort":"max"},"include":["message.output_text.logprobs","reasoning.encrypted_content","message.output_text.logprobs"]});
        let original = fields.clone();
        prepare(fields.as_object_mut().unwrap(), "gpt-6.2-astra").unwrap();
        assert_eq!(fields, original);
        prepare(fields.as_object_mut().unwrap(), model).unwrap();
        assert_eq!(
            fields,
            json!({"reasoning":{"effort":"max"},"include":["reasoning.encrypted_content"]})
        );
        fields["reasoning_effort"] = json!("None");
        assert!(prepare(fields.as_object_mut().unwrap(), model).is_err());
    }
    #[test]
    fn codex_preserves_user_text_and_existing_items() {
        for (input, expected) in [
            (
                json!(" a "),
                json!([{"type":"message","role":"user","content":" a "}]),
            ),
            (json!("  "), json!([])),
            (json!([1]), json!([1])),
        ] {
            let mut fields = json!({"input":input});
            codex_input(fields.as_object_mut().unwrap());
            assert_eq!(fields["input"], expected);
        }
    }
}

/// Resolve the most recent recognized Codex update. Earlier updates remain history.
pub(super) fn apply_ceiling(
    fields: &mut Map<String, Value>,
    model: &str,
    policy: &crate::groups::ReasoningPolicy,
) -> Result<(), String> {
    let ceiling = |value: &mut Value| -> Result<(), String> {
        if let Some(raw) = value.as_str()
            && let Some(level) = policy.ceiling(raw, model)?
        {
            *value = level.into();
        }
        Ok(())
    };
    if let Some(v) = fields.get_mut("reasoning_effort") {
        ceiling(v)?;
    }
    for key in ["output_config", "reasoning"] {
        if let Some(v) = fields.get_mut(key).and_then(|v| v.get_mut("effort")) {
            ceiling(v)?;
        }
    }
    if let Some(input) = fields.get_mut("input")
        && let Some(index) = active(input)
    {
        ceiling(&mut input[index]["reasoning"]["effort"])?;
    }
    if let Some(reasoning) = fields.get_mut("reasoning").and_then(Value::as_object_mut)
        && let Some(experimental) = reasoning
            .get_mut("experimental")
            .and_then(Value::as_object_mut)
        && experimental.get("persistent").is_some_and(Value::is_object)
        && let Some(level) = policy.ceiling("persistent", model)?
    {
        experimental.remove("persistent");
        if experimental.is_empty() {
            reasoning.remove("experimental");
        }
        reasoning.insert("effort".into(), level.into());
    }
    Ok(())
}

#[test]
fn astra_routed_ceiling_checks_only_the_active_update_and_persistent_mode() {
    let model = "gpt-6.3-astra";
    let mut body = json!({"model":"alias","reasoning":{"experimental":{"persistent":{}}},"input":[{"type":"configuration_update","reasoning":{"effort":"none"}},{"type":"configuration_update","reasoning":{"effort":"max"}},{"type":"configuration_update","reasoning":{"effort":"unknown"}}]});
    let mut cfg = json!({"max_reasoning_effort":"high"});
    let policy = crate::groups::ReasoningPolicy::take(cfg.as_object_mut().unwrap()).unwrap();
    validate(body.as_object().unwrap(), model).unwrap();
    apply_ceiling(body.as_object_mut().unwrap(), model, &policy).unwrap();
    assert_eq!(body["input"][0]["reasoning"]["effort"], "none");
    assert_eq!(body["input"][1]["reasoning"]["effort"], "high");
    assert_eq!(body["reasoning"], json!({"effort":"high"}));
    body["input"][1]["reasoning"]["effort"] = "minimal".into();
    assert!(validate(body.as_object().unwrap(), model).is_err());
    body["input"][1]["reasoning"]["effort"] = "persistent".into();
    let mut cfg = json!({"max_reasoning_effort":"high","max_reasoning_effort_over_limit":"deny"});
    let deny = crate::groups::ReasoningPolicy::take(cfg.as_object_mut().unwrap()).unwrap();
    assert!(apply_ceiling(body.as_object_mut().unwrap(), model, &deny).is_err());
}
