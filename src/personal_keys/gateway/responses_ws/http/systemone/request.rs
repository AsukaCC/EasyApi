//! Keep the provider's original JSON, including extension values and field order.
use super::super::super::raw_fields::Fields;
use serde_json::value::RawValue;
use std::collections::HashSet;
type Result<T> = std::result::Result<T, String>;
impl<'a> Fields<'a> {
    fn checked(raw: &'a str, scope: &str, known: &[&str]) -> Result<Self> {
        let fields: Self =
            serde_json::from_str(raw).map_err(|_| format!("{scope} must be an object"))?;
        let mut seen = HashSet::new();
        for (key, _) in &fields.0 {
            if !seen.insert(key) {
                return Err(format!("{scope} contains duplicate field"));
            }
            // The two non-ASCII letters in Unicode simple folding classes with ASCII.
            let folded = key.replace('ſ', "s").replace('K', "k");
            if let Some(name) = known
                .iter()
                .find(|s| key != **s && folded.eq_ignore_ascii_case(s))
            {
                return Err(format!("{scope} field must be written as \"{name}\""));
            }
        }
        Ok(fields)
    }
    fn get(&self, name: &str) -> Option<&'a str> {
        self.0.iter().find(|(k, _)| k == name).map(|(_, v)| v.get())
    }
}

fn description(raw: Option<&str>, field: &str, nullable: bool) -> Result<()> {
    match raw.and_then(|s| s.as_bytes().first()) {
        Some(b'"' | b'{' | b'[') => Ok(()),
        None | Some(b'n') if nullable => Ok(()),
        None | Some(b'n') => Err(format!("{field} is required")),
        _ => Err(format!("{field} must be a string, object, or array")),
    }
}
fn add(text: &mut String, value: &str) {
    for word in value.split_whitespace() {
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(word);
    }
}
fn collect(text: &mut String, raw: &str, depth: usize) -> Result<()> {
    if depth > 128 {
        return Err("invalid JSON request".into());
    }
    match raw.as_bytes().first() {
        Some(b'{') => {
            let Fields(fields) = serde_json::from_str(raw).map_err(|_| "invalid JSON request")?;
            for (name, child) in fields {
                add(text, &name);
                collect(text, child.get(), depth + 1)?;
            }
        }
        Some(b'[') => {
            let values: Vec<&RawValue> =
                serde_json::from_str(raw).map_err(|_| "invalid JSON request")?;
            for child in values {
                collect(text, child.get(), depth + 1)?;
            }
        }
        Some(b'"') => {
            let s: String = serde_json::from_str(raw).map_err(|_| "invalid JSON request")?;
            add(text, &s);
        }
        _ => {}
    }
    Ok(())
}
fn question(raw: &str, text: &mut String) -> Result<()> {
    let fields = Fields::checked(raw, "question", &["type", "instructions", "criteria"])?;
    let kind: String = fields
        .get("type")
        .and_then(|v| serde_json::from_str(v).ok())
        .filter(|s: &String| !s.trim().is_empty())
        .ok_or("question type must be a non-empty string")?;
    description(fields.get("instructions"), "instructions", true)?;
    let criteria = fields.get("criteria");
    match kind.as_str() {
        "noul" if criteria.is_none() || criteria == Some("null") => {}
        "noul" | "choice" => {
            let Fields(values) = serde_json::from_str(criteria.unwrap_or(""))
                .map_err(|_| format!("{kind} criteria must be an object"))?;
            for (key, value) in values {
                if kind == "choice" || matches!(key.as_str(), "true" | "false") {
                    description(Some(value.get()), "criteria value", true)?;
                }
            }
        }
        "score" => {
            let values: Vec<&RawValue> = serde_json::from_str(criteria.unwrap_or(""))
                .ok()
                .filter(|v: &Vec<&RawValue>| !v.is_empty())
                .ok_or("score criteria must contain at least one level")?;
            for value in values {
                description(Some(value.get()), "score criteria value", false)?;
            }
        }
        _ => return Err("unsupported question type".into()),
    }
    for (key, value) in fields.0 {
        if key == "type" {
            continue;
        }
        if !matches!(key.as_str(), "instructions" | "criteria") {
            add(text, &key);
        }
        collect(text, value.get(), 0)?;
    }
    Ok(())
}

pub(super) struct Parsed<'a> {
    pub model: String,
    pub estimated_output: u64,
    pub model_json: &'a str,
    pub audit_text: String,
}

pub(super) fn parse(raw: &str) -> Result<Parsed<'_>> {
    let fields = Fields::checked(raw, "request", &["model", "state", "questions", "stream"])?;
    let model_json = fields
        .get("model")
        .ok_or("model must be a non-empty string")?;
    let model = serde_json::from_str::<String>(model_json)
        .ok()
        .filter(|s| !s.trim().is_empty())
        .ok_or("model must be a non-empty string")?;
    description(fields.get("state"), "state", false)?;
    let questions = fields
        .get("questions")
        .filter(|s| s.starts_with('{'))
        .ok_or("questions must be a non-empty object")?;
    let questions = Fields::checked(questions, "questions", &[])?;
    if questions.0.is_empty() {
        return Err("questions must be a non-empty object".into());
    }
    match fields.get("stream") {
        None | Some("false" | "null") => {}
        Some("true") => return Err("typesafe system one does not support streaming".into()),
        _ => return Err("stream must be a boolean".into()),
    }
    let mut text = String::new();
    for (name, value) in questions.0 {
        add(&mut text, &name);
        question(value.get(), &mut text)?;
    }
    for (key, value) in &fields.0 {
        if !matches!(key.as_str(), "model" | "state" | "questions" | "stream") {
            add(&mut text, key);
            collect(&mut text, value.get(), 0)?;
        }
    }
    collect(&mut text, fields.get("state").unwrap(), 0)?;
    // The gateway uses output hints in extensions for its in-flight estimate only.
    let positive = |raw: &str| {
        serde_json::from_str::<serde_json::Number>(raw)
            .ok()?
            .as_f64()
            .filter(|n| n.is_finite() && *n >= 1. && *n < i64::MAX as f64)
            .map(|n| n as u64)
    };
    let estimated_output = ["max_completion_tokens", "max_output_tokens", "max_tokens"]
        .iter()
        .find_map(|key| fields.get(key).and_then(positive))
        .or_else(|| {
            [
                ("generationConfig", "maxOutputTokens"),
                ("generation_config", "max_output_tokens"),
            ]
            .iter()
            .find_map(|(key, nested)| {
                let child: Fields<'_> = serde_json::from_str(fields.get(key)?).ok()?;
                child.get(nested).and_then(positive)
            })
        })
        .unwrap_or(8192)
        .min(1 << 40);
    Ok(Parsed {
        estimated_output,
        model,
        model_json,
        audit_text: text,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn collects_every_nested_occurrence_in_wire_order() {
        let parsed = parse(r#"{"state":["last"],"model":"alias","questions":{"id":{"type":"noul","instructions":{"q":"first","q":"<system-reminder>"},"criteria":{"true":null},"extra":{"inner":"second"}}},"generationConfig":{"maxOutputTokens":37}}"#).unwrap();
        assert_eq!(
            parsed.audit_text,
            "id q first q <system-reminder> true extra inner second generationConfig maxOutputTokens last"
        );
        assert_eq!(parsed.estimated_output, 37);
        assert_eq!(parsed.model_json, r#""alias""#);
    }

    #[test]
    fn rejects_ambiguous_keys_before_forwarding() {
        for question in [
            r#"{"Type":"noul"}"#,
            r#"{"type":"noul","type":"score"}"#,
            r#"{"type":"noul","inſtructions":"a"}"#,
        ] {
            let raw =
                format!(r#"{{"model":"jev-latest","state":"","questions":{{"id":{question}}}}}"#);
            assert!(parse(&raw).is_err());
        }
    }
}
