//! OAuth image payloads are assembled from the fields accepted by the pinned service.
use super::{Body, Endpoint, ImageRequest, string_field};
use serde_json::{Value, json};

pub(crate) fn direct(model: &str) -> bool {
    matches!(
        model.trim(),
        "gpt-image-1.5"
            | "gpt-image-2"
            | "gpt-image-2.6-flare"
            | "gpt-image-2.6-sunburst"
            | "gpt-image-2.5-flare"
            | "gpt-image-2.5-sunburst"
            | "gpt-image-2.5-flare-2026-09-08"
            | "gpt-image-2.5-sunburst-2026-09-08"
    )
}

pub(crate) const RESPONSES: &str = "/backend-api/codex/responses";

pub(crate) fn fallback_allowed(model: &str, status: u16) -> bool {
    matches!(status, 404 | 405)
        && !matches!(
            model.trim(),
            "gpt-image-2.6-flare" | "gpt-image-2.6-sunburst"
        )
}

pub(crate) fn main_model() -> String {
    let driver = std::env::var("OPENAI_IMAGES_MAIN_MODEL").unwrap_or_default();
    match driver.trim() {
        "" => "gpt-5.6-luna".into(),
        name => name.into(),
    }
}

/// A rejected driver belongs to the service configuration, not the image
/// model selected for the user's bill. Match the quoted driver exactly.
pub(crate) fn driver_rejected(status: u16, message: &str, driver: &str) -> bool {
    if status != 400
        || driver.is_empty()
        || !(message.contains(&format!("'{driver}'")) || message.contains(&format!("\"{driver}\"")))
    {
        return false;
    }
    message
        .to_ascii_lowercase()
        .replace(['_', '-'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .contains("model is not supported when using codex")
}

pub(crate) fn tool_request(content: Vec<Value>, tool: Value) -> Value {
    json!({
        "model":main_model(),"instructions":"","stream":true,"store":false,
        "reasoning":{"effort":"medium","summary":"auto"},"parallel_tool_calls":true,
        "include":["reasoning.encrypted_content"],"tool_choice":{"type":"image_generation"},
        "input":[{"type":"message","role":"user","content":content}], "tools":[tool]
    })
}

fn option(body: &mut Value, key: &str, value: &Value) -> Result<(), &'static str> {
    match key {
        "size" | "quality" | "complexity" | "background" | "output_format" | "moderation"
        | "input_fidelity" | "style" => {
            let text = string_field(Some(value));
            if !text.is_empty() {
                body[key] = text.as_ref().into();
            }
        }
        "output_compression" | "partial_images" | "frame_count" | "frame_duration_ms"
            if !value.is_null() =>
        {
            body[key] = value
                .as_i64()
                .or_else(|| value.as_str()?.trim().parse().ok())
                .or_else(|| {
                    value
                        .as_f64()
                        .filter(|n| {
                            (-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0).contains(n)
                        })
                        .map(|n| n as i64)
                })
                .ok_or("invalid integer image option")?
                .into();
        }
        "svg" if !value.is_null() => {
            let mut svg = json!({"model":value["model"].as_str().unwrap_or("")});
            if value["reasoning"].is_object() {
                svg["reasoning"] = json!({});
                if let Some(effort) = value["reasoning"]["effort"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                {
                    svg["reasoning"]["effort"] = effort.into();
                }
            }
            body[key] = svg;
        }
        _ => (),
    }
    Ok(())
}

impl ImageRequest {
    pub(crate) fn responses_body(&self, model: &str) -> Result<Value, &'static str> {
        let mut options = self.codex_body(model)?;
        if ["markup", "svg", "frame_count", "frame_duration_ms"]
            .iter()
            .any(|k| !options[k].is_null())
        {
            return Err(
                "markup, SVG author options and GIF frame controls require the native Images endpoint",
            );
        }
        let mut content = vec![json!({"type":"input_text","text":self.prompt.trim()})];
        let tool = options
            .as_object_mut()
            .expect("codex_body builds an object");
        if let Some(Value::Array(images)) = tool.remove("images") {
            for mut image in images {
                image["type"] = "input_image".into();
                content.push(image);
            }
        }
        if let Some(mask) = tool.remove("mask") {
            tool.insert("input_image_mask".into(), mask);
        }
        for key in ["input_fidelity", "stream", "prompt"] {
            tool.remove(key);
        }
        tool.insert("type".into(), "image_generation".into());
        tool.insert(
            "action".into(),
            if self.endpoint == Endpoint::Edits {
                "edit"
            } else {
                "generate"
            }
            .into(),
        );
        Ok(tool_request(content, options))
    }

    pub(crate) fn codex_body(&self, model: &str) -> Result<Value, &'static str> {
        if self.prompt.trim().is_empty() {
            return Err("prompt is required");
        }
        let mut payload = json!({"model":model, "prompt":self.prompt});
        if self.count > 1 {
            payload["n"] = self.count.into();
        }
        if self.stream {
            payload["stream"] = true.into();
        }
        let mut images = Vec::new();
        match &self.body {
            Body::Json(obj) => {
                if let Some(prompt) = obj.get("prompt").and_then(Value::as_str) {
                    payload["prompt"] = prompt.into();
                }
                for (k, v) in obj {
                    option(&mut payload, k, v)?;
                }
                if self.endpoint == Endpoint::Edits {
                    for img in obj
                        .get("images")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                    {
                        let url = string_field(img.get("image_url"));
                        if !url.is_empty() {
                            images.push(json!({"image_url":url}));
                        }
                    }
                    for role in ["mask", "markup"] {
                        let url = string_field(obj.get(role).and_then(|v| v.get("image_url")));
                        if !url.is_empty() {
                            payload[role] = json!({"image_url":url});
                        }
                    }
                }
            }
            Body::Form(parts) => {
                for part in parts {
                    if let Some(role) = part.audit_role.filter(|_| self.endpoint == Endpoint::Edits)
                    {
                        let media = part.upload_media().ok_or("image upload is empty")?;
                        let item = json!({"image_url":media.url()});
                        if role == "image" {
                            images.push(item);
                        } else {
                            payload[role] = item;
                        }
                    } else if let Some(key) = part.control.as_deref()
                        && (key == "size" || super::NATIVE_OPTIONS.contains(&key))
                    {
                        let value = if key == "svg" {
                            serde_json::from_slice(&part.data)
                                .map_err(|_| "invalid svg field value")?
                        } else {
                            Value::String(String::from_utf8_lossy(&part.data).into_owned())
                        };
                        option(&mut payload, key, &value)?;
                    }
                }
            }
        }
        if self.endpoint == Endpoint::Edits {
            if images.is_empty() {
                return Err("image input is required");
            }
            payload["images"] = Value::Array(images);
        }
        Ok(payload)
    }
}
