//! Local count_tokens uses the Responses conversion without choosing a provider account.
use super::*;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use std::collections::BTreeMap;
use tiktoken_rs::CoreBPE;

fn malformed() -> Error {
    invalid("Failed to parse request body")
}

fn decode<'a, T: Deserialize<'a>>(raw: &'a str) -> Result<T> {
    serde_json::from_str(raw).map_err(|_| malformed())
}

#[derive(Deserialize)]
struct Turn<'a> {
    role: Option<String>,
    #[serde(borrow)]
    content: &'a RawValue,
}

#[derive(Deserialize)]
struct CacheControl {
    #[serde(rename = "type")]
    _kind: Option<String>,
    #[serde(rename = "ttl")]
    _ttl: Option<String>,
}

#[derive(Deserialize)]
struct Tool<'a> {
    #[serde(rename = "type")]
    kind: Option<String>,
    name: Option<String>,
    description: Option<String>,
    #[serde(rename = "cache_control")]
    _cache_control: Option<CacheControl>,
    #[serde(borrow)]
    input_schema: Option<&'a RawValue>,
}

#[derive(Deserialize)]
struct Input<'a> {
    #[serde(borrow)]
    messages: Option<Vec<Turn<'a>>>,
    #[serde(borrow)]
    tools: Option<Vec<Option<Tool<'a>>>>,
    #[serde(borrow)]
    tool_choice: Option<&'a RawValue>,
    #[serde(rename = "max_tokens")]
    _max: Option<i64>,
    #[serde(rename = "stream")]
    _stream: Option<bool>,
    #[serde(rename = "temperature")]
    _temperature: Option<f64>,
    #[serde(rename = "top_p")]
    _top_p: Option<f64>,
    #[serde(rename = "stop_sequences")]
    _stop: Option<Vec<Option<String>>>,
}

fn codec(model: &str) -> &'static CoreBPE {
    let model = model.trim().to_ascii_lowercase();
    if model.starts_with("gpt-3.5")
        || model.starts_with("text-embedding-")
        || model.starts_with("gpt-4")
            && !model.starts_with("gpt-4o")
            && !model.starts_with("gpt-4.1")
    {
        tiktoken_rs::cl100k_base_singleton()
    } else {
        tiktoken_rs::o200k_base_singleton()
    }
}

fn compact(raw: &str) -> String {
    // json.Compact preserves member order, escape spelling and spaces inside strings.
    let mut quoted = false;
    let mut escape = false;
    raw.chars()
        .filter(|&c| {
            if !quoted && matches!(c, ' ' | '\n' | '\r' | '\t') {
                return false;
            }
            if escape {
                escape = false;
            } else if c == '"' {
                quoted = !quoted;
            } else if quoted && c == '\\' {
                escape = true;
            }
            true
        })
        .collect()
}

#[derive(Serialize)]
struct Function<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    #[serde(skip_serializing_if = "str::is_empty")]
    name: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    description: &'a str,
    parameters: &'a RawValue,
    strict: bool,
}

fn tool_wire(tool: Option<Tool<'_>>) -> Result<String> {
    let t = tool.unwrap_or(Tool {
        kind: None,
        name: None,
        description: None,
        input_schema: None,
        _cache_control: None,
    });
    if t.kind
        .as_deref()
        .is_some_and(|s| s.starts_with("web_search"))
    {
        return Ok(r#"{"type":"web_search"}"#.into());
    }
    let schema = match t.input_schema {
        None => r#"{"type":"object","properties":{}}"#.into(),
        Some(raw) => {
            let fields = serde_json::from_str::<BTreeMap<String, &RawValue>>(raw.get());
            match fields {
                Ok(mut fields)
                    if fields.get("type").is_some_and(|v| v.get() == r#""object""#)
                        && !fields.contains_key("properties") =>
                {
                    let properties: &RawValue = decode("{}")?;
                    fields.insert("properties".into(), properties);
                    compact(&serde_json::to_string(&fields).map_err(|_| malformed())?)
                }
                _ => compact(raw.get()),
            }
        }
    };
    serde_json::to_string(&Function {
        kind: "function",
        name: t.name.as_deref().unwrap_or(""),
        description: t.description.as_deref().unwrap_or(""),
        parameters: decode(&schema)?,
        strict: false,
    })
    .map(|s| {
        s.replace('\u{2028}', "\\u2028")
            .replace('\u{2029}', "\\u2029")
    })
    .map_err(|_| malformed())
}

fn choice_wire(raw: &RawValue) -> Result<String> {
    #[derive(Deserialize)]
    struct Choice {
        #[serde(rename = "type")]
        kind: Option<String>,
        name: Option<String>,
    }
    let c: Choice = decode(raw.get())?;
    Ok(match c.kind.as_deref() {
        Some("any") => r#""required""#.into(),
        Some("auto" | "none") => json!(c.kind).to_string(),
        Some("tool") => json!({"type":"function","name":c.name.unwrap_or_default()}).to_string(),
        _ => compact(raw.get()),
    })
}

fn validate_blocks(content: &Value) -> Result<()> {
    if content.is_string() || content.is_null() {
        return Ok(());
    }
    for b in content.as_array().ok_or_else(malformed)? {
        if b.is_null() {
            continue;
        }
        if !b.is_object()
            || [
                "type",
                "text",
                "id",
                "name",
                "thinking",
                "signature",
                "data",
                "tool_use_id",
            ]
            .iter()
            .any(|k| !b[k].is_null() && !b[k].is_string())
            || !b["is_error"].is_null() && !b["is_error"].is_boolean()
            || !b["cache_control"].is_null()
                && (!b["cache_control"].is_object()
                    || ["type", "ttl"].iter().any(|k| {
                        !b["cache_control"][k].is_null() && !b["cache_control"][k].is_string()
                    }))
            || !b["source"].is_null()
                && (!b["source"].is_object()
                    || ["type", "media_type", "data"]
                        .iter()
                        .any(|k| !b["source"][k].is_null() && !b["source"][k].is_string()))
        {
            return Err(malformed());
        }
    }
    Ok(())
}

fn item_tokens(codec: &CoreBPE, item: &Value) -> usize {
    let count = |s: &str| codec.count_ordinary(s.trim());
    let mut total = 3;
    for k in [
        "role",
        "type",
        "name",
        "arguments",
        "output",
        "call_id",
        "id",
    ] {
        if let Some(s) = item[k].as_str()
            && !(k == "type" && s == "message")
        {
            total += count(s);
        }
    }
    if let Some(parts) = item["content"].as_array() {
        for p in parts {
            total += 1;
            let text = if p["type"] == "input_image" {
                let url = p["image_url"].as_str().unwrap_or_default();
                url.split_once(',').map_or(url, |(prefix, _)| prefix)
            } else {
                p["text"].as_str().unwrap_or_default()
            };
            total += count(text);
        }
    }
    total
}

#[derive(Serialize)]
pub(in crate::personal_keys::gateway) struct CountBody {
    model: String,
    input: Option<Vec<Value>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tools: Vec<Box<RawValue>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_choice: Option<Box<RawValue>>,
}
impl CountBody {
    pub(in crate::personal_keys::gateway) fn estimate(&self) -> usize {
        let codec = codec(&self.model);
        let input: usize = self
            .input
            .iter()
            .flatten()
            .map(|i| item_tokens(codec, i))
            .sum();
        let tools: usize = self
            .tools
            .iter()
            .map(|t| codec.count_ordinary(t.get()))
            .sum();
        (input
            + tools
            + self
                .tool_choice
                .as_ref()
                .map_or(0, |c| codec.count_ordinary(c.get())))
        .max(1)
    }
}

pub(in crate::personal_keys::gateway) fn local_count(
    bytes: &[u8],
    body: Map<String, Value>,
    model: &str,
) -> Result<usize> {
    Ok(CountBody::prepare(bytes, body, model, true)?.estimate())
}

impl CountBody {
    pub(in crate::personal_keys::gateway) fn prepare(
        bytes: &[u8],
        mut body: Map<String, Value>,
        model: &str,
        validate_effort: bool,
    ) -> Result<Self> {
        if model.trim().is_empty() {
            return Err(malformed());
        }
        let wire: Input = serde_json::from_slice(bytes).map_err(|_| malformed())?;
        for (parent, field) in [("output_config", "effort"), ("thinking", "type")] {
            if let Some(v) = body.get(parent).filter(|v| !v.is_null())
                && (!v.is_object() || !v[field].is_null() && !v[field].is_string())
            {
                return Err(malformed());
            }
        }
        let thinking = body.get("thinking");
        if thinking
            .is_some_and(|v| !v["budget_tokens"].is_null() && v["budget_tokens"].as_i64().is_none())
        {
            return Err(malformed());
        }
        if validate_effort {
            let effort = if thinking.is_some_and(|v| v["type"] == "disabled") {
                "none"
            } else {
                body.get("output_config")
                    .and_then(|v| v["effort"].as_str())
                    .unwrap_or("medium")
                    .trim()
            };
            use crate::accounts::model_names::{gpt61_profile, gpt62_or_63_profile};
            let blocked = |level: &str| effort.eq_ignore_ascii_case(level);
            if (gpt62_or_63_profile(model).is_some()
                && (blocked("none")
                    || blocked("minimal")
                    || ["-none", "-minimal"].iter().any(|suffix| {
                        model
                            .trim()
                            .to_ascii_lowercase()
                            .replace('_', "-")
                            .ends_with(suffix)
                    })))
                || (gpt61_profile(model) == Some("gpt-6.1-sol")
                    && (blocked("minimal") || blocked("none")))
                || (gpt61_profile(model) == Some("gpt-6.1-terra") && blocked("minimal"))
            {
                return Err(malformed());
            }
        }
        if let Some(system) = body.get("system") {
            validate_blocks(system)?;
        }
        let turns = wire.messages.unwrap_or_default();
        let mut args = Vec::new();
        for turn in &turns {
            if !matches!(
                turn.content.get().as_bytes().first(),
                Some(b'"' | b'[' | b'n')
            ) {
                return Err(malformed());
            }
            if turn.role.as_deref() == Some("assistant") && turn.content.get().starts_with('[') {
                for block in decode::<Vec<Option<BTreeMap<String, &RawValue>>>>(turn.content.get())?
                    .into_iter()
                    .flatten()
                {
                    if block
                        .get("type")
                        .is_some_and(|v| decode::<String>(v.get()).is_ok_and(|s| s == "tool_use"))
                    {
                        args.push(block.get("input").map_or("{}", |v| v.get()));
                    }
                }
            }
        }
        let messages = body.entry("messages").or_insert(Value::Null);
        if messages.is_null() {
            *messages = json!([]);
        }
        for turn in messages.as_array_mut().ok_or_else(malformed)? {
            let content = turn.get_mut("content").ok_or_else(malformed)?;
            validate_blocks(content)?;
            if content.is_null() {
                *content = "".into();
            }
        }
        let mut args = args.into_iter();
        let items = responses_request::history_with_arguments(&body, 0, |_| {
            args.next().unwrap_or("{}").into()
        });
        let tools = wire
            .tools
            .into_iter()
            .flatten()
            .map(|tool| RawValue::from_string(tool_wire(tool)?).map_err(|_| malformed()))
            .collect::<Result<Vec<_>>>()?;
        let choice = if let Some(choice) = wire.tool_choice {
            Some(choice_wire(choice)?)
        } else {
            body.contains_key("tool_choice").then(|| "null".into())
        };
        Ok(Self {
            model: model.into(),
            input: (!items.is_empty()).then_some(items),
            tools,
            tool_choice: choice
                .map(RawValue::from_string)
                .transpose()
                .map_err(|_| malformed())?,
        })
    }
}
