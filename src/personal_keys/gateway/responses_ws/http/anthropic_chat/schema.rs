//! Messages accepts object roots. Retain branch properties and only the required
//! names implied by the original allOf/anyOf/oneOf expression.
use super::*;

fn required(schema: &Map<String, Value>) -> Vec<String> {
    schema
        .get("required")
        .cloned()
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
}
fn extend(into: &mut Vec<String>, names: Vec<String>) {
    for name in names {
        if !into.contains(&name) {
            into.push(name);
        }
    }
}
fn intersect(lists: Vec<Vec<String>>) -> Vec<String> {
    let mut lists = lists.into_iter();
    let mut result = lists.next().unwrap_or_default();
    for list in lists {
        result.retain(|n| list.contains(n));
    }
    result
}

fn flatten(schema: &mut Map<String, Value>) {
    let keys = ["oneOf", "anyOf", "allOf"];
    if !keys.iter().any(|k| schema.contains_key(*k)) {
        return;
    }
    let mut properties = schema
        .get("properties")
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    let root_required = required(schema);
    let mut alternatives = Vec::new();
    let mut all_of = Vec::new();
    for key in keys {
        let Some(Value::Array(branches)) = schema.remove(key) else {
            continue;
        };
        if branches.is_empty() {
            continue;
        }
        let mut branch_names = Vec::with_capacity(branches.len());
        for branch in branches {
            let Value::Object(mut fields) = branch else {
                branch_names.push(Vec::new());
                continue;
            };
            flatten(&mut fields);
            branch_names.push(required(&fields));
            if fields.get("type").is_some_and(|v| v != "object") {
                continue;
            }
            if let Some(Value::Object(props)) = fields.remove("properties") {
                for (name, prop) in props {
                    if let Some(previous) = properties.get_mut(&name) {
                        if *previous != prop {
                            *previous = json!({"anyOf":[previous.take(),prop]});
                        }
                    } else {
                        properties.insert(name, prop);
                    }
                }
            }
        }
        if key == "allOf" {
            for fields in branch_names {
                extend(&mut all_of, fields);
            }
        } else {
            alternatives.push(intersect(branch_names));
        }
    }
    let mut names = intersect(alternatives);
    extend(&mut names, all_of);
    extend(&mut names, root_required);
    if !properties.is_empty() {
        schema.insert("properties".into(), properties.into());
    }
    if !names.is_empty() {
        schema.insert("required".into(), json!(names));
    }
}

pub(super) fn input(value: &Value) -> Value {
    let mut schema = value.as_object().cloned().unwrap_or_default();
    flatten(&mut schema);
    if schema
        .get("type")
        .is_some_and(|v| !v.is_null() && v != "object")
    {
        schema.clear();
    }
    schema.insert("type".into(), "object".into());
    schema.entry("properties").or_insert_with(|| json!({}));
    schema.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn required_names_and_distinct_property_shapes_survive_flattening() {
        let s = input(&json!({"required":["root"],"anyOf":[
            {"properties":{"name":{"type":"string"},"a":{}},"required":["name","a"]},
            {"properties":{"name":{"type":"number"},"b":{}},"required":["name","b"]}],
            "allOf":[{"properties":{"c":{}},"required":["c"]}]}));
        assert_eq!(s["required"], json!(["name", "c", "root"]));
        assert_eq!(
            s["properties"]["name"],
            json!({"anyOf":[{"type":"string"},{"type":"number"}]})
        );
        assert_eq!(s["properties"].as_object().unwrap().len(), 4);
    }
}
