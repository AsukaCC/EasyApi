//! Completed client search outputs can add tool declarations to the current request.
use super::*;

#[derive(PartialEq)]
struct Identity {
    namespace: Option<String>,
    declaration: Value,
}

fn candidates(tool: &Value) -> impl Iterator<Item = (Option<&str>, &Value)> {
    let ns = (tool["type"].as_str().map(str::trim) == Some("namespace"))
        .then(|| tool["name"].as_str().unwrap_or_default().trim());
    let items = if ns.is_some() {
        tools::children(tool)
    } else {
        std::slice::from_ref(tool)
    };
    items.iter().filter_map(move |item| {
        let kind = item["type"].as_str()?.trim();
        let name = item["name"].as_str()?.trim();
        (!name.is_empty()
            && ns != Some("")
            && (kind == "function" || ns.is_none() && kind == "custom"))
            .then_some((ns, item))
    })
}

fn normalized(item: &Value, typed: bool) -> Value {
    let mut item = item.clone();
    let obj = item.as_object_mut().expect("tool declaration");
    if typed {
        // Static declarations pass through the upstream ResponsesTool DTO before comparison.
        obj.retain(|k, v| match k.as_str() {
            "name" | "description" | "type" | "from_date" | "to_date" => {
                v.as_str().is_some_and(|s| !s.is_empty())
            }
            "parameters" => true,
            "strict" | "enable_image_understanding" | "enable_video_understanding" => {
                v.is_boolean()
            }
            "tools" | "children" | "allowed_x_handles" | "excluded_x_handles" => {
                v.as_array().is_some_and(|a| !a.is_empty())
            }
            _ => false,
        });
    }
    for key in ["type", "name"] {
        item[key] = item[key].as_str().expect("named client tool").trim().into();
    }
    item
}

fn identity(ns: Option<&str>, item: &Value) -> (String, Identity) {
    let name = item["name"].as_str().expect("normalized name");
    let key = ns.map_or_else(|| name.to_owned(), |ns| tools::flatten(ns, name));
    let mut declaration = item.clone();
    if declaration["type"] == "custom" {
        declaration.as_object_mut().unwrap().remove("format");
        declaration["parameters"] = tools::custom_schema();
    }
    (
        key,
        Identity {
            namespace: ns.map(str::to_owned),
            declaration,
        },
    )
}

pub(super) fn promoted<'a>(
    src: &Map<String, Value>,
    declared: impl Iterator<Item = &'a Value>,
    typed: bool,
) -> Result<Vec<Value>> {
    let mut known: HashMap<String, Option<Identity>> = HashMap::new();
    let outputs = src
        .get("input")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|i| {
            i["type"].as_str().map(str::trim) == Some("tool_search_output")
                && i.get("status")
                    .is_none_or(|s| s.as_str().map(str::trim) == Some("completed"))
        })
        .filter_map(|i| i["tools"].as_array());
    let mut found = outputs.flatten().flat_map(candidates).peekable();
    if found.peek().is_none() {
        return Ok(Vec::new());
    }
    for (ns, item) in declared.flat_map(candidates) {
        let (key, id) = identity(ns, &normalized(item, typed));
        known
            .entry(key)
            .and_modify(|prior| {
                if prior.as_ref() != Some(&id) {
                    *prior = None
                }
            })
            .or_insert(Some(id));
    }
    let mut promoted = Vec::new();
    for (ns, item) in found {
        let declaration = normalized(item, false);
        let (key, id) = identity(ns, &declaration);
        match known.entry(key) {
            std::collections::hash_map::Entry::Occupied(e) if e.get().as_ref() == Some(&id) => {
                continue;
            }
            std::collections::hash_map::Entry::Occupied(e) => {
                return Err(invalid(&format!(
                    "discovered tool {:?} conflicts with an existing declaration; this upstream cannot safely disambiguate different names, namespaces, or schemas",
                    e.key()
                )));
            }
            std::collections::hash_map::Entry::Vacant(e) => {
                e.insert(Some(id));
            }
        }
        promoted.push(match ns {
            Some(ns) => json!({"type":"namespace","name":ns,"tools":[declaration]}),
            None => declaration,
        });
    }
    Ok(promoted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_completed_searches_extend_declared_tools() {
        let existing = json!({"type":"function","name":"read"});
        let mut src = json!({"tools":["write",{"type":"namespace","name":"file","tools":[existing]}],
            "input":[{"type":"tool_search_output","status":null,"tools":[{"type":"function","name":"absent"}]},
            {"type":"tool_search_output","status":"failed","tools":[{"type":"function","name":"failed"}]},
            {"type":"tool_search_output","tools":[{"type":"custom","name":"write","format":{"type":"text"}},
            {"type":"other","name":"ignore"},{"type":"namespace","name":"file","children":[existing,{"type":"function","name":"open"}]}]}]});
        let lower = |src: &Value| {
            ToolNames::default()
                .lower(src.as_object().unwrap())
                .ok()
                .unwrap()
                .into_iter()
                .map(|v| v["function"]["name"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(lower(&src), ["write", "file__read"]);
        src["input"]
            .as_array_mut()
            .unwrap()
            .push(json!({"type":"additional_tools","tools":[{"type":"tool_search"}]}));
        assert_eq!(
            lower(&src),
            ["write", "file__read", "tool_search", "file__open"]
        );
    }

    #[test]
    fn differing_schemas_or_namespace_paths_cannot_shadow_existing_declarations() {
        for (declared, discovered) in [
            (
                json!({"type":"function","name":"read","parameters":{"type":"integer"}}),
                json!({"type":"function","name":"read","parameters":{"type":"object"}}),
            ),
            (
                json!({"type":"namespace","name":"a__b","tools":[{"type":"function","name":"c"}]}),
                json!({"type":"namespace","name":"a","tools":[{"type":"function","name":"b__c"}]}),
            ),
        ] {
            let src = json!({"tools":[declared,{"type":"tool_search"}],"input":[{"type":"tool_search_output","tools":[discovered]}]});
            assert!(
                matches!(ToolNames::default().lower(src.as_object().unwrap()),Err(e) if e.0 == 400)
            );
        }
    }
}
