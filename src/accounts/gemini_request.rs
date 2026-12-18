//! Gemini native POST requests, shared with the account connection checker.
use super::dto::PrivateFields;
use crate::gemini_config::{UpstreamPolicy, safe_path_segment};
use axum::http::{HeaderMap, HeaderValue, header};
use regex::Regex;
use reqwest::Url;
use serde_json::{Value, json};
use std::sync::LazyLock;

const STUDIO: &str = "https://generativelanguage.googleapis.com";
const CODE_ASSIST: &str = "https://cloudcode-pa.googleapis.com";
const CLI_AGENT: &str = "GeminiCLI/0.1.5 (Windows; AMD64)";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Generate,
    Stream,
    Count,
}
impl std::str::FromStr for Action {
    type Err = &'static str;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim() {
            "generateContent" => Ok(Self::Generate),
            "streamGenerateContent" => Ok(Self::Stream),
            "countTokens" => Ok(Self::Count),
            _ => Err("Unsupported Gemini action"),
        }
    }
}
impl Action {
    pub fn method(self) -> &'static str {
        match self {
            Self::Generate => "generateContent",
            Self::Stream => "streamGenerateContent",
            Self::Count => "countTokens",
        }
    }

    pub fn query(self) -> Option<&'static str> {
        (self == Self::Stream).then_some("alt=sse")
    }
}

pub(super) fn studio_base(policy: &UpstreamPolicy, configured: &str) -> Result<Url, &'static str> {
    let base = match configured.trim() {
        "" => STUDIO,
        base => base,
    };
    policy
        .validated_base(base)
        .filter(|u| u.query().is_none() && u.fragment().is_none())
        .ok_or("invalid base_url")
}

pub(super) struct Wire {
    pub url: Url,
    pub headers: HeaderMap,
    pub payload: Value,
}

pub(super) fn prepare(
    fields: &PrivateFields,
    policy: &UpstreamPolicy,
    model: &str,
    action: Action,
    oauth: bool,
    key: &str,
    payload: Value,
) -> Result<Wire, &'static str> {
    if key.trim().is_empty() {
        return Err(if oauth {
            "Failed to build request: access_token not found in credentials"
        } else {
            "Failed to build request: no API key available"
        });
    }
    let credential = |name: &str| {
        fields
            .credentials
            .get(name)
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
    };
    let project = credential("project_id");
    let assist = oauth && !project.is_empty() && action != Action::Count;
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    let mut token = if oauth {
        HeaderValue::from_str(&format!("Bearer {key}"))
    } else {
        HeaderValue::from_str(key)
    }
    .map_err(|_| "Failed to build request: invalid credential header")?;
    token.set_sensitive(true);
    headers.insert(
        if oauth {
            "authorization"
        } else {
            "x-goog-api-key"
        },
        token,
    );
    let (url, payload) = if assist {
        // Code Assist generates upstream as SSE even for a synchronous generation call.
        let base = policy
            .validated_base(CODE_ASSIST)
            .ok_or("Failed to build request: invalid Code Assist URL")?;
        let url = base
            .join("/v1internal:streamGenerateContent?alt=sse")
            .map_err(|_| "Failed to build request: invalid Code Assist URL")?;
        headers.insert(header::USER_AGENT, HeaderValue::from_static(CLI_AGENT));
        (
            url,
            json!({"model":model,"project":project,"request":payload}),
        )
    } else {
        let segment = model.trim();
        if !safe_path_segment(segment) {
            return Err("Failed to build request: invalid gemini model for upstream url path");
        }
        let base = studio_base(policy, credential("base_url"))
            .map_err(|_| "Failed to build request: invalid base URL")?;
        let suffix = if action == Action::Stream {
            "?alt=sse"
        } else {
            ""
        };
        let url = Url::parse(&format!(
            "{}/v1beta/models/{segment}:{}{suffix}",
            base.as_str().trim_end_matches('/'),
            action.method()
        ))
        .map_err(|_| "Failed to build request: invalid base URL")?;
        (url, payload)
    };
    Ok(Wire {
        url,
        headers,
        payload,
    })
}

pub(super) async fn vertex(
    store: &crate::Store,
    account_id: &str,
    fields: &PrivateFields,
    proxy: Option<&crate::proxies::ForwardProxy>,
    model: &str,
    action: Action,
    payload: Value,
) -> Result<Wire, &'static str> {
    let (url, name, key) = super::vertex::target(
        super::vertex::Publisher::Google {
            action,
            cached_location: cached_location(&payload),
        },
        store,
        account_id,
        fields,
        model,
        proxy,
    )
    .await?;
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    headers.insert(name, key);
    Ok(Wire {
        url,
        headers,
        payload,
    })
}

/// Normalize only message parts handled by the pinned Gemini native forwarder.
pub(super) fn normalize(payload: &mut Value) {
    let Some(contents) = payload.get_mut("contents").and_then(Value::as_array_mut) else {
        return;
    };
    contents.retain(|message| !message["parts"].as_array().is_some_and(Vec::is_empty));
    for message in contents {
        let Some(parts) = message.get_mut("parts").and_then(Value::as_array_mut) else {
            continue;
        };
        for part in parts {
            if part["functionCall"].is_object()
                && part["thoughtSignature"]
                    .as_str()
                    .is_none_or(|value| value.trim().is_empty())
            {
                part["thoughtSignature"] = "skip_thought_signature_validator".into();
            }
        }
    }
}

pub(super) fn cached_location(body: &Value) -> Option<&str> {
    body.as_object().and_then(cached_location_fields)
}

pub(super) fn cached_location_fields(body: &serde_json::Map<String, Value>) -> Option<&str> {
    static RESOURCE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^projects/[^/]+/locations/([a-z0-9-]+)/cachedContents/[^/]+$")
            .expect("Vertex cached content resource name")
    });
    [
        body.get("cachedContent"),
        body.get("cached_content"),
        body.get("generateContentRequest")
            .and_then(|req| req.get("cachedContent")),
    ]
    .into_iter()
    .flatten()
    .filter_map(Value::as_str)
    .find_map(|name| {
        RESOURCE
            .captures(name)?
            .get(1)
            .map(|region| region.as_str())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn project_oauth_counts_on_studio_but_generates_on_code_assist() {
        let fields: PrivateFields =
            serde_json::from_value(json!({"credentials":{"project_id":"sample-project"}})).unwrap();
        let input = json!({"contents":[{"parts":[{"text":"sample"}]}]});
        let request = |name: &str| {
            prepare(
                &fields,
                &UpstreamPolicy::default(),
                "gemini-3-flash",
                name.parse()?,
                true,
                "synthetic-access",
                input.clone(),
            )
        };
        let count = request("countTokens").unwrap();
        assert_eq!(
            count.url.as_str(),
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-3-flash:countTokens"
        );
        assert_eq!(count.payload, input);
        assert!(count.headers[header::AUTHORIZATION].is_sensitive());
        assert!(!count.headers.contains_key(header::USER_AGENT));
        let generated = request("generateContent").unwrap();
        assert_eq!(
            generated.url.as_str(),
            "https://cloudcode-pa.googleapis.com/v1internal:streamGenerateContent?alt=sse"
        );
        assert_eq!(generated.payload["request"], input);
        assert!(request("unknown").is_err());
    }
}
