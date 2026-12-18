// Tool metadata is generated from EasySub2api 385a740, backend/internal/managementmcp/catalog.go.
// Copyright (c) 2026 JiangCheng. Licensed under the repository MIT license.
use super::Principal;
use bigdecimal::BigDecimal;
use regex::Regex;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{str::FromStr, sync::LazyLock};

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(super) struct Tool {
    pub name: String,
    description: String,
    pub method: String,
    pub path: String,
    pub admin: bool,
    pub read_only: bool,
    destructive: bool,
    pub reveal_created_key: bool,
    input_schema: Value,
}
pub(super) static TOOLS: LazyLock<Vec<Tool>> = LazyLock::new(|| {
    let mut tools: Vec<Tool> =
        serde_json::from_str(include_str!("catalog.json")).expect("fixed MCP tool catalog");
    tools.sort_by(|a, b| a.name.cmp(&b.name));
    tools
});
impl Tool {
    pub fn allowed(&self, p: &Principal) -> bool {
        (!self.admin || p.scope == "admin" && p.role == "admin") && (!p.read_only || self.read_only)
    }
    pub fn public(&self) -> Value {
        json!({"name":self.name,"description":self.description,"inputSchema":self.input_schema,"annotations":{
            "readOnlyHint":self.read_only,"destructiveHint":self.destructive,"openWorldHint":false}})
    }
    pub fn accepts(&self, args: &Value) -> bool {
        valid(&self.input_schema, args)
    }
}

fn valid(schema: &Value, value: &Value) -> bool {
    if let Some(choices) = schema["enum"].as_array()
        && !choices.contains(value)
    {
        return false;
    }
    let limit = |key: &str, fallback: u64| schema[key].as_u64().unwrap_or(fallback);
    match schema["type"].as_str() {
        Some("object") => {
            let Some(fields) = value.as_object() else {
                return false;
            };
            fields.len() as u64 >= limit("minProperties", 0)
                && schema["required"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .all(|k| k.as_str().is_some_and(|k| fields.contains_key(k)))
                && fields
                    .iter()
                    .all(|(k, v)| schema["properties"].get(k).is_some_and(|s| valid(s, v)))
        }
        Some("array") => {
            let Some(items) = value.as_array() else {
                return false;
            };
            items.len() as u64 <= limit("maxItems", u64::MAX)
                && items.iter().all(|v| valid(&schema["items"], v))
                && (schema["uniqueItems"] != true
                    || items
                        .iter()
                        .enumerate()
                        .all(|(i, v)| !items[..i].contains(v)))
        }
        Some("string") => {
            let Some(raw) = value.as_str() else {
                return false;
            };
            let len = raw.chars().count() as u64;
            len >= limit("minLength", 0)
                && len <= limit("maxLength", u64::MAX)
                && (schema["format"] != "uuid" || uuid::Uuid::parse_str(raw).is_ok())
                && schema["pattern"]
                    .as_str()
                    .is_none_or(|p| Regex::new(p).expect("fixed catalog pattern").is_match(raw))
        }
        Some(kind @ ("number" | "integer")) => {
            let Some(n) = value.as_number() else {
                return false;
            };
            let raw = n.to_string();
            // Denormalized exponents can otherwise allocate an unbounded power of ten.
            if raw.len() > 1024 || !n.as_f64().is_some_and(f64::is_finite) {
                return false;
            }
            let Ok(number) = BigDecimal::from_str(&raw) else {
                return false;
            };
            let bound = |key: &str| {
                schema[key]
                    .as_number()
                    .and_then(|v| BigDecimal::from_str(&v.to_string()).ok())
            };
            // Bound the numeric representation to what the upstream SDK accepts as float64.
            number.fractional_digit_count().unsigned_abs() <= 2048
                && (kind != "integer" || number.is_integer())
                && bound("minimum").is_none_or(|v| number >= v)
                && bound("exclusiveMinimum").is_none_or(|v| number > v)
                && bound("maximum").is_none_or(|v| number <= v)
        }
        Some("boolean") => value.is_boolean(),
        _ => false,
    }
}
