//! Legacy connection-test fixtures. The runtime only needs destination validation.
use super::grok_endpoints::{Surface, endpoint_path};
use super::*;
mod media;
mod search;
mod video;
use crate::{accounts::dto::PrivateFields, gemini_config::UpstreamPolicy};
use chrono::{DateTime, Utc};
use reqwest::Url;
use std::time::SystemTime;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Text,
    Search,
    Image { edit: bool },
    Realtime,
    Video,
    Tts,
    Stt,
}

impl Kind {
    fn path(self) -> &'static str {
        match self {
            Self::Text | Self::Search => "responses",
            Self::Image { edit: true } => "images/edits",
            Self::Image { edit: false } => "images/generations",
            Self::Realtime => "realtime",
            Self::Video => "videos/generations",
            Self::Tts => "tts",
            Self::Stt => "stt",
        }
    }
}
type ProbeResult<T> = std::result::Result<T, &'static str>;

fn endpoint(
    kind: Kind,
    base: &str,
    default: &str,
    oauth: bool,
    policy: &UpstreamPolicy,
) -> Option<Url> {
    let surface = match kind {
        Kind::Text | Kind::Search => Surface::Text,
        Kind::Realtime | Kind::Tts | Kind::Stt => Surface::Voice,
        _ => Surface::Media,
    };
    endpoint_path(surface, kind.path(), base, default, oauth, policy)
}

pub(super) fn mode_model(fields: &PrivateFields, request: &Input) -> ProbeResult<(Kind, String)> {
    let mode = request.mode.trim().to_ascii_lowercase();
    match mode.as_str() {
        "search" => return Ok((Kind::Search, "grok-web-search".into())),
        "tts" => return Ok((Kind::Tts, "grok-voice-tts".into())),
        "stt" => return Ok((Kind::Stt, "grok-voice-stt".into())),
        _ => {}
    }
    let model = match request.model_id.trim() {
        "" if mode == "realtime" => "grok-voice-latest",
        "" if mode == "video" => "grok-imagine-video",
        "" if mode == "image" => "grok-imagine-image",
        "" => "grok-4.5",
        model => model,
    };
    let mapped = mapped_model(fields, model);
    let model = mapped
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(model);
    if mode == "realtime" {
        return Ok((Kind::Realtime, model.into()));
    }
    let lower = model.to_ascii_lowercase();
    let image = matches!(lower.as_str(), "grok-imagine" | "grok-imagine-edit")
        || lower.starts_with("grok-imagine-image");
    if mode == "image" || (!matches!(mode.as_str(), "text" | "video") && image) {
        let model = if model == "grok-imagine" {
            "grok-imagine-image-quality"
        } else {
            model
        };
        return Ok((
            Kind::Image {
                edit: !request.image_data_url.trim().is_empty(),
            },
            model.into(),
        ));
    }
    if mode == "video"
        || mode != "text"
            && (lower.starts_with("grok-imagine-video") || lower.starts_with("grok-video"))
    {
        return Ok((Kind::Video, model.into()));
    }
    Ok((Kind::Text, model.into()))
}

pub(super) fn build(
    kind: &str,
    fields: &PrivateFields,
    request: &Input,
    default: &str,
    policy: &UpstreamPolicy,
) -> std::result::Result<ProbeRequest, &'static str> {
    let (mode, model) = mode_model(fields, request)?;
    let value = |key| {
        fields
            .credentials
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
    };
    let oauth = kind == "oauth";
    let key = if oauth {
        if value("refresh_token").is_empty() {
            return Err("grok oauth refresh token is missing");
        }
        let expires = crate::accounts::refresh::grok::expiry(&fields.credentials);
        if expires.is_none_or(|t| t <= DateTime::<Utc>::from(SystemTime::now()))
            || value("access_token").is_empty()
        {
            return Err("Failed to get Grok access token");
        }
        value("access_token")
    } else {
        if value("api_key").is_empty() {
            return Err("grok api key is missing");
        }
        value("api_key")
    };
    let url =
        endpoint(mode, value("base_url"), default, oauth, policy).ok_or("Invalid Grok base URL")?;
    let mut bearer = header::HeaderValue::from_str(&format!("Bearer {key}"))
        .map_err(|_| "Invalid Grok authorization")?;
    bearer.set_sensitive(true);
    let mut headers = HeaderMap::new();
    headers.insert(header::AUTHORIZATION, bearer);
    if mode != Kind::Stt {
        headers.insert(
            header::CONTENT_TYPE,
            header::HeaderValue::from_static("application/json"),
        );
    }
    headers.insert(
        header::ACCEPT,
        header::HeaderValue::from_static(match mode {
            Kind::Text => "application/json, text/event-stream",
            Kind::Tts => "audio/*, application/json, */*",
            _ => "application/json",
        }),
    );
    headers.insert(
        header::USER_AGENT,
        header::HeaderValue::from_static(concat!("EasyApi/", env!("CARGO_PKG_VERSION"))),
    );
    headers.extend(header_overrides::effective(&fields.credentials));
    let payload = match mode {
        Kind::Search => search::payload(&request.prompt),
        Kind::Text => json!({"model":model,"input":"hi","stream":true}),
        Kind::Image { .. } => {
            json!({"model":model,"prompt":image::prompt(&request.prompt),"n":1,"response_format":"b64_json"})
        }
        Kind::Video => video::payload(&model, &request.prompt),
        Kind::Realtime | Kind::Tts | Kind::Stt => Value::Null,
    };
    Ok(ProbeRequest {
        mode: Mode::Grok(mode),
        model,
        url,
        headers,
        payload,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn text_mode_uses_mapped_model_and_account_pin_without_routing_media_implicitly() {
        let policy: UpstreamPolicy =
            serde_yaml_ng::from_str("enabled: true\nupstream_hosts: [relay.example.test]").unwrap();
        let fields:PrivateFields=serde_json::from_value(json!({"credentials":{
            "api_key":"synthetic","base_url":"https://relay.example.test/custom","model_mapping":{"chosen":"grok-imagine-video"}
        }})).unwrap();
        let mut input = Input {
            model_id: "chosen".into(),
            prompt: "ignored".into(),
            ..Default::default()
        };
        assert!(matches!(
            build("apikey", &fields, &input, "https://api.x.ai/v1", &policy)
                .unwrap()
                .mode,
            Mode::Grok(Kind::Video)
        ));
        input.mode = "text".into();
        let p = build("apikey", &fields, &input, "https://api.x.ai/v1", &policy).unwrap();
        assert_eq!(
            p.url.as_str(),
            "https://relay.example.test/custom/responses"
        );
        assert_eq!(
            p.payload,
            json!({"model":"grok-imagine-video","input":"hi","stream":true})
        );
        assert!(p.headers[header::AUTHORIZATION].is_sensitive());
        assert!(
            endpoint(
                Kind::Text,
                "https://other.example.test/v1",
                "",
                true,
                &policy
            )
            .is_none()
        );
        assert!(endpoint(Kind::Text, "https://api.x.ai/wrong", "", true, &policy).is_none());
        assert_eq!(
            endpoint(
                Kind::Text,
                "",
                "https://us-east-1.api.x.ai/v1",
                true,
                &policy
            )
            .unwrap()
            .as_str(),
            "https://us-east-1.api.x.ai/v1/responses"
        );
    }
}
