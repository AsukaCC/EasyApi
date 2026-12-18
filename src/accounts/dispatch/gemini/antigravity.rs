//! Native Gemini model selection for an Antigravity OAuth account.
use super::{Account, mapped};
use crate::accounts::{gemini_request::Wire, models::ANTIGRAVITY_ALIASES};
use crate::gemini_config::UpstreamPolicy;
use axum::http::{HeaderMap, HeaderValue, header};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

pub(crate) fn thinking_level(body: &Map<String, Value>) -> &'static str {
    let config = body
        .get("generationConfig")
        .and_then(|v| v.get("thinkingConfig"));
    let level = config
        .and_then(|v| v["thinkingLevel"].as_str())
        .unwrap_or("")
        .trim();
    if let Some(level) = ["low", "medium", "high"]
        .into_iter()
        .find(|v| v.eq_ignore_ascii_case(level))
    {
        return level;
    }
    let budget = config
        .and_then(|v| v.get("thinkingBudget"))
        .and_then(|v| v.as_f64().or_else(|| v.as_str()?.parse::<f64>().ok()));
    match budget {
        Some(n) if (0.0..=1024.0).contains(&n) => "low",
        Some(n) if (0.0..=8192.0).contains(&n) => "medium",
        _ => "high",
    }
}

pub(super) fn variant<'a>(
    configured: &'a BTreeMap<String, String>,
    model: &str,
    level: &str,
) -> Option<&'a str> {
    let model = model.strip_prefix("models/").unwrap_or(model).trim();
    let levels = ["high", "medium", "low", "tiered"];
    if !model.starts_with("gemini-")
        || levels
            .iter()
            .any(|l| model.strip_suffix(l).is_some_and(|s| s.ends_with('-')))
    {
        return None;
    }
    let aliases = if configured.is_empty() {
        &*ANTIGRAVITY_ALIASES
    } else {
        configured
    };
    if mapped(aliases, model).is_some_and(|m| m.trim() != model || configured.contains_key(model)) {
        return None;
    }
    std::iter::once(level)
        .chain(levels.into_iter().filter(|l| *l != level))
        .find_map(|l| mapped(aliases, &format!("{model}-{l}")).filter(|s| !s.trim().is_empty()))
}

pub(super) fn project(fields: &crate::accounts::dto::PrivateFields) -> Option<&str> {
    [
        fields.credentials.get("project_id"),
        fields.credentials.get("antigravity_project_id"),
        fields
            .extra
            .as_ref()
            .and_then(|extra| extra.get("antigravity_project_id")),
    ]
    .into_iter()
    .flatten()
    .filter_map(Value::as_str)
    .map(str::trim)
    .find(|id| !id.is_empty())
}

impl Account {
    pub(super) fn antigravity_wire(
        &self,
        policy: &UpstreamPolicy,
        body: Value,
        credits: bool,
    ) -> Result<Wire, super::count::Failure> {
        wire(&self.fields, &self.model, policy, body, credits)
    }
}

pub(in crate::accounts) fn wire(
    fields: &crate::accounts::dto::PrivateFields,
    model: &str,
    policy: &UpstreamPolicy,
    body: Value,
    credits: bool,
) -> Result<Wire, super::count::Failure> {
    use super::count::Failure;
    let cred = |key: &str| {
        fields
            .credentials
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    };
    let token = cred("access_token").ok_or(Failure::Build("Missing OAuth access token"))?;
    let project = project(fields).ok_or(Failure::MissingProject)?;
    let mode = std::env::var("GATEWAY_ANTIGRAVITY_FORWARD_BASE_URL").unwrap_or_default();
    let paid = cred("plan_type")
        .is_some_and(|s| s.eq_ignore_ascii_case("pro") || s.eq_ignore_ascii_case("ultra"));
    let daily = matches!(
        mode.trim().to_ascii_lowercase().as_str(),
        "daily" | "sandbox"
    ) || (mode.trim().is_empty() && paid);
    let origin = if daily {
        "https://daily-cloudcode-pa.googleapis.com"
    } else {
        "https://cloudcode-pa.googleapis.com"
    };
    let url = policy
        .validated_base(origin)
        .and_then(|u| u.join("/v1internal:streamGenerateContent?alt=sse").ok())
        .ok_or(Failure::Build("Invalid Antigravity destination"))?;
    let mut bearer = HeaderValue::from_str(&format!("Bearer {token}"))
        .map_err(|_| Failure::Build("Invalid OAuth access token"))?;
    bearer.set_sensitive(true);
    let mut headers = HeaderMap::new();
    headers.insert(header::AUTHORIZATION, bearer);
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    headers.insert(
        header::USER_AGENT,
        HeaderValue::from_static(concat!("EasyApi/", env!("CARGO_PKG_VERSION"))),
    );
    let mut payload = json!({"project":project,"model":model,"requestId":format!("agent-{}",uuid::Uuid::new_v4()),"requestType":"agent","userAgent":"EasyApi","request":body});
    if credits {
        payload["enabledCreditTypes"] = json!(["GOOGLE_ONE_AI"]);
    }
    Ok(Wire {
        url,
        headers,
        payload,
    })
}

pub(in crate::accounts) fn probe_model(
    fields: &crate::accounts::dto::PrivateFields,
    requested: &str,
) -> Option<String> {
    let configured = crate::accounts::models::model_map(fields.credentials.get("model_mapping"));
    let original = requested.trim();
    let bare = original.strip_prefix("models/").unwrap_or(original);
    variant(&configured, bare, "high")
        .or_else(|| mapped(&configured, bare))
        .or_else(|| configured.is_empty().then_some(original))
        .filter(|s| !s.is_empty() && !crate::accounts::dispatch::retired(s))
        .map(str::to_owned)
}
