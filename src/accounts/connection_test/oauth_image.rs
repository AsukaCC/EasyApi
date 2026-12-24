//! Image generation from the account test modal using the account's OAuth grant.
use super::{compact::Observation, image};
use crate::accounts::{dto::Object, oauth_response};
use serde_json::{Value, json};
use std::collections::HashSet;
use tokio::sync::mpsc::Sender;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Transport {
    Direct,
    Responses,
}

pub(super) fn request(model: &str, prompt: &str, extra: Option<&Object>) -> (Transport, Value) {
    let prompt = image::prompt(prompt);
    let mut options = json!({"model":model});
    if let Some(size) = image::size(extra) {
        options["size"] = size.into();
    }
    if crate::image_request::codex::direct(model) {
        options["prompt"] = prompt.into();
        return (Transport::Direct, options);
    }
    options["type"] = "image_generation".into();
    options["action"] = "generate".into();
    (
        Transport::Responses,
        crate::image_request::codex::tool_request(
            vec![json!({"type":"input_text","text":prompt})],
            options,
        ),
    )
}

struct Image {
    data: String,
    prompt: String,
    format: String,
}

fn string<'a>(node: &'a Value, key: &str) -> &'a str {
    node[key].as_str().unwrap_or("").trim()
}

impl Image {
    fn read(item: &Value, key: &str, default_format: &str) -> Option<Self> {
        let data = string(item, key);
        if data.is_empty() {
            return None;
        }
        let format = match string(item, "output_format") {
            "" => default_format,
            format => format,
        };
        Some(Self {
            data: data.into(),
            prompt: string(item, "revised_prompt").into(),
            format: format.into(),
        })
    }

    fn mime(&self) -> &'static str {
        match self.format.to_ascii_lowercase().as_str() {
            "jpg" | "jpeg" | "image/jpeg" => "image/jpeg",
            "webp" | "image/webp" => "image/webp",
            "gif" | "image/gif" => "image/gif",
            "svg" | "image/svg+xml" => "image/svg+xml",
            _ => "image/png",
        }
    }
}

fn direct(body: &[u8], meter: &mut crate::system_tests::Meter) -> Result<Vec<Image>, String> {
    let root: Value =
        serde_json::from_slice(body).map_err(|_| "Invalid Images API JSON response")?;
    meter.observe(&root, |_| false);
    if !root["error"].is_null() {
        return Err(message(&root["error"], "Image upstream returned an error"));
    }
    let format = string(&root, "output_format");
    let images: Vec<_> = root["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| Image::read(item, "b64_json", format))
        .collect();
    if images.is_empty() {
        return Err("No images returned from Codex Images API".into());
    }
    Ok(images)
}

fn message(node: &Value, default: &str) -> String {
    match string(node, "message") {
        "" => default.into(),
        text => text.into(),
    }
}

fn response_images(
    body: &[u8],
    meter: &mut crate::system_tests::Meter,
) -> Result<Vec<Image>, String> {
    use sha2::{Digest, Sha256};
    let raw = std::str::from_utf8(body).map_err(|_| "Invalid Codex Responses stream")?;
    let mut format = String::new();
    let mut complete = Vec::new();
    let mut fallback = Vec::new();
    let mut seen = HashSet::new();
    let mut error = None;
    let mut refusal = String::new();
    crate::responses_sse::events(raw, |event| {
        if error.is_some() {
            return;
        }
        meter.observe(&event, |_| false);
        let response = &event["response"];
        let meta = string(&response["tools"][0], "output_format");
        if !meta.is_empty() {
            format = meta.into();
        }
        match string(&event, "type") {
            "error" => {
                error = Some(message(
                    &event["error"],
                    &message(&event, "Image upstream returned an error"),
                ))
            }
            "response.failed" => {
                error = Some(message(&response["error"], "Image generation failed"))
            }
            "response.incomplete" => error = Some("Image generation incomplete".into()),
            "response.output_text.delta" => {
                if let Some(delta) = event["delta"].as_str() {
                    refusal.push_str(delta);
                }
            }
            "response.completed" | "response.output_item.done" => {
                let final_event = event["type"] == "response.completed";
                let items = if final_event {
                    response["output"]
                        .as_array()
                        .map(Vec::as_slice)
                        .unwrap_or_default()
                } else {
                    std::slice::from_ref(&event["item"])
                };
                for item in items {
                    if item["type"] == "message" {
                        for part in item["content"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter(|part| part["type"] == "output_text")
                        {
                            refusal.push(' ');
                            refusal.push_str(string(part, "text"));
                        }
                    }
                    if item["type"] != "image_generation_call" {
                        continue;
                    }
                    if let Some(image) = Image::read(item, "result", &format) {
                        if final_event {
                            complete.push(image);
                        } else if seen
                            .insert((image.format.clone(), Sha256::digest(image.data.as_bytes())))
                        {
                            fallback.push(image);
                        }
                    }
                }
            }
            _ => {}
        }
    });
    if let Some(error) = error {
        return Err(error);
    }
    let images = if complete.is_empty() {
        fallback
    } else {
        complete
    };
    if images.is_empty() {
        return Err(if refusal.trim().is_empty() {
            "No images returned from Codex Responses API".into()
        } else {
            refusal
        });
    }
    Ok(images)
}

impl Transport {
    pub fn url(self) -> &'static str {
        match self {
            Self::Direct => "https://chatgpt.com/backend-api/codex/images/generations",
            Self::Responses => "https://chatgpt.com/backend-api/codex/responses",
        }
    }
    pub fn notice(self, payload: &Value) -> String {
        match self {
            Self::Direct => format!(
                "Calling Codex /images/generations; image model: {}\n",
                string(payload, "model")
            ),
            Self::Responses => format!(
                "Calling Codex /responses image tool; driver: {}; image model: {}\n",
                string(payload, "model"),
                string(&payload["tools"][0], "model")
            ),
        }
    }
    pub async fn observe(
        self,
        response: reqwest::Response,
        limit: usize,
        sender: &Sender<Value>,
        echoes_secret: impl Fn(&str) -> bool,
        meter: &mut crate::system_tests::Meter,
    ) -> Observation {
        let status = response.status();
        let limit = if status.is_success() {
            limit
        } else {
            limit.min(2 << 20)
        };
        let body = match oauth_response::read_bytes(response, limit).await {
            Ok(body) => body,
            Err(e) => return Observation::unavailable(e.message()),
        };
        let parsed = if !status.is_success() {
            let root = serde_json::from_slice::<Value>(&body).unwrap_or_default();
            Err(message(
                &root["error"],
                &format!("Image upstream returned {}", status.as_u16()),
            ))
        } else {
            match self {
                Self::Direct => direct(&body, meter),
                Self::Responses => response_images(&body, meter),
            }
        };
        let images = match parsed {
            Ok(images) => images,
            Err(message) => {
                if echoes_secret(&message) {
                    return Observation::unavailable("Image upstream returned an error");
                }
                let safe = crate::monitor_sample(&message);
                return Observation::unavailable(&safe);
            }
        };
        for image in images {
            if echoes_secret(&image.prompt) || echoes_secret(&image.data) {
                return Observation::unavailable("Upstream response contains credentials");
            }
            if !image.prompt.is_empty()
                && sender
                    .send(json!({"type":"content","text":image.prompt}))
                    .await
                    .is_err()
            {
                return Observation::unavailable("Connection closed");
            }
            let mime = image.mime();
            if sender.send(json!({"type":"image","image_url":format!("data:{mime};base64,{}",image.data),"mime_type":mime})).await.is_err() {return Observation::unavailable("Connection closed");}
        }
        Observation::completed()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn responses(body: &[u8]) -> Result<Vec<Image>, String> {
        response_images(body, &mut crate::system_tests::Meter::default())
    }

    #[test]
    fn mapped_models_select_endpoint_and_keep_test_size() {
        let extra = Object::from_iter([("openai_image_size_tiers".into(), json!(["2K"]))]);
        for model in [
            "gpt-image-2",
            "gpt-image-2.6-flare",
            "gpt-image-2.5-sunburst-2026-09-08",
        ] {
            let (transport, payload) = request(model, "draw", Some(&extra));
            assert_eq!(transport, Transport::Direct);
            assert_eq!(
                payload,
                json!({"prompt":"draw","model":model,"size":"1536x1024"})
            );
        }
        let (transport, payload) = request("gpt-image-future", "", Some(&extra));
        assert_eq!(transport, Transport::Responses);
        assert_eq!(
            payload["input"][0]["content"][0]["text"],
            image::DEFAULT_PROMPT
        );
        assert_eq!(
            payload["tools"][0],
            json!({"type":"image_generation","action":"generate","model":"gpt-image-future","size":"1536x1024"})
        );
        assert_eq!(payload["store"], false);
    }

    #[test]
    fn sse_final_output_precedes_deduplicated_fallback_and_errors_take_precedence() {
        let event = r#"data: {"type":"response.output_item.done","item":{"type":"image_generation_call","result":"AQ==","output_format":"webp","revised_prompt":"draw"}}"#;
        let fallback = format!("{event}\n\n{event}\n\ndata: [DONE]\n\n");
        let images = responses(fallback.as_bytes()).unwrap();
        assert_eq!(images.len(), 1);
        assert_eq!(
            (images[0].mime(), images[0].prompt.as_str()),
            ("image/webp", "draw")
        );
        let final_event = r#"data: {"type":"response.completed","response":{"tools":[{"output_format":"jpg"}],"output":[{"type":"image_generation_call","result":"Ag=="}]}}"#;
        let images = responses(format!("{event}\n\n{final_event}\n\n").as_bytes()).unwrap();
        assert_eq!(images.len(), 1);
        assert_eq!(
            (images[0].mime(), images[0].data.as_str()),
            ("image/jpeg", "Ag==")
        );
        assert!(
            responses(format!("{event}\n\ndata: {{\"type\":\"response.failed\"}}\n\n").as_bytes())
                .is_err()
        );
        let mut meter = crate::system_tests::Meter::default();
        let direct_image = direct(br#"{"data":[{"b64_json":"AQ=="}],"output_format":"gif","usage":{"input_tokens":3,"output_tokens":7}}"#, &mut meter).unwrap();
        assert_eq!((meter.input, meter.output), (3, 7));
        assert_eq!(direct_image[0].mime(), "image/gif");
        assert!(
            direct(
                br#"{"data":[{"url":"https://fixture.invalid"}]}"#,
                &mut meter
            )
            .is_err()
        );
    }
}
