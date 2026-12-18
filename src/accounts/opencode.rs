pub(super) mod usage;
use super::Error;
use axum::http::StatusCode;
use serde_json::{Map, Value, json};

pub(super) const EDIT_FIELDS: [&str; 3] = ["account_mode", "api_protocol", "protocol_rules"];

fn native(protocol: &str) -> bool {
    matches!(protocol, "chat_completions" | "anthropic" | "responses")
}

pub(super) fn normalize(credentials: &mut Map<String, Value>) -> Result<bool, String> {
    let Some(raw) = credentials
        .get_mut("protocol_rules")
        .filter(|v| !v.is_null())
    else {
        return Ok(false);
    };
    let normalized = parse_rules(raw)?;
    let changed = raw.as_array() != Some(&normalized);
    *raw = Value::Array(normalized);
    Ok(changed)
}

pub(super) fn parse_rules(raw: &Value) -> Result<Vec<Value>, String> {
    let rules = raw.as_array().ok_or("protocol_rules must be an array")?;
    if rules.len() > 64 {
        return Err("protocol_rules supports at most 64 entries".into());
    }
    let mut normalized = Vec::with_capacity(rules.len());
    for (index, rule) in rules.iter().enumerate() {
        let fields = rule
            .as_object()
            .ok_or_else(|| format!("protocol_rules[{index}] must be an object"))?;
        let pattern = fields
            .get("pattern")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_lowercase();
        let protocol = fields
            .get("protocol")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim();
        let error = if pattern.is_empty() {
            Some("pattern is required")
        } else if pattern.len() > 128 {
            Some("pattern is too long")
        } else if pattern.contains([' ', '\t']) {
            Some("pattern must not contain whitespace")
        } else if pattern.strip_suffix('*').unwrap_or(&pattern).contains('*') {
            Some("pattern may use a single trailing * wildcard")
        } else if !native(protocol) {
            Some("protocol must be chat_completions, anthropic, or responses")
        } else {
            None
        };
        if let Some(message) = error {
            return Err(format!("protocol_rules[{index}]: {message}"));
        }
        normalized.push(json!({"pattern":pattern,"protocol":protocol}));
    }
    Ok(normalized)
}

pub(super) fn validate(kind: &str, creds: &Map<String, Value>) -> Result<(), &'static str> {
    if kind != "apikey"
        || creds
            .get("api_key")
            .and_then(Value::as_str)
            .is_none_or(|s| s.trim().is_empty())
    {
        return Err("OpenCode requires an API key account with a non-empty api_key");
    }
    if creds
        .get("account_mode")
        .is_some_and(|v| !matches!(v.as_str(), Some("zen" | "go")))
    {
        return Err("account_mode must be zen or go");
    }
    if creds
        .get("api_protocol")
        .is_some_and(|v| v.as_str().is_none_or(|s| s != "adaptive" && !native(s)))
    {
        return Err("api_protocol must be adaptive, chat_completions, responses or anthropic");
    }
    if let Some(raw) = creds.get("api_base_urls").filter(|v| !v.is_null()) {
        for (key, value) in raw.as_object().ok_or("api_base_urls must be an object")? {
            if !native(key) {
                return Err("unknown protocol in api_base_urls");
            }
            if !value.is_string() {
                return Err("api_base_urls values must be strings");
            }
        }
    }
    Ok(())
}

pub(super) fn invalid(message: &'static str) -> Error {
    Error::ProxyFailure(
        StatusCode::BAD_REQUEST,
        "INVALID_OPENCODE_CREDENTIALS",
        message,
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Protocol {
    Chat,
    Messages,
    Responses,
}

impl Protocol {
    pub(super) fn path(self) -> &'static str {
        match self {
            Self::Chat => "/chat/completions",
            Self::Messages => "/messages",
            Self::Responses => "/responses",
        }
    }
    pub(crate) fn endpoint(self) -> &'static str {
        match self {
            Self::Chat => "/v1/chat/completions",
            Self::Messages => "/v1/messages",
            Self::Responses => "/v1/responses",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        match s {
            "chat_completions" => Some(Self::Chat),
            "anthropic" => Some(Self::Messages),
            "responses" => Some(Self::Responses),
            _ => None,
        }
    }

    pub(super) fn resolve(credentials: &Map<String, Value>, model: &str) -> Result<Self, String> {
        let rules = credentials
            .get("protocol_rules")
            .filter(|v| !v.is_null())
            .map(parse_rules)
            .transpose()?;
        if let Some(fixed) = credentials
            .get("api_protocol")
            .and_then(Value::as_str)
            .and_then(Self::parse)
        {
            return Ok(fixed);
        }
        let normalized = model.trim().to_lowercase();
        let mut name = normalized.as_str();
        for prefix in ["opencode-go/", "opencode_go/", "opencode/"] {
            name = name.strip_prefix(prefix).unwrap_or(name);
        }
        if let Some(rules) = rules {
            for rule in &rules {
                let pattern = rule["pattern"].as_str().expect("normalized pattern");
                if !name.is_empty()
                    && (pattern == name
                        || pattern
                            .strip_suffix('*')
                            .is_some_and(|prefix| name.starts_with(prefix)))
                {
                    return Ok(Self::parse(rule["protocol"].as_str().unwrap())
                        .expect("normalized protocol"));
                }
            }
            return Ok(Self::Chat);
        }
        let zen = credentials.get("account_mode").and_then(Value::as_str) == Some("zen");
        Ok(
            if ["gpt-", "grok-", "muse-spark-"]
                .iter()
                .any(|p| name.starts_with(p))
            {
                Self::Responses
            } else if name.starts_with("qwen") && !(zen && name == "qwen3.8-max")
                || zen && name.starts_with("claude-")
                || !zen && name.starts_with("minimax-")
            {
                Self::Messages
            } else {
                Self::Chat
            },
        )
    }

    pub(super) fn base(self, credentials: &Map<String, Value>) -> &str {
        let key = match self {
            Self::Chat => "chat_completions",
            Self::Messages => "anthropic",
            Self::Responses => "responses",
        };
        if let Some(base) = credentials
            .get("api_base_urls")
            .and_then(|v| v.get(key))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return base.trim_end_matches('/');
        }
        if let Some(base) = credentials
            .get("base_url")
            .and_then(Value::as_str)
            .map(|s| s.trim().trim_end_matches('/'))
            .filter(|s| !s.is_empty())
        {
            return if self == Self::Messages {
                base.strip_suffix("/v1").unwrap_or(base)
            } else {
                base
            };
        }
        if credentials.get("account_mode").and_then(Value::as_str) == Some("zen") {
            "https://opencode.ai/zen"
        } else {
            "https://opencode.ai/zen/go"
        }
    }
}

#[cfg(test)]
mod routing_tests {
    use super::*;
    #[test]
    fn overrides_and_ordered_rules_precede_mode_defaults() {
        use Protocol::*;
        let cases = [
            (json!({}), "OpenCode-Go/Minimax-M3", Messages),
            (json!({"account_mode":"zen"}), "QWEN3.8-MAX", Chat),
            (json!({"account_mode":"go"}), "QWEN3.8-MAX", Messages),
            (json!({"protocol_rules":[]}), "gpt-x", Chat),
            (
                json!({"protocol_rules":[{"pattern":"*","protocol":"anthropic"},{"pattern":"gpt-x","protocol":"responses"}]}),
                "gpt-x",
                Messages,
            ),
            (
                json!({"api_protocol":"responses","protocol_rules":[]}),
                "minimax-m3",
                Responses,
            ),
        ];
        for (config, model, want) in cases {
            assert_eq!(
                Protocol::resolve(config.as_object().unwrap(), model).unwrap(),
                want
            );
        }
    }
}
