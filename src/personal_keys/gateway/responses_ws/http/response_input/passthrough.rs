//! The OpenAI API key passthrough adapter operates on raw Responses declarations.
//! In particular, namespace-only requests keep their native wire representation.
use super::*;
use std::collections::HashSet;

fn field<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default().trim()
}

fn mentions_client_tool(v: &Value) -> bool {
    match v {
        Value::Object(o) => {
            matches!(
                field(v, "type"),
                "custom"
                    | "custom_tool_call"
                    | "custom_tool_call_output"
                    | "tool_search"
                    | "tool_search_call"
                    | "tool_search_output"
            ) || o.values().any(mentions_client_tool)
        }
        Value::Array(a) => a.iter().any(mentions_client_tool),
        _ => false,
    }
}

pub(in super::super) fn needs_adaptation(src: &Map<String, Value>) -> bool {
    src.get("tools")
        .and_then(Value::as_array)
        .is_some_and(|a| !a.is_empty())
        && src.values().any(mentions_client_tool)
}

fn raw_arguments(v: &Value) -> String {
    v.as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| v.to_string())
}

fn rewrite_id(item: &mut Value, want: &str, remove_unknown: bool) {
    let id = field(item, "id");
    if id.is_empty() || id.starts_with(want) {
        return;
    }
    if let Some(suffix) = ["fc_", "ctc_", "tsc_"]
        .iter()
        .find_map(|p| id.strip_prefix(p))
    {
        item["id"] = format!("{want}{suffix}").into();
    } else if remove_unknown {
        item.as_object_mut().unwrap().remove("id");
    }
}

fn visit(v: &mut Value, mut apply: impl FnMut(&mut Value) -> bool) -> bool {
    fn walk(v: &mut Value, apply: &mut impl FnMut(&mut Value) -> bool) -> bool {
        let mut changed = false;
        if v.is_object() {
            changed = apply(v);
        }
        match v {
            Value::Object(o) => {
                for child in o.values_mut() {
                    changed |= walk(child, apply)
                }
            }
            Value::Array(a) => {
                for child in a {
                    changed |= walk(child, apply)
                }
            }
            _ => (),
        }
        changed
    }
    walk(v, &mut apply)
}

impl ToolNames {
    pub(in crate::personal_keys::gateway::responses_ws) fn active(&self) -> bool {
        !self.aliases.is_empty()
            || self.search
            || !self.custom.is_empty()
            || !self.namespaces.is_empty()
    }
    // Native OAuth upstreams accept custom tools. Only lower namespace functions,
    // leaving the service-owned image_gen namespace and other declarations intact.
    pub(in super::super) fn lower_oauth_namespaces(
        &mut self,
        fields: &mut Map<String, Value>,
    ) -> Result<()> {
        let Some(declared) = fields.get("tools").and_then(Value::as_array) else {
            return Ok(());
        };
        let top = declared
            .iter()
            .filter(|t| matches!(field(t, "type"), "function" | "custom"))
            .map(|t| field(t, "name"))
            .collect::<HashSet<_>>();
        let mut flattened = Vec::new();
        for tool in declared {
            let namespace = field(tool, "name");
            if field(tool, "type") != "namespace" || namespace == "image_gen" {
                flattened.push(tool.clone());
                continue;
            }
            if namespace.is_empty() {
                continue;
            }
            for child in tools::children(tool) {
                let name = field(child, "name");
                if name.is_empty() || field(child, "type") != "function" {
                    continue;
                }
                let flat = tools::flatten(namespace, name);
                if self.register_child(namespace, name, &flat, &top)? {
                    let mut child = child.clone();
                    child["name"] = flat.into();
                    flattened.push(child);
                }
            }
        }
        if self.namespaces.is_empty() {
            return Ok(());
        }
        self.native_oauth_namespaces = true;
        fields.insert("tools".into(), flattened.into());
        if let Some(input) = fields.get_mut("input") {
            visit(input, |item| {
                if field(item, "type") == "function_call" {
                    self.qualify(item);
                }
                false
            });
        }
        if let Some(choice) = fields.get_mut("tool_choice") {
            if field(choice, "type") == "namespace" && field(choice, "name") != "image_gen" {
                *choice = "auto".into();
            } else {
                self.qualify(choice);
            }
        }
        Ok(())
    }

    pub(in crate::personal_keys::gateway::responses_ws) fn lower_declarations(
        &mut self,
        fields: &mut Map<String, Value>,
    ) -> Result<()> {
        let Some(declared) = fields
            .get("tools")
            .and_then(Value::as_array)
            .filter(|a| !a.is_empty())
        else {
            return Ok(());
        };
        let found = if declared.iter().any(|t| field(t, "type") == "tool_search") {
            super::discoveries::promoted(fields, declared.iter(), false)?
        } else {
            Vec::new()
        };
        let declared = declared.iter().chain(&found);
        let names = |kind: &str| {
            declared
                .clone()
                .filter(|t| field(t, "type") == kind)
                .map(|t| field(t, "name"))
                .filter(|n| !n.is_empty())
                .collect::<HashSet<_>>()
        };
        let functions = names("function");
        let custom = names("custom");
        if let Some(name) = custom.intersection(&functions).next() {
            return Err(invalid(&format!(
                "custom tool {name:?} conflicts with a function tool of the same name; this upstream cannot disambiguate them, rename one of the tools"
            )));
        }
        let top = functions.union(&custom).copied().collect::<HashSet<_>>();
        let flatten_namespaces = declared.clone().any(|t| {
            field(t, "type") == "namespace"
                && !field(t, "name").is_empty()
                && tools::children(t)
                    .iter()
                    .any(|c| field(c, "type") == "function" && !field(c, "name").is_empty())
        });
        let mut lowered = Vec::new();
        for tool in declared {
            let name = field(tool, "name");
            match field(tool, "type") {
                "tool_search" => {
                    if top.contains("tool_search") {
                        return Err(invalid(
                            r#"built-in tool_search conflicts with a declared tool named "tool_search"; this upstream cannot disambiguate them, rename the tool"#,
                        ));
                    }
                    if !self.search {
                        let mut f = tools::search_proxy()["function"].take();
                        f["type"] = "function".into();
                        lowered.push(f);
                        self.search = true;
                    }
                }
                "custom" if !name.is_empty() => {
                    self.custom.insert(name.into());
                    let mut f = tool.clone();
                    f["type"] = "function".into();
                    f["parameters"] = tools::custom_schema();
                    f.as_object_mut().unwrap().remove("format");
                    lowered.push(f);
                }
                "namespace" if flatten_namespaces => {
                    for child in tools::children(tool) {
                        let sub = field(child, "name");
                        if name.is_empty() || field(child, "type") != "function" || sub.is_empty() {
                            continue;
                        }
                        let flat = tools::flatten(name, sub);
                        if self.register_child(name, sub, &flat, &top)? {
                            let mut f = child.clone();
                            f["name"] = flat.into();
                            lowered.push(f);
                        }
                    }
                }
                _ => lowered.push(tool.clone()),
            }
        }
        fields.insert("tools".into(), lowered.into());
        if let Some(input) = fields.get_mut("input") {
            visit(input, |v| self.lower_item(v));
        }
        if let Some(choice) = fields.get_mut("tool_choice") {
            match field(choice, "type") {
                "custom" if self.custom.contains(field(choice, "name")) => {
                    choice["type"] = "function".into()
                }
                "tool_search" if self.search => {
                    *choice = json!({"type":"function","name":"tool_search"})
                }
                "namespace" if !self.namespaces.is_empty() => *choice = "auto".into(),
                "function" => self.qualify(choice),
                _ => (),
            }
        }
        Ok(())
    }

    fn lower_item(&self, item: &mut Value) -> bool {
        match field(item, "type") {
            "function_call" => {
                self.qualify(item);
                return false;
            }
            "custom_tool_call" if self.custom.contains(field(item, "name")) => {
                item["type"] = "function_call".into();
                item["arguments"] = json!({"input":item["input"].as_str().unwrap_or_default()})
                    .to_string()
                    .into();
                item.as_object_mut().unwrap().remove("input");
            }
            "tool_search_call" if self.search => {
                item["type"] = "function_call".into();
                item["name"] = "tool_search".into();
                item["arguments"] = raw_arguments(&item["arguments"]).into();
                item.as_object_mut().unwrap().remove("execution");
            }
            kind if kind == "custom_tool_call_output"
                || kind == "tool_search_output" && self.search =>
            {
                item["type"] = "function_call_output".into();
                if let Some(out) = item.get_mut("output").filter(|v| !v.is_string()) {
                    *out = if out.is_null() {
                        String::new()
                    } else {
                        out.to_string()
                    }
                    .into();
                }
            }
            _ => return false,
        }
        rewrite_id(item, "fc_", true);
        true
    }

    // The xAI native-search counter uses restored names/ids for JSON and live SSE.
    // Tool arguments, deltas and user content are not billing fields.
    pub(in crate::personal_keys::gateway::responses_ws) fn search_item(
        &self,
        item: &Value,
    ) -> Option<Value> {
        if !self.active() || item["type"] != "function_call" {
            return None;
        }
        let mut fields: Map<String, Value> = ["type", "name", "id", "call_id"]
            .into_iter()
            .filter_map(|k| item.get(k).map(|v| (k.into(), v.clone())))
            .collect();
        if let Some(nested) = item.get("item") {
            let ids: Map<String, Value> = ["id", "call_id"]
                .into_iter()
                .filter_map(|k| nested.get(k).map(|v| (k.into(), v.clone())))
                .collect();
            fields.insert("item".into(), Value::Object(ids));
        }
        let mut projected = Value::Object(fields);
        self.restore_payload(&mut projected).then_some(projected)
    }

    pub(in super::super) fn restore_payload(&self, v: &mut Value) -> bool {
        self.active()
            && visit(v, |item| {
                if field(item, "type") == "custom_tool_call"
                    && self.aliases.contains_key(field(item, "name"))
                {
                    self.restore(item);
                    return true;
                }
                if field(item, "type") != "function_call" {
                    return false;
                }
                let name = field(item, "name");
                if self.custom.contains(name) {
                    item["type"] = "custom_tool_call".into();
                    rewrite_id(item, "ctc_", false);
                    item["input"] = custom_input(&raw_arguments(&item["arguments"])).into();
                    let obj = item.as_object_mut().unwrap();
                    obj.remove("arguments");
                    obj.remove("namespace");
                } else if self.search && name == "tool_search" {
                    item["type"] = "tool_search_call".into();
                    rewrite_id(item, "tsc_", false);
                    item["execution"] = "client".into();
                    item["arguments"] = search_arguments(&raw_arguments(&item["arguments"]));
                    let obj = item.as_object_mut().unwrap();
                    obj.remove("name");
                    obj.remove("namespace");
                } else if self.aliases.contains_key(name) || self.namespaces.contains_key(name) {
                    self.restore(item);
                } else {
                    return false;
                }
                true
            })
    }
}

#[cfg(test)]
mod alias_tests {
    use super::*;
    #[test]
    fn restore_names_in_terminal_and_incremental_tool_payloads() {
        let mut names = ToolNames::default();
        names.aliases.insert("file_read".into(), "file/read".into());
        let mut event = serde_json::json!({"type":"response.output_item.added",
            "item":{"type":"custom_tool_call","name":"file_read","input":"file_read"}});
        assert!(names.restore_payload(&mut event));
        assert_eq!(event["item"]["name"], "file/read");
        assert_eq!(event["item"]["input"], "file_read");
        let mut reply = serde_json::json!({"output":[
            {"type":"function_call","name":"file_read","arguments":"{}"}]});
        assert!(names.restore_payload(&mut reply));
        assert_eq!(reply["output"][0]["name"], "file/read");
    }
}
