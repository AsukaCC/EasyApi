use super::capabilities::level;
use crate::accounts::model_names::{
    catalog_name, date_spelling, effort, family, gpt6_model, supports_verbosity,
};
use serde_json::{Value, json};

/// Defaults from newConfiguredCodexModelDescriptor at EasySub2api 385a740.
pub(super) fn descriptor(target: &str) -> Value {
    let template = super::codex_instructions(target);
    static BASE: std::sync::LazyLock<Value> = std::sync::LazyLock::new(|| {
        serde_json::from_str(include_str!("custom.json")).expect("configured Codex descriptor")
    });
    let mut model = BASE.clone();
    model["slug"] = json!(target);
    model["display_name"] = json!(target);
    model["model_messages"]["instructions_template"] = json!(template);
    let name = catalog_name(target);
    if name.starts_with("gpt-") && !name.starts_with("gpt-image") {
        apply_gpt(&mut model, target, &name);
    }
    model
}

fn apply_gpt(model: &mut Value, target: &str, name: &str) {
    if let Some(row) = crate::accounts::default_model_rows("openai")
        .iter()
        .find(|r| r["id"] == name)
    {
        model["display_name"] = row["display_name"].clone();
    }
    model["description"] = json!("OpenAI GPT coding model routed through EasySub2api.");
    model["supports_parallel_tool_calls"] = json!(true);
    if supports_verbosity(target) {
        model["support_verbosity"] = json!(true);
        model["default_verbosity"] = json!("low");
    }

    let version_suffix = name
        .strip_prefix("gpt-5.6-")
        .is_some_and(|s| s == "max" || effort(s) || date_spelling(s));
    let gpt56 = version_suffix
        || name == "gpt-5.6"
        || ["gpt-5.6-sol", "gpt-5.6-terra", "gpt-5.6-luna"]
            .iter()
            .any(|base| family(name, base));
    let gpt6 = gpt6_model(target);
    let priority = family(name, "gpt-5.6") || gpt6_model(name);
    let ultrafast = name.contains("gpt-5.6-sol")
        || name == "gpt-5.6"
        || version_suffix
        || crate::accounts::model_names::astra(target)
        || super::gpt62_or_63_profile(target).is_some()
        || super::gpt61_profile(target) == Some("gpt-6.1-sol");
    model["service_tiers"] = tiers(priority, ultrafast);
    if !name.starts_with("gpt-5") && !gpt6_model(name) {
        return;
    }
    // getNormalizedCodexModel uses a narrower lookup key for defaults than for service tiers.
    let lookup = target
        .rsplit('/')
        .next()
        .unwrap_or(target)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
        .to_ascii_lowercase();
    model["default_reasoning_level"] = json!(if lookup == "gpt-5.6-sol" {
        "low"
    } else {
        "medium"
    });
    model["default_reasoning_summary"] = json!("none");
    model["truncation_policy"]["mode"] = json!("tokens");
    let mut efforts = vec!["low", "medium", "high", "xhigh"];
    if family(name, "gpt-6-sol") || family(name, "gpt-6-luna") {
        efforts.insert(0, "none");
        efforts.push("max");
    } else if gpt56
        || crate::accounts::model_names::astra(target)
        || super::gpt62_or_63_profile(target).is_some()
    {
        efforts.push("max");
    }
    if matches!(lookup.as_str(), "gpt-5.6-sol" | "gpt-5.6-terra") {
        efforts.push("ultra");
    }
    model["supported_reasoning_levels"] = Value::Array(efforts.into_iter().map(level).collect());
    if gpt56 {
        model["max_context_window"] = json!(872000);
    }
    if gpt6 {
        model["context_window"] = json!(1050000);
        model["max_context_window"] = json!(1050000);
        model["input_modalities"] = json!(["text", "image"]);
    }
}

pub(super) fn enforce_astra_or_gpt62(model: &mut Value) {
    model["context_window"] = json!(1050000);
    model["max_context_window"] = json!(1050000);
    model["default_reasoning_level"] = json!("medium");
    model["supported_reasoning_levels"] =
        json!(["low", "medium", "high", "xhigh", "max"].map(level));
    model["input_modalities"] = json!(["text", "image"]);
    model["service_tiers"] = tiers(true, true);
}

fn tiers(priority: bool, ultrafast: bool) -> Value {
    let mut tiers = Vec::new();
    if priority {
        tiers.push(json!({"id":"priority","name":"Fast","description":"Priority processing for lower latency."}));
    }
    if ultrafast {
        tiers.push(json!({"id":"ultrafast","name":"Ultrafast","description":"Ultra-low latency processing."}));
    }
    Value::Array(tiers)
}
