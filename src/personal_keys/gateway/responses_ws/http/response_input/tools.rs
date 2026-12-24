use super::*;
use sha2::{Digest, Sha256};
use std::borrow::Cow;
use std::collections::{HashSet, hash_map::Entry};

#[derive(Default)]
pub(in crate::personal_keys::gateway::responses_ws) struct ToolNames {
    pub(in super::super) aliases: HashMap<String, String>,
    pub(in super::super) native_oauth_namespaces: bool,
    pub(in super::super) search: bool,
    pub(in super::super) custom: HashSet<String>,
    pub(in super::super) namespaces: HashMap<String, (String, String)>,
}
pub(super) fn children(t: &Value) -> &[Value] {
    t["tools"]
        .as_array()
        .filter(|items| !items.is_empty())
        .or_else(|| t["children"].as_array())
        .map(Vec::as_slice)
        .unwrap_or_default()
}
pub(in crate::personal_keys::gateway::responses_ws) fn client_tool(
    t: &Value,
    extended: bool,
) -> bool {
    matches!(t["type"].as_str(), Some("function" | "custom"))
        || extended && (t.is_string() || t["type"] == "tool_search")
        || extended
            && t["type"] == "namespace"
            && ["tools", "children"]
                .iter()
                .all(|key| t[*key].is_null() || t[*key].is_array())
            && children(t).iter().all(|c| c["type"] == "function")
}
pub(super) fn effective(src: &Map<String, Value>) -> impl Iterator<Item = &Value> + Clone {
    src.get("tools")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .chain(
            src.get("input")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter(|i| i["type"] == "additional_tools")
                .flat_map(|i| i["tools"].as_array().into_iter().flatten()),
        )
}
pub(super) fn flatten(namespace: &str, name: &str) -> String {
    let full = format!("{namespace}__{name}");
    if full.len() <= 64 {
        return full;
    }
    let suffix = hex::encode(&Sha256::digest(full.as_bytes())[..4]);
    let mut end = 54;
    while !full.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}__{suffix}", &full[..end])
}
pub(super) fn custom_schema() -> Value {
    json!({"type":"object","properties":{"input":{"type":"string","description":"The raw input for this tool, passed through verbatim."}},"required":["input"]})
}
pub(in super::super) fn hosted_search(src: &Map<String, Value>) -> bool {
    effective(src).any(|t| t["type"] == "tool_search" && t["execution"] != "client")
}
pub(super) fn search_proxy() -> Value {
    json!({"type":"function","function":{"name":"tool_search",
        "description":"Search and load Codex tools, plugins, connectors, and MCP namespaces for the current task.",
        "parameters":{"type":"object","properties":{"query":{"type":"string","description":"Search query for tools or connectors to load."},"limit":{"type":"integer","description":"Maximum number of tool groups to return."}},"required":["query"]}}})
}
fn function(tool: &Value) -> Value {
    let mut f = Map::new();
    for k in ["name", "description", "parameters", "strict"] {
        if let Some(v) = tool.get(k).filter(|v| !v.is_null()) {
            f.insert(k.into(), v.clone());
        }
    }
    if tool["type"] == "custom" {
        f.remove("strict");
        f.insert("parameters".into(), custom_schema());
    }
    json!({"type":"function","function":f})
}
impl ToolNames {
    pub(super) fn lower(&mut self, src: &Map<String, Value>) -> Result<Vec<Value>> {
        let static_tools: Vec<_> = effective(src)
            .map(|tool| match tool.as_str() {
                Some(name) => Cow::Owned(json!({"type":"custom","name":name})),
                None => Cow::Borrowed(tool),
            })
            .collect();
        let declared = static_tools.iter().map(Cow::as_ref);
        let discovered = if declared.clone().any(|t| t["type"] == "tool_search") {
            super::discoveries::promoted(src, declared.clone(), true)?
        } else {
            Vec::new()
        };
        let declared = declared.chain(discovered.iter());
        let top: HashSet<_> = declared
            .clone()
            .filter(|t| matches!(t["type"].as_str(), Some("function" | "custom")))
            .filter_map(|t| t["name"].as_str())
            .collect();
        let mut out = Vec::new();
        for t in declared {
            if t["type"] == "tool_search" {
                if top.contains("tool_search") {
                    return Err(invalid(
                        "built-in tool_search conflicts with a declared tool named \"tool_search\"; this upstream cannot disambiguate them, rename the tool",
                    ));
                }
                if !self.search {
                    out.push(search_proxy());
                    self.search = true;
                }
                continue;
            }
            if t["type"] != "namespace" {
                if t["type"] == "custom"
                    && let Some(name) = t["name"].as_str().filter(|n| !n.is_empty())
                {
                    self.custom.insert(name.to_owned());
                }
                out.push(function(t));
                continue;
            }
            let Some(ns) = t["name"].as_str().filter(|s| !s.is_empty()) else {
                continue;
            };
            for child in children(t) {
                let Some(name) = child["name"]
                    .as_str()
                    .filter(|n| !n.is_empty() && child["type"] == "function")
                else {
                    continue;
                };
                let flat = flatten(ns, name);
                if !self.register_child(ns, name, &flat, &top)? {
                    continue;
                }
                let mut declaration = function(child);
                declaration["function"]["name"] = flat.into();
                out.push(declaration);
            }
        }
        Ok(out)
    }

    pub(super) fn register_child(
        &mut self,
        ns: &str,
        name: &str,
        flat: &str,
        top: &HashSet<&str>,
    ) -> Result<bool> {
        if top.contains(flat) {
            return Err(invalid(&format!(
                "namespace tool {ns:?}/{name:?} flattens to {flat:?} which conflicts with a top-level tool of the same name; this upstream cannot disambiguate them, rename one of the tools"
            )));
        }
        match self.namespaces.entry(flat.to_owned()) {
            Entry::Occupied(e) if e.get().0 == ns && e.get().1 == name => return Ok(false),
            Entry::Occupied(e) => {
                let (prior_ns, prior_name) = e.get();
                return Err(invalid(&format!(
                    "namespace tools {prior_ns:?}/{prior_name:?} and {ns:?}/{name:?} both flatten to {flat:?}; this upstream cannot disambiguate them, rename one of the tools"
                )));
            }
            Entry::Vacant(e) => {
                e.insert((ns.to_owned(), name.to_owned()));
            }
        }
        Ok(true)
    }

    pub(in super::super) fn restore(&self, item: &mut Value) {
        if let Some(original) = item["name"]
            .as_str()
            .and_then(|name| self.aliases.get(name))
        {
            item["name"] = original.as_str().into();
        }
        if let Some((ns, name)) = item["name"]
            .as_str()
            .and_then(|s| self.namespaces.get(s.trim()))
        {
            item["name"] = name.as_str().into();
            item["namespace"] = ns.as_str().into();
        }
    }
}
