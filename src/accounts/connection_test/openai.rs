use super::*;
use crate::{
    accounts::{dto::PrivateFields, model_forwarding},
    gemini_config::UpstreamPolicy,
};

// Fingerprints select a catalog ID directly. Forwarding rules still apply to it.
pub(in crate::accounts) fn forwarded_model(
    credentials: &super::super::dto::Object,
    selected: &str,
) -> Option<String> {
    let forwarding = models::model_map(credentials.get(model_forwarding::FIELD));
    model_forwarding::resolve(&forwarding, selected).map(str::to_owned)
}

pub(in crate::accounts) fn test_model(
    credentials: &super::super::dto::Object,
    selected: &str,
) -> String {
    let requested = if selected.is_empty() {
        "gpt-5.6-sol"
    } else {
        selected
    };
    if let Some(target) = forwarded_model(credentials, requested) {
        return target;
    }
    let rules = models::model_map(credentials.get("model_mapping"));
    model_forwarding::lookup(&rules, requested)
        .unwrap_or(requested)
        .to_owned()
}

pub(in crate::accounts) const CODEX_RESPONSES: &str =
    "https://chatgpt.com/backend-api/codex/responses";

pub(in crate::accounts) fn oauth_headers(
    id: &str,
    credentials: &super::super::dto::Object,
    compact: bool,
) -> std::result::Result<HeaderMap, &'static str> {
    let field = |key: &str| {
        credentials
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
    };
    if field("auth_mode").eq_ignore_ascii_case("agentIdentity") {
        return Err("This account test mode is not yet supported");
    }
    let access = field("access_token");
    if access.is_empty() {
        return Err("No access token available");
    }
    let mut bearer = header::HeaderValue::from_str(&format!("Bearer {access}"))
        .map_err(|_| "Invalid access token")?;
    bearer.set_sensitive(true);
    let mut headers = if compact {
        compact::headers(id)
    } else {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::CONTENT_TYPE,
            header::HeaderValue::from_static("application/json"),
        );
        headers.insert(
            header::ACCEPT,
            header::HeaderValue::from_static("text/event-stream"),
        );
        headers.insert(
            header::USER_AGENT,
            header::HeaderValue::from_static(concat!("EasyApi/", env!("CARGO_PKG_VERSION"))),
        );
        headers
    };
    headers.remove("openai-beta");
    headers.insert(header::AUTHORIZATION, bearer);
    headers.extend(
        crate::accounts::codex_catalog::account_headers(credentials)
            .ok_or("Invalid Codex account header")?,
    );
    if !field("user_agent").is_empty() {
        headers.insert(
            header::USER_AGENT,
            field("user_agent")
                .parse()
                .map_err(|_| "Invalid User-Agent")?,
        );
    }
    Ok(headers)
}

pub(in crate::accounts) fn codex_payload(model: &str, prompt: &str) -> Value {
    let mut payload = text::payload(Mode::Responses, model, prompt);
    payload["store"] = false.into();
    payload
}

pub(super) fn supports_text_probe(extra: &serde_json::Map<String, Value>, request: &Input) -> bool {
    matches!(request.mode.trim(), "" | "default")
        && request.image_data_url.is_empty()
        && request.audio_data_url.is_empty()
        && super::super::openai_ws::supports_oauth_protection(extra, true)
        && super::super::protection::validate_integrity(Some(extra)).is_ok()
}

fn probe_payload(model: &str, request: &Input) -> std::result::Result<Value, &'static str> {
    let mut body = codex_payload(model, &request.prompt);
    if !request.reasoning_effort.is_null() {
        let effort = request
            .reasoning_effort
            .as_str()
            .filter(|s| crate::accounts::model_names::effort(s))
            .ok_or("Invalid reasoning effort")?;
        body["reasoning"] = json!({"effort":effort});
    }
    Ok(body)
}

// Manual probes have a fixed schema, so compare the entire final wire object
// with the user's selection and authorized account mapping before sending it.
pub(super) fn check_text_wire(
    fields: &PrivateFields,
    request: &Input,
    wire: &[u8],
) -> std::result::Result<(), &'static str> {
    let mapped = test_model(&fields.credentials, &request.model_id);
    let model = crate::accounts::model_names::codex_model(&mapped);
    let expected = probe_payload(model, request)?;
    if serde_json::from_slice::<Value>(wire).ok().as_ref() != Some(&expected) {
        return Err("Account protection rejected the request");
    }
    Ok(())
}

pub(super) fn oauth(
    id: &str,
    fields: &PrivateFields,
    owner: &PrivateFields,
    request: &Input,
) -> std::result::Result<ProbeRequest, &'static str> {
    let compact = request.mode.trim().eq_ignore_ascii_case("compact");
    let mut headers = oauth_headers(id, &owner.credentials, compact)?;
    let mapped = test_model(&fields.credentials, &request.model_id);
    if dispatch::retired(&mapped) {
        return Err("GPT-5.4 and GPT-5.5 model families have been retired");
    }
    let url = CODEX_RESPONSES;
    let (mode, url, payload) = if !compact && mapped.to_ascii_lowercase().starts_with("gpt-image-")
    {
        let upstream = test_model(&fields.credentials, &mapped);
        let (transport, payload) =
            oauth_image::request(&upstream, &request.prompt, fields.extra.as_ref());
        if transport == oauth_image::Transport::Direct {
            headers.insert(
                header::ACCEPT,
                header::HeaderValue::from_static("application/json"),
            );
        }
        (Mode::OAuthImage(transport), transport.url(), payload)
    } else {
        let wire_model = crate::accounts::model_names::codex_model(&mapped);
        let (mode, payload) = if compact {
            let mut payload = compact::payload(wire_model, &request.prompt);
            payload["store"] = false.into();
            (Mode::Compact, payload)
        } else {
            (Mode::Responses, probe_payload(wire_model, request)?)
        };
        (mode, url, payload)
    };
    Ok(ProbeRequest {
        mode,
        model: mapped,
        url: reqwest::Url::parse(url).expect("fixed Codex endpoint"),
        headers,
        payload,
    })
}

pub(super) fn build(
    id: &str,
    fields: &PrivateFields,
    request: &Input,
    key: &str,
    policy: &UpstreamPolicy,
) -> std::result::Result<ProbeRequest, &'static str> {
    let mapped = test_model(&fields.credentials, &request.model_id);
    let model = mapped.as_str();
    let (mode, path, payload) = if request.mode.trim().eq_ignore_ascii_case("compact") {
        (
            Mode::Compact,
            "/responses",
            compact::payload(model, &request.prompt),
        )
    } else if model.to_ascii_lowercase().starts_with("gpt-image-") {
        (
            Mode::Image,
            "/images/generations",
            image::payload(model, &request.prompt, fields.extra.as_ref()),
        )
    } else if crate::accounts::responses_probe::uses_chat(fields.extra.as_ref()) {
        (
            Mode::Chat,
            "/chat/completions",
            text::payload(Mode::Chat, model, &request.prompt),
        )
    } else {
        (
            Mode::Responses,
            "/responses",
            text::payload(Mode::Responses, model, &request.prompt),
        )
    };
    let url = crate::accounts::responses_probe::endpoint(policy, &fields.credentials, path)
        .ok_or("Invalid base URL")?;
    let Some(mut auth) = header::HeaderValue::from_str(&format!("Bearer {key}")).ok() else {
        return Err("Invalid API key");
    };
    let mut headers = if mode == Mode::Compact {
        compact::headers(id)
    } else {
        let mut headers = HeaderMap::new();
        if mode != Mode::Image {
            headers.insert(
                header::ACCEPT,
                header::HeaderValue::from_static("text/event-stream"),
            );
        }
        headers.insert(
            header::CONTENT_TYPE,
            header::HeaderValue::from_static("application/json"),
        );
        headers
    };
    auth.set_sensitive(true);
    headers.insert(header::AUTHORIZATION, auth);
    headers.extend(header_overrides::effective(&fields.credentials));
    Ok(ProbeRequest {
        mode,
        model: model.to_owned(),
        url,
        headers,
        payload,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protected_manual_text_preserves_the_selected_request() {
        let fields: PrivateFields = serde_json::from_value(json!({"credentials":{
            "access_token":"synthetic", "model_mapping":{"alias":"gpt-6.2-sol"}
        }}))
        .unwrap();
        let mut request = Input {
            model_id: "alias".into(),
            mode: "default".into(),
            reasoning_effort: json!("low"),
            ..Default::default()
        };
        let probe = oauth("fixture", &fields, &fields, &request).unwrap();
        let body = probe.payload;
        assert_eq!(body["model"], "gpt-6.2-sol");
        assert_eq!(body["reasoning"]["effort"], "low");
        assert_eq!(body["store"], false);
        assert!(check_text_wire(&fields, &request, body.to_string().as_bytes()).is_ok());
        for key in [
            "model",
            "input",
            "reasoning",
            "instructions",
            "store",
            "stream",
        ] {
            let mut changed = body.clone();
            changed[key] = Value::Null;
            assert!(check_text_wire(&fields, &request, changed.to_string().as_bytes()).is_err());
        }
        request.reasoning_effort = json!(true);
        assert!(oauth("fixture", &fields, &fields, &request).is_err());
    }

    #[test]
    fn manual_text_keeps_unsupported_identity_and_transport_modes_closed() {
        let mut request = Input::default();
        let extra = json!({"request_integrity_mode":"enforce", "codex_fingerprint_mode":"session"});
        assert!(supports_text_probe(extra.as_object().unwrap(), &request));
        for (field, value) in [
            ("codex_fingerprint_seed", json!(uuid::Uuid::new_v4())),
            ("codex_fingerprint_mode", json!("device")),
            ("enable_tls_fingerprint", json!(true)),
            ("proxy_mode", json!("other")),
            ("request_integrity_mode", json!("invalid")),
            ("anti_degrade", json!({"enabled":true, "mode":"mode1"})),
        ] {
            let mut other = extra.clone();
            other[field] = value;
            assert!(!supports_text_probe(other.as_object().unwrap(), &request));
        }
        request.mode = "compact".into();
        assert!(!supports_text_probe(extra.as_object().unwrap(), &request));
    }

    #[test]
    fn compact_oauth_reads_child_model_and_parent_authentication() {
        let child: PrivateFields = serde_json::from_value(json!({"credentials":{
            "model_mapping":{"selected":"gpt-5.3-codex-spark", "drawing":"gpt-image-alias"},
            "model_forwarding":{"gpt-image-alias":"gpt-image-2"},
            "compact_model_mapping":{"selected":"unused"},
            "base_url":"https://fixture.invalid"
        }}))
        .unwrap();
        let mut parent: PrivateFields = serde_json::from_value(json!({"credentials":{
            "access_token":"synthetic-access", "chatgpt_account_id":"synthetic-workspace"
        }}))
        .unwrap();
        let input = Input {
            model_id: "selected".into(),
            mode: "compact".into(),
            prompt: "hello".into(),
            ..Default::default()
        };
        let probe = oauth("child", &child, &parent, &input).unwrap();
        assert_eq!(
            probe.url.as_str(),
            "https://chatgpt.com/backend-api/codex/responses"
        );
        assert_eq!(probe.payload["model"], "gpt-5.3-codex-spark");
        assert_eq!(probe.payload["store"], false);
        assert!(probe.headers[header::AUTHORIZATION] == "Bearer synthetic-access");
        assert!(probe.headers[header::AUTHORIZATION].is_sensitive());
        assert!(probe.headers["chatgpt-account-id"] == "synthetic-workspace");
        let text = oauth(
            "child",
            &child,
            &parent,
            &Input {
                model_id: "selected".into(),
                prompt: "  probe message  ".into(),
                ..Input::default()
            },
        )
        .unwrap();
        assert!(text.mode == Mode::Responses);
        assert_eq!(text.model, "gpt-5.3-codex-spark");
        assert_eq!(
            text.payload["input"][0]["content"][0]["text"],
            "probe message"
        );
        assert_eq!(text.payload["store"], false);
        assert!(!text.headers.contains_key("x-codex-beta-features"));
        let image = oauth(
            "child",
            &child,
            &parent,
            &Input {
                model_id: " drawing ".into(),
                ..Input::default()
            },
        )
        .unwrap();
        assert_eq!(image.model, "gpt-image-alias");
        assert_eq!(image.payload["model"], "gpt-image-2");
        assert!(image.mode == Mode::OAuthImage(oauth_image::Transport::Direct));
        assert_eq!(image.headers[header::ACCEPT], "application/json");
        assert_eq!(image.headers["chatgpt-account-id"], "synthetic-workspace");
        parent.credentials.remove("access_token");
        assert!(matches!(
            oauth("child", &child, &parent, &input),
            Err("No access token available")
        ));
    }
}
