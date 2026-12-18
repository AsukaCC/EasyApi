//! Effective OpenAI effort is model-specific and is taken after wire transformations.
use crate::accounts::model_names::{catalog_name, family, gpt61_profile};
use serde_json::Value;
use std::collections::BTreeMap;

pub(in crate::personal_keys::gateway::responses_ws) fn legacy_max(model: &str) -> bool {
    let name = catalog_name(model);
    if name.starts_with("deepseek-") {
        return true;
    }
    let name = name.strip_suffix("-openai-compact").unwrap_or(&name);
    let name = name
        .rsplit_once('-')
        .filter(|(_, s)| crate::groups::normalized_effort(s).is_some() || *s == "none")
        .map_or(name, |(base, _)| base);
    let name = name
        .len()
        .checked_sub(11)
        .and_then(|n| name.split_at_checked(n))
        .filter(|(_, s)| {
            s.strip_prefix('-')
                .is_some_and(crate::accounts::model_names::valid_date)
        })
        .map_or(name, |(base, _)| base);
    matches!(
        name,
        "gpt-5"
            | "gpt-5-mini"
            | "gpt-5-nano"
            | "gpt-5-codex"
            | "codex-mini-latest"
            | "gpt-5.1"
            | "gpt-5.1-codex"
            | "gpt-5.1-codex-mini"
            | "gpt-5.2"
            | "gpt-5.2-codex"
            | "gpt-5.2-pro"
            | "gpt-5.3"
            | "gpt-5.3-codex"
            | "gpt-5.3-codex-spark"
            | "gpt-5.4"
            | "gpt-5.4-mini"
            | "gpt-5.4-nano"
            | "gpt-5.4-pro"
            | "gpt-5.4-chat-latest"
            | "gpt-5.5"
            | "gpt-5.5-pro"
    )
}

fn normalize(raw: &str, model: &str) -> Option<&'static str> {
    let value = raw.trim();
    if value.eq_ignore_ascii_case("none") {
        return (gpt61_profile(model) == Some("gpt-6.1-terra")).then_some("none");
    }
    let level = crate::groups::normalized_effort(value)?;
    match level {
        "low" | "medium" | "high" | "xhigh" => Some(level),
        "max" | "ultra" => {
            let name = catalog_name(model);
            let gpt56 = ["gpt-5.6-sol", "gpt-5.6-terra", "gpt-5.6-luna"]
                .iter()
                .any(|base| family(&name, base))
                || crate::accounts::model_names::spelling(
                    &name,
                    "gpt-5.6",
                    crate::accounts::model_names::date_spelling,
                );
            if level == "max" {
                Some(if value.eq_ignore_ascii_case("max") && !legacy_max(model) {
                    "max"
                } else {
                    "xhigh"
                })
            } else {
                (value.eq_ignore_ascii_case("ultra")
                    && (gpt56 || gpt61_profile(model) == Some("gpt-6.1-sol")))
                .then_some("ultra")
            }
        }
        _ => None,
    }
}

pub(super) fn effective(explicit: Option<&str>, models: &[&str]) -> Option<&'static str> {
    if let Some(raw) = explicit {
        return normalize(raw, models.first()?);
    }
    models.iter().find_map(|model| {
        let segment = model.trim().rsplit('/').next()?;
        let suffix = segment
            .rsplit(['-', '_', ' '])
            .find(|part| !part.is_empty())?;
        normalize(suffix, model)
    })
}

pub(super) fn http(body: &BTreeMap<&str, &Value>, models: &[&str]) -> Option<&'static str> {
    fn field(v: &Value) -> Option<&str> {
        match v {
            Value::Null => None,
            Value::String(s) if s.trim().is_empty() => None,
            Value::String(s) => Some(s.as_str()),
            _ => Some("unknown"),
        }
    }
    let explicit = body
        .get("reasoning")
        .and_then(|v| v.get("effort"))
        .and_then(field)
        .or_else(|| body.get("reasoning_effort").and_then(|v| field(v)));
    effective(explicit, models)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn explicit_effort_uses_outgoing_model_and_empty_fields_follow_transport() {
        for (model, raw, expected) in [
            ("gpt-4.1-mini", "max", Some("max")),
            ("vendor/gpt-5.5-pro-2026-04-01-high", "max", Some("xhigh")),
            ("gpt-5.5-pro-next", "max", Some("max")),
            ("gpt-6.3-astra", "max", Some("max")),
            ("deepseek-v4", "max", Some("xhigh")),
            ("gpt-5.6-luna", "max", Some("max")),
            ("gpt-6.1-terra", "none", Some("none")),
            ("gpt-6.1-sol", "none", None),
            ("gpt-6.1-sol", "ultra", Some("ultra")),
            ("gpt-6.2-sol", "ultra", None),
            ("gpt-6.1-terra", "minimal", None),
            ("gpt-5.3-codex", "x-high", Some("xhigh")),
        ] {
            assert_eq!(effective(Some(raw), &[model]), expected);
        }
        let raw = json!({"reasoning":{"effort":" "},"reasoning_effort":"low"});
        let fields = raw
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.as_str(), v))
            .collect();
        assert_eq!(http(&fields, &["gpt-4.1", "alias-high"]), Some("low"));
        assert_eq!(effective(Some(""), &["gpt-4.1", "alias-high"]), None);
        assert_eq!(effective(None, &["gpt-4.1", "alias-high"]), Some("high"));
    }
}
