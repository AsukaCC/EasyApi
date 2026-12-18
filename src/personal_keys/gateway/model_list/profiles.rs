use super::Member;
use crate::accounts::model_names::{gpt61_profile, gpt62_or_63_profile};
use serde_json::{Value, json};
use std::sync::LazyLock;
#[path = "profiles/capabilities.rs"]
mod capabilities;
pub(super) use capabilities::api_key_disables_lite;
#[path = "profiles/custom.rs"]
mod custom;
#[path = "profiles/providers.rs"]
mod providers;
const CUSTOM_DESCRIPTION: &str = "Custom model routed through Sub2API.";
#[cfg(test)]
#[path = "profiles/tests.rs"]
mod tests;

// Pinned EasySub2api 773983343 Codex descriptors. License and notices in profiles/.
macro_rules! codex_profile {
    ($file:literal) => {
        LazyLock::new(|| {
            serde_json::from_str(include_str!(concat!("profiles/", $file, ".json")))
                .expect("pinned Codex descriptor")
        })
    };
}
static SOL: LazyLock<Value> = codex_profile!("codex_gpt61_sol");
static TERRA: LazyLock<Value> = codex_profile!("codex_gpt61_terra");
static SOL62: LazyLock<Value> = codex_profile!("codex_gpt62_sol");
static ASTRA62: LazyLock<Value> = codex_profile!("codex_gpt62_astra");
static ASTRA63: LazyLock<Value> = codex_profile!("codex_gpt63_astra");

pub(in crate::personal_keys::gateway) fn codex_instructions(model: &str) -> &'static str {
    let profile = match gpt62_or_63_profile(model).or_else(|| gpt61_profile(model)) {
        Some("gpt-6.3-astra") => Some(&*ASTRA63),
        Some("gpt-6.2-astra") => Some(&*ASTRA62),
        Some("gpt-6.2-sol") => Some(&*SOL62),
        Some("gpt-6.1-sol") => Some(&*SOL),
        Some("gpt-6.1-terra") => Some(&*TERRA),
        _ => None,
    };
    if let Some(text) = profile.and_then(|p| p["model_messages"]["instructions_template"].as_str())
    {
        return text;
    }
    let lower = crate::accounts::model_names::catalog_name(model);
    if lower.contains("codex") {
        include_str!("profiles/instructions.txt")
    } else if lower.starts_with("gpt-5.6") {
        include_str!("profiles/instructions_gpt5_6.txt")
    } else if matches!(lower.as_str(), "gpt-6" | "gpt-6-astra") || lower.starts_with("gpt-6-astra-")
    {
        include_str!("profiles/instructions_gpt6_astra.txt")
    } else if lower == "gpt-6-sol" || lower.starts_with("gpt-6-sol-") {
        include_str!("profiles/instructions_gpt6_sol.txt")
    } else if lower == "gpt-6-luna" || lower.starts_with("gpt-6-luna-") {
        include_str!("profiles/instructions_gpt6_luna.txt")
    } else if lower.starts_with("gpt-5.2") {
        include_str!("profiles/instructions_gpt5_2.txt")
    } else if lower.starts_with("gpt-5.1") {
        include_str!("profiles/instructions_gpt5_1.txt")
    } else {
        include_str!("profiles/instructions_gpt5_5.txt")
    }
}

pub(super) fn metadata_model<'a>(id: &'a str, members: &'a [Member]) -> &'a str {
    let mut targets = members
        .iter()
        .filter_map(|m| m.resolve(id))
        .map(str::trim)
        .filter(|s| !s.is_empty());
    match targets.next() {
        Some(first) if targets.all(|s| s == first) => first,
        _ => id,
    }
}

pub(super) fn descriptor(id: &str, target: &str, members: &[Member]) -> Value {
    routed_descriptor(id, target, id, members, false)
}

pub(super) fn routed_descriptor(
    id: &str,
    target: &str,
    upstream: &str,
    members: &[Member],
    unresolved_conflict: bool,
) -> Value {
    let profile = gpt61_profile(target)
        .or_else(|| crate::accounts::model_names::astra63(target).then_some("gpt-6.3-astra"));
    let mut model = match profile {
        Some("gpt-6.3-astra") => ASTRA63.clone(),
        Some("gpt-6.1-sol") => SOL.clone(),
        Some("gpt-6.1-terra") => TERRA.clone(),
        _ => custom::descriptor(target),
    };
    let explicit = upstream == id
        && members
            .iter()
            .any(|m| m.mapping.get(id).is_some_and(|t| !t.trim().is_empty()));
    let mut candidates = Vec::new();
    for member in members {
        let lookup = member.resolve(upstream);
        if explicit && member.mapping.get(id).is_none_or(|t| t.trim().is_empty()) {
            continue;
        }
        if !explicit && !member.supports(upstream) {
            continue;
        }
        candidates.push((member, lookup.unwrap_or(upstream).trim()));
    }
    model["slug"] = json!(id);
    model["effective_context_window_percent"] = json!(95);
    if profile == Some("gpt-6.1-sol") {
        model["context_window"] = json!(500000);
    }
    if group_supports_image(upstream, members) {
        model["input_modalities"] = json!(["text", "image"]);
    }
    let conflict = explicit && {
        let mut targets = members
            .iter()
            .filter_map(|m| m.resolve(id))
            .map(str::trim)
            .filter(|s| !s.is_empty());
        targets
            .next()
            .is_some_and(|first| targets.any(|other| other != first))
    };
    let incomplete_conflict = conflict
        && candidates
            .iter()
            .any(|(member, lookup)| !member.synced_models.contains_key(*lookup));
    if unresolved_conflict || incomplete_conflict {
        if gpt61_profile(id) != Some("gpt-6.1-sol") {
            capabilities::clear_reasoning(&mut model, profile.is_some());
            model["input_modalities"] = json!(["text"]);
        }
    } else {
        capabilities::apply(&mut model, id, &candidates, profile.is_some());
    }
    if id != target || (!incomplete_conflict && candidates.iter().any(|(_, lookup)| *lookup != id))
    {
        model["display_name"] = json!(id);
        model["description"] = json!(CUSTOM_DESCRIPTION);
    }
    if [target, id]
        .into_iter()
        .any(crate::accounts::model_names::astra63)
    {
        for key in [
            "default_reasoning_level",
            "supported_reasoning_levels",
            "context_window",
            "max_context_window",
            "input_modalities",
            "model_messages",
            "service_tiers",
        ] {
            model[key] = ASTRA63[key].clone();
        }
        if candidates.iter().any(|(member, lookup)| {
            crate::accounts::model_names::astra63(lookup)
                && !member.oauth
                && !member.openai_official
                && !member
                    .synced_models
                    .get(*lookup)
                    .and_then(|m| m.input_modalities.as_ref())
                    .is_some_and(|types| {
                        types.iter().any(|t| t.trim().eq_ignore_ascii_case("audio"))
                    })
        }) {
            model["input_modalities"] = json!(["text", "image"]);
        }
    } else if [target, id]
        .into_iter()
        .any(|s| gpt62_or_63_profile(s).is_some() || crate::accounts::model_names::astra(s))
    {
        custom::enforce_astra_or_gpt62(&mut model);
    }
    model
}

fn group_supports_image(id: &str, members: &[Member]) -> bool {
    if members
        .first()
        .is_some_and(|m| !matches!(m.platform.as_str(), "openai" | "grok"))
    {
        return false;
    }
    let mut any = false;
    for m in members.iter().filter(|m| m.supports(id)) {
        any = true;
        let mapped_id = m.resolve(id).unwrap_or(id).trim();
        let target = m.resolve(mapped_id).unwrap_or(mapped_id).trim();
        let modalities = m
            .synced_models
            .get(target)
            .and_then(|s| s.input_modalities.as_ref());
        let normalized = capabilities::input_types(modalities);
        let capable = if !normalized.is_empty() {
            normalized.contains(&"image")
        } else if let Some(official) = m.grok_official {
            official && providers::grok_image(target)
        } else {
            let name = crate::accounts::model_names::catalog_name(target);
            (m.api_key || m.oauth)
                && (crate::accounts::model_names::gpt6_model(&name)
                    || [
                        "gpt-5",
                        "gpt-4o",
                        "gpt-4.1",
                        "gpt-4.5",
                        "gpt-4-turbo",
                        "gpt-4-vision",
                    ]
                    .iter()
                    .any(|p| name.starts_with(p)))
        };
        if !capable {
            return false;
        }
    }
    any
}
