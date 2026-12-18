use super::Member;
use crate::accounts::codex_catalog::Metadata;
use serde_json::{Value, json};

fn effort(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "off" | "disabled" | "none" => Some("none"),
        "extra-high" | "extra_high" | "xhigh" => Some("xhigh"),
        "minimal" => Some("minimal"),
        "low" => Some("low"),
        "medium" => Some("medium"),
        "high" => Some("high"),
        "max" => Some("max"),
        "ultra" => Some("ultra"),
        _ => None,
    }
}

fn modality(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "text" => Some("text"),
        "image" => Some("image"),
        "audio" => Some("audio"),
        _ => None,
    }
}

fn normalize(
    values: Option<&Vec<String>>,
    parse: fn(&str) -> Option<&'static str>,
) -> Vec<&'static str> {
    let mut normalized = Vec::new();
    for value in values.into_iter().flatten().filter_map(|s| parse(s)) {
        if !normalized.contains(&value) {
            normalized.push(value);
        }
    }
    normalized
}

pub(super) fn level(value: &str) -> Value {
    let description = match value {
        "none" => "Use the model's default behavior without configurable reasoning",
        "minimal" => "Minimal reasoning for the fastest responses",
        "low" => "Fast responses with lighter reasoning",
        "medium" => "Balanced reasoning for most coding tasks",
        "high" => "Greater reasoning depth for coding and agent tasks",
        "xhigh" => "Extra-high reasoning depth for difficult tasks",
        "max" => "Maximum reasoning depth for complex tasks",
        _ => "Reasoning effort supported by the upstream model",
    };
    json!({"effort":value,"description":description})
}

pub(super) fn clear_reasoning(model: &mut Value, official: bool) {
    model["supported_reasoning_levels"] = json!([]);
    // MarshalJSON restores omitted fields from official Sol/Terra JSON.
    if !official {
        model
            .as_object_mut()
            .expect("model descriptor")
            .remove("default_reasoning_level");
    }
}

fn reasoning(model: &mut Value, metadata: &[&Metadata], official: bool) {
    let Some(enabled) = metadata[0].reasoning else {
        return;
    };
    for item in &metadata[1..] {
        let Some(other) = item.reasoning else {
            return;
        };
        if other != enabled {
            clear_reasoning(model, official);
            return;
        }
    }
    if !enabled {
        model["default_reasoning_level"] = json!("none");
        model["supported_reasoning_levels"] = json!([level("none")]);
        return;
    }
    let mut levels = normalize(metadata[0].supported_reasoning_levels.as_ref(), effort);
    for item in &metadata[1..] {
        let supported = normalize(item.supported_reasoning_levels.as_ref(), effort);
        levels.retain(|value| supported.contains(value));
    }
    if let Some(first) = levels.first() {
        let preferred = metadata[0]
            .default_reasoning_level
            .as_deref()
            .and_then(effort)
            .filter(|v| {
                levels.contains(v)
                    && metadata
                        .iter()
                        .all(|m| m.default_reasoning_level.as_deref().and_then(effort) == Some(v))
            });
        model["default_reasoning_level"] = json!(preferred.unwrap_or(first));
    } else {
        clear_reasoning(model, official);
    }
    model["supported_reasoning_levels"] = Value::Array(levels.into_iter().map(level).collect());
}

fn positive(value: Option<i64>) -> Option<i64> {
    value.filter(|n| *n > 0)
}

fn minimum(metadata: &[&Metadata], value: fn(&Metadata) -> Option<i64>) -> Option<i64> {
    metadata
        .iter()
        .try_fold(i64::MAX, |smallest, m| Some(smallest.min(value(m)?)))
}

fn windows(model: &mut Value, metadata: &[&Metadata]) {
    if let Some(context) = minimum(metadata, |m| positive(m.context_window)) {
        model["context_window"] = json!(context);
        model["max_context_window"] = json!(context);
    }
    if let Some(maximum) = minimum(metadata, |m| {
        positive(m.max_context_window).or_else(|| positive(m.context_window))
    }) {
        model["max_context_window"] = json!(maximum);
        if model["context_window"]
            .as_i64()
            .is_some_and(|n| n > maximum)
        {
            model["context_window"] = json!(maximum);
        }
    }
}

fn input(model: &mut Value, metadata: &[&Metadata]) {
    let mut common = normalize(metadata[0].input_modalities.as_ref(), modality);
    if common.is_empty() {
        return;
    }
    for item in &metadata[1..] {
        let values = normalize(item.input_modalities.as_ref(), modality);
        if values.is_empty() {
            return;
        }
        common.retain(|v| values.contains(v));
    }
    if common.is_empty() {
        common.push("text");
    }
    model["input_modalities"] = json!(common);
}

pub(super) fn input_types(values: Option<&Vec<String>>) -> Vec<&'static str> {
    normalize(values, modality)
}

pub(in crate::personal_keys::gateway::model_list::openai) fn api_key_disables_lite(
    target: &str,
) -> bool {
    let name = crate::accounts::model_names::catalog_name(target);
    ["gpt-6-sol", "gpt-6-luna"]
        .iter()
        .any(|base| crate::accounts::model_names::family(&name, base))
        || crate::accounts::model_names::astra(target)
        || crate::accounts::model_names::astra63(target)
        || matches!(
            target,
            "gpt-6.1-sol"
                | "gpt-6.1-terra"
                | "gpt-6.2-sol"
                | "gpt-6.2-astra"
                | "gpt-5.6-sol"
                | "gpt-5.6-terra"
                | "gpt-5.6-luna"
        )
}

fn declared(member: &Member, target: &str, field: &str, boolean: bool) -> Option<Value> {
    if member.api_key
        && field == "use_responses_lite"
        && (api_key_disables_lite(target)
            || super::gpt61_profile(&crate::accounts::model_names::catalog_name(target))
                == Some("gpt-6.1-sol"))
    {
        return Some(Value::Bool(false));
    }
    member
        .synced_models
        .get(target)
        .and_then(|m| m.codex_tool_capabilities.as_ref())
        .and_then(|m| m.get(field))
        .filter(|v| {
            v.is_null()
                || if boolean {
                    v.is_boolean()
                } else {
                    v.is_string()
                }
        })
        .cloned()
        .or_else(|| {
            (member.raw_chat && field == "supports_search_tool").then_some(Value::Bool(true))
        })
        .or_else(|| {
            if !member.openai_official
                || !(crate::accounts::model_names::astra(target)
                    || crate::accounts::model_names::astra63(target))
            {
                return None;
            }
            match field {
                "supports_search_tool" => Some(json!(true)),
                "apply_patch_tool_type" => Some(json!("freeform")),
                "comp_hash" => Some(json!("3000")),
                "tool_mode" => Some(if member.oauth {
                    json!("code_mode_only")
                } else {
                    Value::Null
                }),
                "use_responses_lite" => Some(json!(member.oauth)),
                _ => None,
            }
        })
}

fn tools(model: &mut Value, members: &[(&Member, &str)]) {
    for field in [
        "use_responses_lite",
        "supports_search_tool",
        "apply_patch_tool_type",
        "tool_mode",
        "comp_hash",
    ] {
        let boolean = matches!(field, "use_responses_lite" | "supports_search_tool");
        let mut values = members
            .iter()
            .map(|(m, target)| declared(m, target, field, boolean));
        let Some(first) = values.next() else {
            continue;
        };
        let value = if values.all(|other| other == first) {
            let Some(value) = first else {
                continue;
            };
            value
        } else if boolean {
            Value::Bool(false)
        } else {
            Value::Null
        };
        if !value.is_null() {
            model[field] = value;
        } else if !boolean {
            // Go decodes a JSON null into the zero value of a fresh string.
            model[field] = json!("");
        }
    }
}

pub(super) fn apply(model: &mut Value, id: &str, members: &[(&Member, &str)], official: bool) {
    tools(model, members);
    let Some(metadata) = members
        .iter()
        .map(|(m, target)| m.synced_models.get(*target))
        .collect::<Option<Vec<_>>>()
    else {
        return;
    };
    if metadata.is_empty() {
        return;
    }
    for (field, value) in [
        (
            "display_name",
            metadata.iter().find_map(|m| {
                m.display_name
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            }),
        ),
        (
            "description",
            metadata.iter().find_map(|m| {
                m.description
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            }),
        ),
    ] {
        if let Some(text) = value {
            model[field] = json!(text);
        }
    }
    windows(model, &metadata);
    if super::gpt61_profile(id) != Some("gpt-6.1-sol") {
        reasoning(model, &metadata, official);
        input(model, &metadata);
    }
}
