use super::{
    Error,
    dispatch::{mapped, retired},
};
use axum::http::StatusCode;
use serde_json::{Map, Value};
use std::collections::BTreeMap;

pub(super) const FIELD: &str = "model_forwarding";
pub(super) const PLATFORM_ERROR: &str = "model forwarding is only supported for OpenAI accounts";
const RETIRED: &str = "GPT-5.4 and GPT-5.5 model families have been retired";

// The pinned resolver tries the original name (including its wildcard matches)
// before retrying a whitespace-normalized name. A forwarding target is literal.
pub(super) fn lookup<'a>(rules: &'a BTreeMap<String, String>, model: &str) -> Option<&'a str> {
    if model.is_empty() {
        return None;
    }
    mapped(rules, model).or_else(|| {
        let trimmed = model.trim();
        if trimmed.is_empty() || trimmed == model {
            None
        } else {
            mapped(rules, trimmed)
        }
    })
}

pub fn resolve<'a>(rules: &'a BTreeMap<String, String>, model: &str) -> Option<&'a str> {
    lookup(rules, model)
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.contains('*'))
}

pub(super) fn account_error(message: &'static str) -> Error {
    if message == RETIRED {
        Error::ProxyFailure(StatusCode::BAD_REQUEST, "MODEL_RETIRED", RETIRED)
    } else {
        Error::ProxyFailure(StatusCode::INTERNAL_SERVER_ERROR, "", "internal error")
    }
}

pub(super) fn normalize(
    platform: &str,
    fields: &mut Map<String, Value>,
) -> Result<bool, &'static str> {
    let Some(raw) = fields.get_mut(FIELD) else {
        return Ok(false);
    };
    if platform != "openai" {
        return Err(PLATFORM_ERROR);
    }
    let rules = raw
        .as_object()
        .ok_or("model_forwarding must be an object")?;
    let mut clean = Map::new();
    for (source, target) in rules {
        let source = source.trim();
        let target = target
            .as_str()
            .ok_or("model forwarding targets must be strings")?
            .trim();
        if source.is_empty()
            || target.is_empty()
            || source.contains([' ', '\t', '\r', '\n'])
            || target.contains([' ', '\t', '\r', '\n'])
            || source.strip_suffix('*').unwrap_or(source).contains('*')
            || target.contains('*')
        {
            return Err("invalid model forwarding rule");
        }
        if clean.insert(source.into(), target.into()).is_some() {
            return Err("duplicate model forwarding source");
        }
        if retired(source) || retired(target) {
            return Err(RETIRED);
        }
    }
    if rules == &clean {
        return Ok(false);
    }
    *raw = Value::Object(clean);
    Ok(true)
}
