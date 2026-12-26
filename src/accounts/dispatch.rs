//! Shared routing, upstream error redaction and account session helpers.
use serde_json::Value;
use std::collections::BTreeMap;

pub(crate) mod anthropic_oauth;
#[cfg(feature = "legacy-postgres")]
mod capacity;
pub(crate) mod gemini;
pub(crate) mod passthrough;
pub(crate) mod pool;
pub(in crate::accounts) mod sessions;

pub(super) fn handled_codes(
    credentials: &serde_json::Map<String, serde_json::Value>,
) -> Option<Vec<i64>> {
    if credentials.get("custom_error_codes_enabled") == Some(&Value::Bool(true)) {
        Some(
            credentials
                .get("custom_error_codes")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_f64)
                .map(|n| n as i64)
                .collect(),
        )
    } else {
        None
    }
}
pub(crate) fn public_response_body(body: &[u8], secret: impl Fn(&str) -> bool) -> bool {
    let Ok(text) = std::str::from_utf8(body) else {
        return false;
    };
    if secret(text) {
        return false;
    }
    // Inspect escaped strings individually, including duplicate keys discarded by a JSON map.
    static STRINGS: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r#""(?:[^"\\]|\\.)*""#).expect("fixed JSON string pattern")
    });
    !text.contains('\\')
        || !STRINGS.find_iter(text).any(|m| {
            m.as_str().contains('\\')
                && serde_json::from_str::<String>(m.as_str()).map_or(true, |s| secret(&s))
        })
}
pub(super) fn uses_bearer(base: &str, scheme: Option<&str>) -> bool {
    scheme.is_some_and(|s| s.trim() == "authorization_bearer") || ollama_base(base)
}

pub(super) fn ollama_base(base: &str) -> bool {
    let base = base.trim().trim_end_matches('/');
    let Some((scheme, rest)) = base.split_once("://") else {
        return false;
    };
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    scheme.eq_ignore_ascii_case("https")
        && matches!(path, "" | "v1")
        && matches!(
            authority.to_ascii_lowercase().as_str(),
            "ollama.com" | "ollama.com:443" | "www.ollama.com" | "www.ollama.com:443"
        )
}
pub(crate) fn mapped<'a>(map: &'a BTreeMap<String, String>, model: &str) -> Option<&'a str> {
    map.get(model).map(String::as_str).or_else(|| {
        map.iter()
            .filter_map(|(k, v)| {
                k.strip_suffix('*')
                    .filter(|p| model.starts_with(p))
                    .map(|p| (p.len(), v.as_str()))
            })
            .max_by_key(|(n, _)| *n)
            .map(|(_, v)| v)
    })
}
pub(crate) fn retired(model: &str) -> bool {
    model.split('/').any(|part| {
        let norm = part.trim().to_ascii_lowercase().replace('_', "-");
        if !norm.starts_with("gpt") {
            return false;
        }
        let norm = norm
            .split(|c: char| c == '-' || c.is_whitespace())
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
            .join("-");
        let norm = norm
            .strip_prefix("gpt")
            .unwrap_or("")
            .trim_start_matches('-');
        let Some(ver) = norm.strip_prefix('5') else {
            return false;
        };
        let ver = ver.strip_prefix(['.', '-']).unwrap_or(ver);
        ver.strip_prefix(['4', '5'])
            .is_some_and(|rest| !rest.starts_with(|c: char| c.is_ascii_digit()))
    })
}
