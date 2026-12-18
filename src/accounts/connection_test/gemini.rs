use super::{Input, Mode, ProbeRequest, image};
use crate::accounts::gemini_request::{self, Action};
use crate::{accounts::dto::PrivateFields, gemini_config::UpstreamPolicy};
use serde_json::{Value, json};
use tokio::sync::mpsc::Sender;

pub(super) fn build(
    fields: &PrivateFields,
    request: &Input,
    key: &str,
    oauth: bool,
    policy: &UpstreamPolicy,
) -> Result<ProbeRequest, &'static str> {
    let cred = |name: &str| {
        fields
            .credentials
            .get(name)
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
    };
    let requested = match request.model_id.as_str() {
        "" if oauth && cred("oauth_type") == "google_one" => "gemini-2.5-flash",
        "" => "gemini-3.5-flash",
        model => model,
    };
    let model = if oauth {
        requested
    } else {
        mapped_model(fields, requested)
    };
    let wire = gemini_request::prepare(
        fields,
        policy,
        model,
        Action::Stream,
        oauth,
        key,
        payload(model, request),
    )?;
    Ok(ProbeRequest {
        mode: Mode::Gemini,
        model: model.into(),
        url: wire.url,
        headers: wire.headers,
        payload: wire.payload,
    })
}

fn mapped_model<'a>(fields: &'a PrivateFields, requested: &'a str) -> &'a str {
    fields
        .credentials
        .get("model_mapping")
        .and_then(|m| m.get(requested))
        .and_then(Value::as_str)
        .unwrap_or(requested)
}
fn payload(model: &str, request: &Input) -> Value {
    let image = crate::image_request::gemini::image_model(model);
    let prompt = match request.prompt.trim() {
        "" if image => image::DEFAULT_PROMPT,
        "" => "hi",
        supplied => supplied,
    };
    let mut payload = json!({"contents":[{"role":"user","parts":[{"text":prompt}]}]});
    if image {
        payload["generationConfig"] =
            json!({"responseModalities":["TEXT","IMAGE"], "imageConfig":{"aspectRatio":"1:1"}});
    } else {
        payload["systemInstruction"] =
            json!({"parts":[{"text":"You are a helpful AI assistant."}]});
    }
    payload
}
pub(super) async fn vertex(
    store: &crate::Store,
    id: &str,
    fields: &PrivateFields,
    request: &Input,
    proxy: Option<&crate::proxies::ForwardProxy>,
) -> Result<ProbeRequest, &'static str> {
    let requested = if request.model_id.is_empty() {
        "gemini-3.5-flash"
    } else {
        &request.model_id
    };
    let model = mapped_model(fields, requested);
    let body = payload(model, request);
    let wire =
        gemini_request::vertex(store, id, fields, proxy, model, Action::Stream, body).await?;
    Ok(ProbeRequest {
        mode: Mode::Gemini,
        model: model.into(),
        url: wire.url,
        headers: wire.headers,
        payload: wire.payload,
    })
}

pub(super) async fn event(data: &Value, sender: &Sender<Value>) -> Result<bool, &'static str> {
    let data = data
        .get("response")
        .filter(|v| v.is_object())
        .unwrap_or(data);
    let candidate = &data["candidates"][0];
    for part in candidate["content"]["parts"]
        .as_array()
        .into_iter()
        .flatten()
    {
        if let Some(text) = part["text"].as_str().filter(|s| !s.is_empty()) {
            sender
                .send(json!({"type":"content","text":text}))
                .await
                .map_err(|_| "Connection closed")?;
        }
        let inline = &part["inlineData"];
        if let Some(mime) = inline["mimeType"]
            .as_str()
            .filter(|s| s.to_ascii_lowercase().starts_with("image/"))
            && let Some(encoded) = inline["data"].as_str().filter(|s| !s.is_empty())
        {
            sender.send(json!({"type":"image","mime_type":mime,"image_url":format!("data:{mime};base64,{encoded}")})).await.map_err(|_|"Connection closed")?;
        }
    }
    if candidate["finishReason"]
        .as_str()
        .is_some_and(|s| !s.is_empty())
    {
        return Ok(true);
    }
    if data["error"].is_object() {
        return Err("Gemini API returned an error");
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn vertex_api_key_maps_image_model_and_ignores_custom_base() {
        let dir = tempfile::tempdir().unwrap();
        let store = crate::Store::open(&dir.path().join("app.sqlite"))
            .await
            .unwrap();
        let fields:PrivateFields=serde_json::from_value(json!({"credentials":{
            "auth_mode":"apikey","api_key":" fixture ","base_url":"https://unused.example.test",
            "location":"eu","project_id":"example","model_mapping":{"alias":"gemini-3.1-flash-image"}
        }})).unwrap();
        let request = Input {
            model_id: "alias".into(),
            ..Default::default()
        };
        let wire = vertex(&store, "fixture", &fields, &request, None)
            .await
            .unwrap();
        assert_eq!(
            wire.url.as_str(),
            "https://aiplatform.eu.rep.googleapis.com/v1/projects/example/locations/eu/publishers/google/models/gemini-3.1-flash-image:streamGenerateContent?alt=sse"
        );
        assert_eq!(wire.model, "gemini-3.1-flash-image");
        assert!(wire.headers["x-goog-api-key"].is_sensitive());
        assert_eq!(wire.headers["x-goog-api-key"], "fixture");
        assert!(!wire.headers.contains_key("authorization"));
        assert_eq!(
            wire.payload["generationConfig"]["responseModalities"],
            json!(["TEXT", "IMAGE"])
        );
    }

    #[test]
    fn project_oauth_uses_code_assist_and_keeps_the_requested_model() {
        let fields: PrivateFields = serde_json::from_value(json!({"credentials":{
            "base_url":"https://unused.example.test",
            "project_id":" fixture-project ","oauth_type":"google_one",
            "model_mapping":{"gemini-2.5-flash":"ignored"}
        },"extra":null,"notes":null}))
        .unwrap();
        let wire = build(
            &fields,
            &Input::default(),
            "fixture-access",
            true,
            &UpstreamPolicy::default(),
        )
        .unwrap();
        assert_eq!(wire.model, "gemini-2.5-flash");
        assert_eq!(
            wire.url.as_str(),
            "https://cloudcode-pa.googleapis.com/v1internal:streamGenerateContent?alt=sse"
        );
        assert_eq!(
            wire.headers["user-agent"],
            "GeminiCLI/0.1.5 (Windows; AMD64)"
        );
        assert_eq!(wire.payload["project"], "fixture-project");
        assert_eq!(wire.payload["model"], wire.model);
        assert_eq!(
            wire.payload["request"]["contents"][0]["parts"][0]["text"],
            "hi"
        );
        assert!(wire.headers["authorization"].is_sensitive());
        assert!(!wire.headers.contains_key("x-goog-api-key"));
    }
}
