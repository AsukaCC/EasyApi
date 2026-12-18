//! Adapt tool and structured-output schemas for the project-scoped Gemini wire format.
mod normalize;
use super::count::Failure;
use serde_json::{Map, Value};
use std::collections::BTreeMap;

type Object = Map<String, Value>;

fn strip_undefined(value: &mut Value) {
    match value {
        Value::Object(obj) => {
            obj.retain(|_, v| v.as_str() != Some("[undefined]"));
            for child in obj.values_mut() {
                strip_undefined(child);
            }
        }
        Value::Array(list) => list.iter_mut().for_each(strip_undefined),
        _ => {}
    }
}

struct Definition {
    fields: Object,
    bytes: usize,
}

fn expand(
    node: &mut Value,
    defs: &BTreeMap<String, Definition>,
    active: &mut Vec<String>,
    remaining: &mut usize,
    depth: usize,
) -> Result<(), Failure> {
    if depth > 128 {
        return Err(Failure::InvalidSchema);
    }
    match node {
        Value::Object(obj) => {
            let initial = active.len();
            while let Some(Value::String(reference)) = obj.remove("$ref") {
                let name = reference.rsplit('/').next().unwrap_or("");
                let Some(def) = defs.get(name) else { break };
                if active.len() >= 128 || active.iter().any(|seen| seen == name) {
                    return Err(Failure::InvalidSchema);
                }
                *remaining = remaining
                    .checked_sub(def.bytes)
                    .ok_or(Failure::InvalidSchema)?;
                active.push(name.into());
                for (key, value) in &def.fields {
                    obj.entry(key).or_insert_with(|| value.clone());
                }
            }
            for child in obj.values_mut() {
                expand(child, defs, active, remaining, depth + 1)?;
            }
            active.truncate(initial);
        }
        Value::Array(items) => {
            for item in items {
                expand(item, defs, active, remaining, depth + 1)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn clean(schema: &mut Value, remaining: &mut usize) -> Result<(), Failure> {
    strip_undefined(schema);
    let Some(root) = schema.as_object_mut() else {
        return Ok(());
    };
    let mut defs = BTreeMap::new();
    for key in ["$defs", "definitions"] {
        if root.get(key).is_some_and(Value::is_object)
            && let Some(Value::Object(map)) = root.remove(key)
        {
            for (name, value) in map {
                if let Value::Object(fields) = value {
                    let bytes = serde_json::to_vec(&fields)
                        .map_err(|_| Failure::InvalidSchema)?
                        .len();
                    defs.insert(name, Definition { fields, bytes });
                }
            }
        }
    }
    if !defs.is_empty() {
        expand(schema, &defs, &mut Vec::new(), remaining, 0)?;
    }
    normalize::node(schema);
    Ok(())
}

pub(crate) fn request(body: &mut Value, mut remaining: usize) -> Result<(), Failure> {
    if let Some(tools) = body.get_mut("tools").and_then(Value::as_array_mut) {
        for tool in tools {
            let key = if tool
                .get("functionDeclarations")
                .is_some_and(Value::is_array)
            {
                "functionDeclarations"
            } else {
                "function_declarations"
            };
            if let Some(funcs) = tool.get_mut(key).and_then(Value::as_array_mut) {
                for func in funcs {
                    if let Some(schema) = func.get_mut("parameters").filter(|s| s.is_object()) {
                        clean(schema, &mut remaining)?;
                    }
                }
            }
        }
    }
    for key in ["generationConfig", "generation_config"] {
        let Some(config) = body.get_mut(key).and_then(Value::as_object_mut) else {
            continue;
        };
        for alias in ["responseJsonSchema", "response_json_schema"] {
            if let Some(mut schema) = config.remove(alias)
                && schema.is_object()
                && !config.contains_key("responseSchema")
                && !config.contains_key("response_schema")
            {
                clean(&mut schema, &mut remaining)?;
                config.insert("responseSchema".into(), schema);
            }
        }
    }
    Ok(())
}
