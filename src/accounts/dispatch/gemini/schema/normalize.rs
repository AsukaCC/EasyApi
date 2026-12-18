use super::Object;
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn score(schema: &Value) -> usize {
    let ty = schema.get("type").and_then(Value::as_str);
    if schema.get("properties").is_some() || ty == Some("object") {
        3
    } else if schema.get("items").is_some() || ty == Some("array") {
        2
    } else {
        usize::from(
            schema.get("enum").is_some()
                || schema.get("const").is_some()
                || ty.is_some_and(|t| !t.is_empty() && t != "null"),
        )
    }
}

fn best(branches: Vec<Value>) -> Option<Value> {
    // Prefer the first branch when more than one has the same shape.
    branches.into_iter().rev().max_by_key(score)
}

fn merge(target: &mut Object, mut branch: Object, replace_properties: bool) {
    if let Some(Value::Object(properties)) = branch.remove("properties") {
        let dest = target.entry("properties").or_insert_with(|| json!({}));
        if !dest.is_object() {
            *dest = json!({});
        }
        if let Some(dest) = dest.as_object_mut() {
            for (name, prop) in properties {
                if replace_properties {
                    dest.insert(name, prop);
                } else {
                    dest.entry(name).or_insert(prop);
                }
            }
        }
    }
    if let Some(Value::Array(required)) = branch.remove("required") {
        let dest = target.entry("required").or_insert_with(|| json!([]));
        if !dest.is_array() {
            *dest = json!([]);
        }
        if let Some(dest) = dest.as_array_mut() {
            let mut seen: BTreeSet<String> = dest
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect();
            dest.extend(
                required
                    .into_iter()
                    .filter(|r| r.as_str().is_some_and(|s| seen.insert(s.to_owned()))),
            );
        }
    }
    for (key, val) in branch {
        target.entry(key).or_insert(val);
    }
}

fn composites(obj: &mut Object) {
    if obj.get("allOf").is_some_and(Value::is_array)
        && let Some(Value::Array(parts)) = obj.remove("allOf")
    {
        let mut combined = Object::new();
        for part in parts {
            if let Value::Object(mut fields) = part {
                fields.remove("allOf");
                merge(&mut combined, fields, true);
            }
        }
        merge(obj, combined, false);
    }
    if let Some(Value::Array(parts)) = obj.remove("prefixItems")
        && !parts.is_empty()
        && obj
            .get("items")
            .is_none_or(|v| v.is_null() || v.is_boolean())
    {
        obj.insert(
            "items".into(),
            best(parts)
                .filter(|v| !v.is_null())
                .unwrap_or_else(|| json!({"type":"string"})),
        );
    }
    if obj.get("items").is_some_and(Value::is_array)
        && let Some(Value::Array(parts)) = obj.remove("items")
    {
        obj.insert("items".into(), best(parts).unwrap_or(Value::Null));
    }
    if matches!(
        obj.get("type").and_then(Value::as_str),
        None | Some("" | "object")
    ) {
        let key = if obj.get("anyOf").is_some_and(Value::is_array) {
            "anyOf"
        } else {
            "oneOf"
        };
        let clean_branches = !obj.contains_key("properties") && !obj.contains_key("items");
        if let Some(parts) = obj.get_mut(key).and_then(Value::as_array_mut)
            && clean_branches
        {
            parts.iter_mut().for_each(node);
        }
        if let Some(Value::Array(parts)) = obj.get_mut(key)
            && let Some(Value::Object(branch)) = best(std::mem::take(parts))
        {
            obj.remove("anyOf");
            obj.remove("oneOf");
            merge(obj, branch, false);
        }
    }
}

// The baseline formats schema hints using Go's %v, including nested maps and arrays.
fn display(value: &Value) -> String {
    match value {
        Value::Null => "<nil>".into(),
        Value::String(s) => s.clone(),
        Value::Array(a) => format!("[{}]", a.iter().map(display).collect::<Vec<_>>().join(" ")),
        Value::Object(o) => format!(
            "map[{}]",
            o.iter()
                .map(|(k, v)| format!("{k}:{}", display(v)))
                .collect::<Vec<_>>()
                .join(" ")
        ),
        other => other.to_string(),
    }
}

fn constraints(obj: &mut Object) {
    let fields = [
        ("minLength", "minLen"),
        ("maxLength", "maxLen"),
        ("pattern", "pattern"),
        ("minimum", "min"),
        ("maximum", "max"),
        ("multipleOf", "multipleOf"),
        ("exclusiveMinimum", "exclMin"),
        ("exclusiveMaximum", "exclMax"),
        ("minItems", "minItems"),
        ("maxItems", "maxItems"),
        ("propertyNames", "propertyNames"),
        ("format", "format"),
    ];
    let hints: Vec<_> = fields
        .into_iter()
        .filter_map(|(key, label)| {
            Some(format!(
                "{label}: {}",
                display(obj.get(key).filter(|v| !v.is_null())?)
            ))
        })
        .collect();
    if !hints.is_empty() {
        let suffix = format!(" [Constraint: {}]", hints.join(", "));
        let desc = obj.get("description").and_then(Value::as_str).unwrap_or("");
        if !desc.contains(&suffix) {
            obj.insert("description".into(), format!("{desc}{suffix}").into());
        }
    }
}

fn scalar(value: &Value) -> &'static str {
    match value {
        Value::Number(_) => "number",
        Value::Bool(_) => "boolean",
        _ => "string",
    }
}

pub(super) fn node(value: &mut Value) {
    let Some(obj) = value.as_object_mut() else {
        return;
    };
    composites(obj);
    if let Some(props) = obj.get_mut("properties").and_then(Value::as_object_mut) {
        props.values_mut().for_each(node);
    }
    if let Some(items) = obj.get_mut("items") {
        node(items);
    }
    if !obj.contains_key("properties") && !obj.contains_key("items") {
        for field in obj.values_mut() {
            match field {
                Value::Array(arr) => arr.iter_mut().for_each(node),
                other => node(other),
            }
        }
    }
    if ![
        "type",
        "properties",
        "items",
        "enum",
        "const",
        "anyOf",
        "oneOf",
        "allOf",
    ]
    .iter()
    .any(|key| obj.contains_key(*key))
    {
        return;
    }
    constraints(obj);
    if let Some(constant) = obj.remove("const") {
        obj.entry("type")
            .or_insert_with(|| scalar(&constant).into());
        obj.entry("enum")
            .or_insert_with(|| Value::Array(vec![constant]));
    }
    obj.retain(|k, _| {
        matches!(
            k.as_str(),
            "type" | "description" | "properties" | "required" | "items" | "enum" | "title"
        )
    });
    let mut nullable = false;
    let ty = match obj.remove("type") {
        Some(Value::String(s)) if s.eq_ignore_ascii_case("null") => {
            nullable = true;
            "string".into()
        }
        Some(Value::String(s)) => s.to_lowercase(),
        Some(Value::Array(types)) => {
            let mut selected = None;
            for s in types.iter().filter_map(Value::as_str) {
                if s.eq_ignore_ascii_case("null") {
                    nullable = true;
                } else if selected.is_none() && !s.is_empty() {
                    selected = Some(s.to_lowercase());
                }
            }
            selected.unwrap_or_else(|| "string".into())
        }
        Some(_) => String::new(),
        None if obj.contains_key("properties") => "object".into(),
        None if obj.contains_key("items") => "array".into(),
        None if obj.contains_key("enum") => {
            obj["enum"].get(0).map(scalar).unwrap_or("string").into()
        }
        None => "object".into(),
    };
    if ty == "object"
        && obj
            .get("properties")
            .and_then(Value::as_object)
            .is_none_or(Object::is_empty)
    {
        obj.insert(
            "properties".into(),
            json!({"reason":{"type":"string","description":"Reason for calling this tool"}}),
        );
        obj.insert("required".into(), json!(["reason"]));
    }
    if ty == "array" {
        if obj
            .get("items")
            .and_then(Value::as_object)
            .is_none_or(Object::is_empty)
        {
            obj.insert("items".into(), json!({"type":"string"}));
        }
    } else {
        obj.remove("items");
    }
    obj.insert("type".into(), ty.into());
    if let Some(props) = obj.get("properties").and_then(Value::as_object)
        && let Some(required) = obj.get("required").and_then(Value::as_array)
    {
        let valid: Vec<_> = required
            .iter()
            .filter(|r| r.as_str().is_some_and(|s| props.contains_key(s)))
            .cloned()
            .collect();
        if valid.is_empty() {
            obj.remove("required");
        } else {
            obj.insert("required".into(), Value::Array(valid));
        }
    }
    if nullable {
        let desc = obj.get("description").and_then(Value::as_str).unwrap_or("");
        if !desc.contains("nullable") {
            let space = if desc.is_empty() { "" } else { " " };
            obj.insert(
                "description".into(),
                format!("{desc}{space}(nullable)").into(),
            );
        }
    }
    if let Some(values) = obj.get_mut("enum").and_then(Value::as_array_mut) {
        let mut converted = false;
        for item in values.iter_mut().filter(|v| !v.is_string()) {
            *item = if item.is_null() {
                "null".into()
            } else {
                display(item).into()
            };
            converted = true;
        }
        if converted {
            obj.insert("type".into(), "string".into());
        }
    }
}
