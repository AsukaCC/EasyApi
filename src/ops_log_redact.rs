#[cfg(feature = "legacy-postgres")]
mod detail;
use crate::monitor_sample;
#[cfg(feature = "legacy-postgres")]
pub use detail::project_error_detail;
use serde_json::{Map, Value, json};

/// Keep typed identifiers and timestamps searchable without copying opaque credentials
/// from a diagnostic or an arbitrary search term into the log archive.
pub fn field(name: &str, value: &str) -> String {
    let valid_id = matches!(
        name,
        "user_id"
            | "api_key_id"
            | "account_id"
            | "operator_id"
            | "request_id"
            | "client_request_id"
    ) && uuid::Uuid::parse_str(value).is_ok();
    let valid_time = matches!(name, "start_time" | "end_time" | "completed_at")
        && chrono::DateTime::parse_from_rfc3339(value).is_ok();
    if valid_id || valid_time || (name == "client_ip" && value.parse::<std::net::IpAddr>().is_ok())
    {
        return value.to_owned();
    }
    if !value.is_empty() && matches!(name, "q" | "query") {
        return "[redacted]".into();
    }
    monitor_sample(value)
}

/// Preserve operational metadata while suppressing request bodies, credentials,
/// free search terms and nested payloads that the index is not meant to archive.
pub fn redact_extra(value: &mut Value) {
    fn visit(name: &str, value: &mut Value, depth: usize) {
        let normalized: String = name
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_lowercase())
            .collect();
        let entity_key = normalized == "apikeyid"
            && value
                .as_str()
                .is_some_and(|s| uuid::Uuid::parse_str(s).is_ok());
        let private = crate::audit::sensitive_field(name) && !entity_key
            || [
                "body",
                "payload",
                "headers",
                "backup",
                "rawrequest",
                "rawresponse",
                "privatekey",
                "keymaterial",
                "proxyurl",
            ]
            .iter()
            .any(|s| normalized.contains(s));
        if depth > 24 || private {
            *value = Value::from("[redacted]");
            return;
        }
        match value {
            Value::Object(map) => {
                map.retain(|key, _| {
                    key.len() <= 128
                        && !key.is_empty()
                        && key
                            .chars()
                            .all(|c| c.is_alphanumeric() || "._-".contains(c))
                        && monitor_sample(key) == *key
                });
                for (key, child) in map {
                    visit(key, child, depth + 1);
                }
            }
            Value::Array(items) => {
                for item in items {
                    visit(name, item, depth + 1);
                }
            }
            Value::String(text) => {
                *text = field(name, text);
            }
            _ => {}
        }
    }
    visit("", value, 0)
}

/// Known model IDs and short safe custom names may be indexed as archive dimensions.
pub fn is_public_model(value: &str) -> bool {
    const PLATFORMS: [&str; 5] = ["anthropic", "openai", "gemini", "antigravity", "grok"];
    static CATALOG: std::sync::LazyLock<std::collections::HashSet<&'static str>> =
        std::sync::LazyLock::new(|| {
            PLATFORMS
                .iter()
                .flat_map(|p| crate::accounts::default_model_rows(p))
                .filter_map(|v| v.get("id")?.as_str())
                .collect()
        });
    if CATALOG.contains(value) {
        return true;
    }
    let base = value
        .rsplit_once('-')
        .filter(|(_, suffix)| {
            suffix.len() == 8 && chrono::NaiveDate::parse_from_str(suffix, "%Y%m%d").is_ok()
        })
        .map_or(value, |(base, _)| base);
    !base.is_empty()
        && base
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._/".contains(&b))
        && monitor_sample(base) == base
}

pub(crate) fn diagnostic(raw: &str) -> String {
    fn selected(value: &Value, depth: usize) -> Value {
        match value {
            Value::String(s) => json!(monitor_sample(s)),
            Value::Object(map) if depth < 4 => {
                let mut out = Map::new();
                for key in ["error", "type", "message", "detail", "status", "code"] {
                    if let Some(v) = map.get(key) {
                        let safe = match (key, v) {
                            ("status", Value::Number(n))
                                if n.as_u64().is_some_and(|n| n <= 599) =>
                            {
                                v.clone()
                            }
                            ("code", Value::String(s))
                                if !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()) =>
                            {
                                json!("[redacted]")
                            }
                            (_, Value::Object(_) | Value::String(_)) => selected(v, depth + 1),
                            _ => json!("[redacted]"),
                        };
                        out.insert(key.into(), safe);
                    }
                }
                if out.is_empty() {
                    json!("[redacted]")
                } else {
                    Value::Object(out)
                }
            }
            _ => json!("[redacted]"),
        }
    }
    match serde_json::from_str::<Value>(raw) {
        Ok(value @ Value::Object(_)) => selected(&value, 0).to_string(),
        _ => monitor_sample(raw),
    }
}
