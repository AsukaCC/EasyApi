//! Check native Responses requests after the last body transformation
//! and before admission reserves funds or sends bytes to the provider.
mod codex;
use super::{Error, Result};
use crate::accounts::protection::Check;
use serde_json::{Map, Value};

const FIELDS: [&str; 14] = [
    "model",
    "input",
    "instructions",
    "reasoning",
    "tools",
    "tool_choice",
    "parallel_tool_calls",
    "text",
    "previous_response_id",
    "max_output_tokens",
    "max_completion_tokens",
    "session",
    "functions",
    "function_call",
];

pub(super) struct Snapshot {
    mode: Check,
    original: Map<String, Value>,
    codex_model: Option<String>,
}

impl Snapshot {
    pub(super) fn new(mode: Check, body: &Map<String, Value>) -> Self {
        let original = FIELDS
            .iter()
            .filter_map(|&key| body.get(key).map(|v| (key.to_owned(), v.clone())))
            .collect();
        Self {
            mode,
            original,
            codex_model: None,
        }
    }

    pub(super) fn responses(
        mode: Check,
        body: &Map<String, Value>,
        routed_model: Option<&str>,
        reasoning: Option<&Value>,
    ) -> Self {
        let mut snapshot = Self::new(mode, body);
        if let Some(model) = routed_model {
            snapshot.original.insert("model".into(), model.into());
        }
        if let Some(reasoning) = reasoning {
            snapshot
                .original
                .insert("reasoning".into(), reasoning.clone());
        }
        snapshot
    }

    pub(super) fn codex(&mut self, mapping: &std::collections::BTreeMap<String, String>) {
        let name = self
            .original
            .get("model")
            .and_then(Value::as_str)
            .unwrap_or("");
        let mapped = crate::accounts::dispatch::mapped(mapping, name).unwrap_or(name);
        self.codex_model = Some(crate::accounts::model_names::codex_model(mapped).to_owned());
    }

    pub(super) fn compare(&self, wire: &[u8]) -> Result<()> {
        compare(self.mode, &self.original, wire, self.codex_model.as_deref()).map_err(|_| {
            Error::new(
                400,
                "invalid_request_error",
                "Account protection rejected the request",
            )
        })
    }
}

fn compare(
    mode: Check,
    original: &Map<String, Value>,
    wire: &[u8],
    codex_model: Option<&str>,
) -> Result<()> {
    match (
        serde_json::from_slice::<Map<String, Value>>(wire),
        codex_model,
    ) {
        (Ok(mut outgoing), Some(model)) => {
            let mut before = original.clone();
            if let Some(path) = codex::normalize_pair(&mut before, &mut outgoing, model) {
                return mismatch(mode, &path, "inconsistent_reference");
            }
            fields(mode, &before, &outgoing)
        }
        (Ok(outgoing), None) => fields(mode, original, &outgoing),
        (Err(_), _) => {
            eprintln!("account_request_integrity_difference invalid_outgoing_json");
            match mode {
                Check::Observe => Ok(()),
                Check::Enforce => Err(Error::new(
                    400,
                    "MODE1_INVALID_JSON",
                    "模式一出站请求不是有效 JSON",
                )),
            }
        }
    }
}

pub(super) fn fields(
    mode: Check,
    original: &Map<String, Value>,
    outgoing: &Map<String, Value>,
) -> Result<()> {
    for key in FIELDS {
        if let Some(before) = original.get(key) {
            match outgoing.get(key) {
                Some(after) if before == after => continue,
                Some(after) => {
                    let (path, change) = difference(key.to_owned(), before, after, 0);
                    return mismatch(mode, &path, change);
                }
                None => return mismatch(mode, key, "removed"),
            }
        }
    }
    Ok(())
}

fn mismatch(mode: Check, path: &str, change: &str) -> Result<()> {
    eprintln!("account_request_integrity_difference field={path} change={change}");
    if matches!(mode, Check::Enforce) {
        return Err(Error::new(
            400,
            "MODE1_LOSSY_TRANSFORM",
            &format!("请求转换存在未确认的差异，字段：{path}"),
        ));
    }
    Ok(())
}

// Log only protocol keys and array offsets. Schema property names can be private.
fn difference(path: String, a: &Value, b: &Value, depth: usize) -> (String, &'static str) {
    if depth >= 12 {
        return (path, "changed");
    }
    match (a, b) {
        (Value::Array(x), Value::Array(y)) => {
            for (i, (l, r)) in x.iter().zip(y).enumerate() {
                if l != r {
                    return difference(format!("{path}[{i}]"), l, r, depth + 1);
                }
            }
            (
                format!("{path}[{}]", x.len().min(y.len())),
                if x.len() > y.len() {
                    "removed"
                } else {
                    "added"
                },
            )
        }
        (Value::Object(x), Value::Object(y)) => {
            for key in [
                "type",
                "role",
                "id",
                "call_id",
                "tool_call_id",
                "name",
                "content",
                "text",
                "output",
                "arguments",
                "input",
                "summary",
                "encrypted_content",
                "image_url",
                "file_id",
                "file_data",
                "tools",
                "parameters",
                "function",
                "effort",
                "mode",
                "format",
            ] {
                match (x.get(key), y.get(key)) {
                    (Some(l), Some(r)) if l != r => {
                        return difference(format!("{path}.{key}"), l, r, depth + 1);
                    }
                    (Some(_), None) => return (format!("{path}.{key}"), "removed"),
                    (None, Some(_)) => return (format!("{path}.{key}"), "added"),
                    _ => {}
                }
            }
            (format!("{path}.*"), "unknown_field")
        }
        _ if std::mem::discriminant(a) != std::mem::discriminant(b) => (path, "type_changed"),
        _ => (path, "changed"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn observation_and_enforcement_compare_nested_tool_semantics() {
        let input = json!({"model":"fixture","tools":[{"type":"function","name":"fixture"}],"instructions":null});
        let input = input.as_object().unwrap();
        let mut output = input.clone();
        assert!(compare(Check::Observe, input, b"[]", None).is_ok());
        assert_eq!(
            compare(Check::Enforce, input, b"[]", None).unwrap_err().1,
            "MODE1_INVALID_JSON"
        );
        output.remove("instructions");
        output.insert("store".into(), false.into());
        assert!(fields(Check::Enforce, input, &output).is_err());
        output.insert("instructions".into(), Value::Null);
        assert!(fields(Check::Enforce, input, &output).is_ok());
        output.insert("tools".into(), json!([]));
        assert!(fields(Check::Observe, input, &output).is_ok());
        let error = fields(Check::Enforce, input, &output).err().unwrap();
        assert_eq!(error.1, "MODE1_LOSSY_TRANSFORM");
        assert!(error.2.ends_with("tools[0]"));
    }
    #[test]
    fn codex_strict_mode_checks_mixed_outputs_and_known_conversions() {
        let before = json!({"input":[{"role":"system","content":"keep"},
            {"type":"function_call","tool_name":"read","call_id":"call_a"},
            {"role":"tool","tool_call_id":"call_a","content":[{"type":"text","text":"one"},{"type":"input_image","image_url":"fixture"},{"type":"input_file","file_id":"sample"}]},
            {"role":"user","content":[{"type":"input_text","text":["a","b"]}]}]});
        let mut after = json!({"instructions":"keep","input":[{"role":"developer","content":"keep"},
            {"type":"function_call","tool_name":"read","name":"read","call_id":"fc_a"},
            {"type":"function_call_output","call_id":"fc_a","output":[{"type":"input_text","text":"one"},{"type":"input_image","image_url":"fixture"},{"type":"input_file","file_id":"sample"}]},
            {"role":"user","content":[{"type":"input_text","text":"[\"a\",\"b\"]"}]}]});
        let check = |v: &Value| {
            compare(
                Check::Enforce,
                before.as_object().unwrap(),
                &serde_json::to_vec(v).unwrap(),
                Some("fixture"),
            )
        };
        assert!(check(&after).is_ok());
        after["input"].as_array_mut().unwrap().remove(0);
        assert!(check(&after).is_ok());
        after["input"][1]["output"] = "one".into();
        assert!(check(&after).unwrap_err().2.ends_with("input[1].output"));
    }

    #[test]
    fn codex_reference_collisions_and_unknown_fields_are_redacted() {
        let check = |before: Value, after: Value| {
            compare(
                Check::Enforce,
                before.as_object().unwrap(),
                &serde_json::to_vec(&after).unwrap(),
                Some("fixture"),
            )
            .unwrap_err()
            .2
        };
        for (second, actual) in [("call_a", "call_a"), ("fc_a", "fc_a")] {
            let src = json!({"input":[{"type":"function_call","call_id":"call_a"},{"type":"function_call_output","call_id":second}]});
            let dst = json!({"input":[{"type":"function_call","call_id":"fc_a"},{"type":"function_call_output","call_id":actual}]});
            assert!(check(src, dst).ends_with("input[1].call_id"));
        }
        let message = check(
            json!({"input":[{"type":"extension","private_field":"fixture"}]}),
            json!({"input":[{"type":"extension"}]}),
        );
        assert!(
            message.ends_with("input[0].*")
                && !message.contains("private_field")
                && !message.contains("fixture")
        );
    }
}
