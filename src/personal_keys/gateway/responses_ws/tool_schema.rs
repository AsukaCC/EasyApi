//! Capture repairs from the original JSON before selecting an account. Each
//! attempt applies only the repairs its provider requires.
use super::raw_fields::Fields;
use serde_json::{Map, Value, value::RawValue};

type Object = Map<String, Value>;
const MAX_EDITS: usize = 1 << 20;
const MAX_UNION_BYTES: usize = 1 << 20;
const REGEX_ESCAPES: &[u8] = b"abfnrtvdDsSwWAZBNuUx";

fn object(raw: &RawValue) -> Option<Fields<'_>> {
    raw.get()
        .starts_with('{')
        .then(|| serde_json::from_str(raw.get()).ok())
        .flatten()
}
fn array(raw: &RawValue) -> Option<Vec<&RawValue>> {
    raw.get()
        .starts_with('[')
        .then(|| serde_json::from_str(raw.get()).ok())
        .flatten()
}
fn member<'a>(fields: &Fields<'a>, name: &str) -> Option<&'a RawValue> {
    fields
        .0
        .iter()
        .rev()
        .find(|(k, _)| k == name)
        .map(|(_, v)| *v)
}

fn may_have_unsupported_pattern(bytes: &[u8]) -> bool {
    if bytes.contains(&b'(') {
        return true;
    }
    if !bytes.contains(&b'\\') {
        return false;
    }
    bytes
        .split(|b| *b == b'\\')
        .any(|s| s.starts_with(b"u0028") || s.starts_with(b"u005c") || s.starts_with(b"u005C"))
        || bytes.windows(3).any(|s| {
            s[0] == b'\\'
                && s[1] == b'\\'
                && s[2].is_ascii_alphabetic()
                && !REGEX_ESCAPES.contains(&s[2])
        })
}

fn unsupported_pattern(pattern: &str) -> bool {
    let mut bytes = pattern.bytes().peekable();
    let mut class = false;
    while let Some(b) = bytes.next() {
        match b {
            b'\\' => {
                let Some(escaped) = bytes.next() else {
                    return true;
                };
                if escaped.is_ascii_alphabetic() && !REGEX_ESCAPES.contains(&escaped) {
                    return true;
                }
            }
            b'[' => class = true,
            b']' => class = false,
            b'(' if !class && bytes.next_if_eq(&b'?').is_some() => {
                if matches!(bytes.peek(), None | Some(b'=' | b'!' | b'<' | b'\'')) {
                    return true;
                }
            }
            _ => (),
        }
    }
    false
}

fn object_union(schema: &Value, depth: usize) -> bool {
    if depth > 32 {
        return false;
    }
    let mut found = false;
    for key in ["oneOf", "anyOf"] {
        let Some(branches) = schema.get(key) else {
            continue;
        };
        found = true;
        if !branches.as_array().is_some_and(|a| {
            !a.is_empty()
                && a.iter().all(|branch| {
                    depth < 32
                        && match branch.get("type") {
                            Some(kind) => kind == "object",
                            None => object_union(branch, depth + 2),
                        }
                })
        }) {
            return false;
        }
    }
    found
}

// A pass rebuilds only changed schema objects. Reading members in wire order
// lets deleting a duplicate member reveal an earlier, valid definition.
enum Edit {
    Keep,
    Drop,
    Set(Value),
}
type Result<T> = std::result::Result<T, ()>;
fn decode(raw: &RawValue) -> Result<Value> {
    serde_json::from_str(raw.get()).map_err(|_| ())
}

fn rebuild(
    fields: &Fields<'_>,
    mut visit: impl FnMut(&str, &RawValue) -> Result<Edit>,
) -> Result<Option<Value>> {
    let mut result = None;
    for (i, (key, raw)) in fields.0.iter().enumerate() {
        let edit = visit(key, raw)?;
        if matches!(edit, Edit::Keep) && result.is_none() {
            continue;
        }
        if result.is_none() {
            let mut prior = Map::new();
            for (k, r) in &fields.0[..i] {
                prior.insert(k.clone(), decode(r)?);
            }
            result = Some(prior);
        }
        let obj = result.as_mut().expect("materialized object");
        match edit {
            Edit::Keep => {
                obj.insert(key.clone(), decode(raw)?);
            }
            Edit::Set(v) => {
                obj.insert(key.clone(), v);
            }
            Edit::Drop => (),
        }
    }
    Ok(result.map(Value::Object))
}

struct Pass {
    openai: bool,
    edits: usize,
}
impl Pass {
    fn count_edit(&mut self) -> Result<()> {
        self.edits += 1;
        (self.edits <= MAX_EDITS).then_some(()).ok_or(())
    }
    fn change(&mut self, edit: Edit) -> Result<Edit> {
        self.count_edit()?;
        Ok(edit)
    }

    fn schema(&mut self, raw: &RawValue, root: bool, infer: bool) -> Result<Option<Value>> {
        let Some(fields) = object(raw) else {
            return Ok(None);
        };
        let types = fields.0.iter().filter(|(key, _)| key == "type").count();
        let reopen = self.openai
            && fields
                .0
                .iter()
                .filter(|(k, _)| k == "patternProperties")
                .filter_map(|(_, v)| object(v))
                .any(|m| m.0.iter().any(|(k, _)| unsupported_pattern(k)));
        let mut result = rebuild(&fields, |key, v| {
            match key {
                "required" if v.get() == "null" => return self.change(Edit::Drop),
                "type" if root && types == 1 && v.get() == "null" => {
                    return self.change(Edit::Set("object".into()));
                }
                "pattern"
                    if self.openai
                        && v.get().starts_with('"')
                        && serde_json::from_str::<String>(v.get())
                            .is_ok_and(|s| unsupported_pattern(&s)) =>
                {
                    return self.change(Edit::Drop);
                }
                "additionalProperties" if reopen && v.get() != "true" => {
                    return self.change(Edit::Set(true.into()));
                }
                _ => (),
            }
            let nested = match key {
                "properties" | "patternProperties" | "$defs" | "definitions"
                | "dependentSchemas" | "dependencies" => {
                    let Some(map) = object(v) else {
                        return Ok(Edit::Keep);
                    };
                    rebuild(&map, |name, child| {
                        if self.openai && key == "patternProperties" && unsupported_pattern(name) {
                            return self.change(Edit::Drop);
                        }
                        Ok(self
                            .schema(child, false, false)?
                            .map_or(Edit::Keep, Edit::Set))
                    })?
                }
                "items" | "anyOf" | "oneOf" | "allOf" | "prefixItems"
                    if v.get().starts_with('[') =>
                {
                    let mut changed = None;
                    for (idx, child) in array(v).ok_or(())?.iter().enumerate() {
                        if let Some(next) = self.schema(child, false, false)? {
                            if changed.is_none() {
                                changed = Some(decode(v)?);
                            }
                            changed.as_mut().expect("materialized array")[idx] = next;
                        }
                    }
                    changed
                }
                "additionalProperties"
                | "additionalItems"
                | "contains"
                | "not"
                | "if"
                | "then"
                | "else"
                | "propertyNames"
                | "unevaluatedProperties"
                | "unevaluatedItems"
                | "contentSchema"
                | "items"
                | "anyOf"
                | "oneOf"
                | "allOf"
                | "prefixItems" => self.schema(v, false, false)?,
                _ => None,
            };
            Ok(nested.map_or(Edit::Keep, Edit::Set))
        })?;
        if infer
            && types == 0
            && raw.get().len() <= MAX_UNION_BYTES
            && fields
                .0
                .iter()
                .any(|(k, _)| matches!(k.as_str(), "oneOf" | "anyOf"))
        {
            let original = decode(raw)?;
            if object_union(&original, 0) {
                self.count_edit()?;
                result.get_or_insert(original)["type"] = "object".into();
            }
        }
        Ok(result)
    }
}

struct Patch {
    field: &'static str,
    pointer: String,
    value: Value,
}
#[derive(Default)]
pub(in crate::personal_keys::gateway) struct Repairs {
    common: Vec<Patch>,
    openai: Option<Vec<Patch>>,
}

fn tool_item(item: &Value) -> bool {
    matches!(
        item["type"].as_str().map(str::trim),
        Some("function" | "custom" | "tool_search" | "namespace" | "additional_tools")
    )
}

impl Repairs {
    pub(in crate::personal_keys::gateway) fn read(bytes: &[u8], body: &Object) -> Self {
        let input = body.get("input");
        let has_input_tools = input
            .is_some_and(|v| tool_item(v) || v.as_array().is_some_and(|a| a.iter().any(tool_item)));
        if bytes.len() > 256 << 20
            || !(body
                .get("tools")
                .and_then(Value::as_array)
                .is_some_and(|a| !a.is_empty())
                || has_input_tools)
        {
            return Self::default();
        }
        let Ok(fields) = serde_json::from_slice::<Fields>(bytes) else {
            return Self::default();
        };
        let build = |openai| -> Result<Vec<Patch>> {
            let mut patches = Vec::new();
            let mut pass = Pass { openai, edits: 0 };
            if let Some(raw) = member(&fields, "tools") {
                pass.tools("tools", "", raw, &mut patches)?;
            }
            if has_input_tools && let Some(raw) = member(&fields, "input") {
                if let Some(items) = array(raw) {
                    for (i, raw) in items.iter().enumerate() {
                        if input.is_some_and(|v| tool_item(&v[i])) {
                            pass.input(raw, &format!("/{i}"), &mut patches)?;
                        }
                    }
                } else if input.is_some_and(tool_item) {
                    pass.input(raw, "", &mut patches)?;
                }
            }
            Ok(patches)
        };
        Self {
            common: build(false).unwrap_or_default(),
            openai: may_have_unsupported_pattern(bytes)
                .then(|| build(true).ok())
                .flatten(),
        }
    }

    pub(super) fn apply(&self, body: &Object, platform: &str) -> Option<Object> {
        let patches = match platform {
            "openai" => self.openai.as_ref().unwrap_or(&self.common),
            "anthropic" | "grok" => &self.common,
            p if p != "opencode_go" && crate::accounts::is_cn_or_opencode(p) => &self.common,
            _ => return None,
        };
        if patches.is_empty() {
            return None;
        }
        let mut out = body.clone();
        for patch in patches {
            if let Some(target) = out
                .get_mut(patch.field)
                .and_then(|v| v.pointer_mut(&patch.pointer))
            {
                *target = patch.value.clone();
            }
        }
        Some(out)
    }
}

impl Pass {
    fn tools(
        &mut self,
        field: &'static str,
        path: &str,
        raw: &RawValue,
        patches: &mut Vec<Patch>,
    ) -> Result<()> {
        if let Some(items) = array(raw) {
            for (idx, item) in items.iter().enumerate() {
                self.tool(field, &format!("{path}/{idx}"), item, false, patches)?;
            }
        }
        Ok(())
    }
    fn input(&mut self, raw: &RawValue, path: &str, patches: &mut Vec<Patch>) -> Result<()> {
        let Some(fields) = object(raw) else {
            return Ok(());
        };
        if member(&fields, "type")
            .and_then(|v| serde_json::from_str::<String>(v.get()).ok())
            .is_some_and(|s| s.trim() == "additional_tools")
        {
            if let Some(tools) = member(&fields, "tools") {
                self.tools("input", &format!("{path}/tools"), tools, patches)?;
            }
            Ok(())
        } else {
            self.tool("input", path, raw, false, patches)
        }
    }
    fn tool(
        &mut self,
        field: &'static str,
        path: &str,
        raw: &RawValue,
        wrapped: bool,
        patches: &mut Vec<Patch>,
    ) -> Result<()> {
        let Some(fields) = object(raw) else {
            return Ok(());
        };
        for key in ["parameters", "input_schema"] {
            if key == "input_schema" && wrapped {
                continue;
            }
            if let Some(v) = member(&fields, key) {
                let text = v.get();
                if !(text.contains("null")
                    || text.contains("oneOf")
                    || text.contains("anyOf")
                    || text.contains("\\u")
                    || self.openai && text.contains("pattern"))
                {
                    continue;
                }

                let infer =
                    key == "parameters" && fields.0.iter().filter(|(k, _)| k == key).count() == 1;
                if let Some(value) = self.schema(v, true, infer)? {
                    patches.push(Patch {
                        field,
                        pointer: format!("{path}/{key}"),
                        value,
                    });
                }
            }
        }
        if !wrapped && let Some(function) = member(&fields, "function") {
            self.tool(field, &format!("{path}/function"), function, true, patches)?;
        }
        if let Some(tools) = member(&fields, "tools") {
            self.tools(field, &format!("{path}/tools"), tools, patches)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn duplicate_fields_and_account_reselection_use_the_original_declarations() {
        let raw = br#"{"tools":[{"function":{"parameters":{"type":"string","ty\u0070e":null,"required":null,
            "properties":{"p":{"pattern":"^x+$","pattern":"(?=x)","examples":[{"required":null}]}}}}},
            {"parameters":{"oneOf":[{"type":"object"},{"type":"string"}]}},
            {"parameters":{"anyOf":[{"oneOf":[{"type":"object"}]}]}}],
            "input":[{"type":"message","content":{"tools":[{"parameters":{"type":null}}]}}]}"#;
        let original: Object = serde_json::from_slice(raw).unwrap();
        let repairs = Repairs::read(raw, &original);
        for platform in ["openai", "grok", "anthropic", "kimi", "openai"] {
            let sent = repairs.apply(&original, platform).unwrap();
            let params = &sent["tools"][0]["function"]["parameters"];
            assert_eq!(params.get("type"), Some(&Value::Null));
            assert!(params.get("required").is_none());
            let property = &params["properties"]["p"];
            assert_eq!(
                property["pattern"],
                if platform == "openai" {
                    "^x+$"
                } else {
                    "(?=x)"
                }
            );
            assert_eq!(property["examples"], json!([{"required":null}]));
            assert!(sent["tools"][1]["parameters"].get("type").is_none());
            assert_eq!(sent["tools"][2]["parameters"]["type"], "object");
            assert_eq!(sent["input"], original["input"]);
        }
        assert!(repairs.apply(&original, "opencode_go").is_none());
        assert!(repairs.apply(&original, "gemini").is_none());
    }
}
