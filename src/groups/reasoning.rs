use serde_json::{Value, json};
use std::collections::HashSet;

#[cfg(test)]
mod runtime_tests {
    use super::*;
    #[test]
    fn maps_once_before_capping_and_preserves_absent_or_unknown_efforts() {
        let mut cfg = json!({"max_reasoning_effort":"high","reasoning_effort_mappings":[
            {"from":"none","to":"low"},{"from":"none","to":"medium","model":"gpt","match_type":"prefix"},
            {"from":"none","to":"ultra","model":"GPT-mini"},{"from":"medium","to":"max"}
        ]});
        let policy = Policy::take(cfg.as_object_mut().unwrap()).unwrap();
        assert_eq!(policy.apply("none", "gpt-mini").unwrap(), "high");
        assert_eq!(policy.apply("none", "gpt-other").unwrap(), "medium");
        assert_eq!(policy.apply("none", "other").unwrap(), "low");
        assert_eq!(policy.apply("", "other").unwrap(), "");
        assert_eq!(policy.apply("custom", "other").unwrap(), "custom");
        cfg["max_reasoning_effort"] = json!("high");
        cfg["max_reasoning_effort_over_limit"] = json!("deny");
        let deny = Policy::take(cfg.as_object_mut().unwrap()).unwrap();
        assert_eq!(
            deny.apply("extra-high", "other").unwrap_err(),
            r#"reasoning effort "xhigh" exceeds this group's limit of "high""#
        );
    }
}

pub(crate) fn effort(s: &str) -> Option<&'static str> {
    match s
        .trim()
        .to_ascii_lowercase()
        .replace(['-', '_', ' '], "")
        .as_str()
    {
        "minimal" => Some("minimal"),
        "low" => Some("low"),
        "medium" => Some("medium"),
        "high" => Some("high"),
        "xhigh" | "extrahigh" => Some("xhigh"),
        "max" => Some("max"),
        "ultra" => Some("ultra"),
        _ => None,
    }
}

#[derive(Default)]
pub(crate) struct Policy {
    cap: Option<&'static str>,
    deny: bool,
    mappings: Vec<Value>,
}
impl Policy {
    pub(crate) fn take(cfg: &mut serde_json::Map<String, Value>) -> Option<Self> {
        let cap = cfg.remove("max_reasoning_effort").unwrap_or(json!(""));
        let cap = match cap.as_str()?.trim() {
            "" => None,
            raw => Some(effort(raw)?),
        };
        let action = cfg
            .remove("max_reasoning_effort_over_limit")
            .unwrap_or(json!("downgrade"));
        let deny = match action.as_str()?.trim().to_ascii_lowercase().as_str() {
            "" | "downgrade" => false,
            "deny" => true,
            _ => return None,
        };
        let raw = cfg.remove("reasoning_effort_mappings").unwrap_or(json!([]));
        Some(Self {
            cap,
            deny,
            mappings: rules(raw.as_array()?, true).ok()?,
        })
    }
    /// Recheck the ceiling on a routed model without applying client-model mappings twice.
    pub(crate) fn ceiling(&self, raw: &str, model: &str) -> Result<Option<&'static str>, String> {
        let Some(cap) = self.cap else { return Ok(None) };
        let persistent = crate::accounts::model_names::astra63(model)
            && matches!(
                raw.trim().to_ascii_lowercase().as_str(),
                "persistent" | "disabled"
            );
        let levels = ["minimal", "low", "medium", "high", "xhigh", "max", "ultra"];
        let rank = |s: &str| levels.iter().position(|v| *v == s);
        if persistent || effort(raw).and_then(rank) > rank(cap) {
            if self.deny {
                return Err(format!(
                    "reasoning effort {raw:?} exceeds this group's limit of {cap:?}"
                ));
            }
            return Ok(Some(cap));
        }
        Ok(None)
    }
    pub(crate) fn apply<'a>(&self, raw: &'a str, model: &str) -> Result<&'a str, String> {
        if self.cap.is_none() && self.mappings.is_empty() {
            return Ok(raw);
        }
        let trimmed = raw.trim();
        let source = if trimmed.eq_ignore_ascii_case("none") {
            "none"
        } else if let Some(v) = effort(trimmed) {
            v
        } else {
            return Ok(raw);
        };
        let model = model.trim().to_lowercase();
        let mut best = None;
        for rule in &self.mappings {
            if rule["from"] != source {
                continue;
            }
            let scope = rule["model"].as_str().unwrap_or("").to_lowercase();
            let strength = match rule["match_type"].as_str() {
                None => 1,
                Some("exact") if model == scope => 3,
                Some("prefix") if model.starts_with(&scope) => 2,
                Some("suffix") if model.ends_with(&scope) => 2,
                _ => continue,
            };
            let score = (strength, scope.len());
            if best.is_none_or(|(previous, _)| score > previous) {
                best = Some((
                    score,
                    rule["to"]
                        .as_str()
                        .and_then(effort)
                        .expect("normalized target"),
                ));
            }
        }
        let value = best.map_or_else(|| effort(trimmed), |(_, target)| Some(target));
        let Some(mut value) = value else {
            return Ok(raw);
        };
        let rank = |s| {
            ["minimal", "low", "medium", "high", "xhigh", "max", "ultra"]
                .iter()
                .position(|v| *v == s)
        };
        if let Some(cap) = self.cap
            && rank(value) > rank(cap)
        {
            if self.deny {
                return Err(format!(
                    "reasoning effort {value:?} exceeds this group's limit of {cap:?}"
                ));
            }
            value = cap;
        }
        Ok(if value == trimmed { raw } else { value })
    }
}
pub(super) const PLATFORM_ERROR: &str =
    "reasoning effort policy is only supported for platform \"openai\"";

pub(super) fn rules(items: &[Value], supported: bool) -> Result<Vec<Value>, String> {
    if items.len() > 64 {
        return Err("reasoning effort mappings cannot exceed 64 entries".into());
    }
    let mut seen = HashSet::new();
    let mut out = vec![];
    for (index, r) in items.iter().enumerate() {
        let line = index + 1;
        let unknown =
            || format!("reasoning effort mapping {line} contains an empty or unknown value");
        let source = r["from"].as_str().unwrap_or("").trim();
        let from = if source.eq_ignore_ascii_case("none") {
            "none"
        } else {
            effort(source).ok_or_else(unknown)?
        };
        let to = r["to"].as_str().and_then(effort).ok_or_else(unknown)?;
        if !supported {
            return Err(format!(
                "reasoning effort mapping {line} source: {PLATFORM_ERROR}"
            ));
        }
        let model = r["model"].as_str().unwrap_or("").trim();
        if model.len() > 200 {
            return Err(format!(
                "reasoning effort mapping {line} model cannot exceed 200 characters"
            ));
        }
        let mut rule = json!({"from":from,"to":to});
        let kind = if model.is_empty() {
            ""
        } else {
            match r["match_type"]
                .as_str()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase()
                .as_str()
            {
                "" | "exact" => "exact",
                "prefix" => "prefix",
                "suffix" => "suffix",
                value => {
                    return Err(format!(
                        "reasoning effort mapping {line}: invalid match_type {value:?}"
                    ));
                }
            }
        };
        if !seen.insert((from, kind, model.to_lowercase())) {
            let mut msg = format!("duplicate reasoning effort mapping source {from:?}");
            if !model.is_empty() {
                msg.push_str(&format!(" for {kind} model {:?}", model.to_lowercase()));
            }
            return Err(msg);
        }
        if !model.is_empty() {
            rule["match_type"] = json!(kind);
            rule["model"] = json!(model)
        }
        out.push(rule);
    }
    Ok(out)
}
pub(super) fn sanitize(platform: &str, cfg: &mut Value) {
    let supported = matches!(platform, "openai");
    let cap = if supported {
        cfg["max_reasoning_effort"].as_str().and_then(effort)
    } else {
        None
    };
    let deny = supported
        && cfg["max_reasoning_effort_over_limit"]
            .as_str()
            .is_some_and(|s| s.trim().eq_ignore_ascii_case("deny"));
    let mappings = if supported {
        cfg["reasoning_effort_mappings"]
            .as_array()
            .and_then(|items| rules(items, true).ok())
    } else {
        None
    };
    cfg["max_reasoning_effort"] = json!(cap.unwrap_or(""));
    cfg["max_reasoning_effort_over_limit"] = json!(if deny { "deny" } else { "downgrade" });
    cfg["reasoning_effort_mappings"] = json!(mappings.unwrap_or_default());
}
