//! xAI accepts URL and file references in different shapes on the Images API.
use super::{Body, Endpoint, ImageRequest, Media, WireBody, multipart, string_field};
use axum::body::Bytes;
use serde_json::{Map, Value, json};

pub(crate) fn model(name: &str) -> &str {
    match name.trim() {
        "grok-imagine" => "grok-imagine-image-quality",
        other => other,
    }
}

fn url(item: &Value) -> Option<&str> {
    [
        item.as_str(),
        item["url"].as_str(),
        item["image_url"].as_str(),
        item["image_url"]["url"].as_str(),
    ]
    .into_iter()
    .flatten()
    .map(str::trim)
    .find(|s| !s.is_empty())
}

fn refs(body: &Map<String, Value>) -> impl Iterator<Item = &str> {
    ["image", "images", "reference_images"]
        .into_iter()
        .filter_map(|k| body.get(k))
        .flat_map(|v| {
            v.as_array()
                .map(Vec::as_slice)
                .unwrap_or_else(|| std::slice::from_ref(v))
        })
        .filter_map(url)
}

pub(super) fn canonical(item: &mut Value, replace: bool) {
    if replace && let Some(s) = url(item) {
        *item = json!({"type":"image_url","url":s});
        return;
    }
    if let Some(obj) = item.as_object_mut()
        && let Some(legacy) = obj.remove("image_url")
        && obj
            .get("url")
            .and_then(Value::as_str)
            .is_none_or(|s| s.trim().is_empty())
    {
        obj.insert("url".into(), legacy);
    }
}

fn field(part: &multipart::Part) -> Option<&str> {
    std::str::from_utf8(&part.data)
        .ok()
        .map(str::trim)
        .filter(|v| !v.is_empty())
}

impl ImageRequest {
    pub(crate) async fn read_grok(
        endpoint: Endpoint,
        content_type: &str,
        body: Bytes,
    ) -> Result<Self, String> {
        let mut req = Self::new(endpoint);
        req.grok = true;
        if body.is_empty() {
            return Err("Request body is empty".into());
        }
        if let Ok(object) = serde_json::from_slice::<Map<String, Value>>(&body) {
            req.model = string_field(object.get("model")).into_owned();
            req.prompt = string_field(object.get("prompt")).into_owned();
            req.size = string_field(object.get("size")).into_owned();
            if let Some(n) = object.get("n").and_then(Value::as_number) {
                req.count = n
                    .as_i64()
                    .or_else(|| n.as_f64().map(|v| v as i64))
                    .unwrap_or(1)
                    .max(1) as u64;
            }
            req.body = Body::Json(object);
        } else if let Ok(boundary) = multer::parse_boundary(content_type) {
            req.body = Body::Form(multipart::read(&mut req, body, boundary).await?);
        }
        if req.model.is_empty() {
            return Err("model is required".into());
        }
        Ok(req)
    }

    pub(super) fn grok_media(&self) -> Vec<Media<'_>> {
        let mut media = Vec::new();
        match &self.body {
            Body::Json(obj) => {
                media.extend(
                    refs(obj)
                        .chain(obj.get("mask").and_then(url))
                        .map(|s| Media::Url(s.into())),
                );
            }
            Body::Form(parts) => {
                media.extend(
                    parts
                        .iter()
                        .filter(|p| matches!(p.control.as_deref(), Some("image" | "image_url")))
                        .filter_map(field)
                        .map(|s| Media::Url(s.into())),
                );
                media.extend(
                    parts
                        .iter()
                        .filter(|p| p.audit_role == Some("image"))
                        .filter_map(multipart::Part::audit_media),
                );
                if let Some(s) = parts
                    .iter()
                    .rev()
                    .find(|p| matches!(p.control.as_deref(), Some("mask" | "mask_image_url")))
                    .and_then(field)
                {
                    media.push(Media::Url(s.into()));
                }
                media.extend(
                    parts
                        .iter()
                        .rev()
                        .find(|p| p.audit_role == Some("mask"))
                        .and_then(multipart::Part::audit_media),
                );
            }
        }
        media
    }

    pub(crate) fn grok_wire(&self, mapped: &str) -> Result<WireBody, &'static str> {
        if let Some(video) = &self.video {
            return self.video_wire(video, mapped);
        }
        const TOO_MANY: &str = "a maximum of 3 source images is supported for image edits";
        let mut obj = match &self.body {
            Body::Json(original) => {
                let mut obj = original.clone();
                if self.endpoint == Endpoint::Edits {
                    if refs(original).count() > 3 {
                        return Err(TOO_MANY);
                    }
                    for name in ["image", "images", "mask"] {
                        if let Some(item) = obj.get_mut(name) {
                            if let Some(items) = item.as_array_mut() {
                                let replace = items.iter().all(|v| url(v).is_some());
                                for item in items {
                                    canonical(item, replace);
                                }
                            } else {
                                canonical(item, true);
                            }
                        }
                    }
                }
                obj
            }
            Body::Form(parts) if self.endpoint == Endpoint::Generations => {
                return Ok(multipart::rewrite(parts, None));
            }
            Body::Form(parts) => {
                let mut obj = Map::new();
                if !self.prompt.is_empty() {
                    obj.insert("prompt".into(), self.prompt.clone().into());
                }
                if self.count > 1 {
                    obj.insert("n".into(), self.count.into());
                }
                let urls = parts
                    .iter()
                    .filter(|p| matches!(p.control.as_deref(), Some("image" | "image_url")))
                    .filter_map(field);
                let files = parts.iter().filter(|p| p.audit_role == Some("image"));
                if urls.clone().count() + files.clone().count() > 3 {
                    return Err(TOO_MANY);
                }
                let image = |s: &str| json!({"url":s,"type":"image_url"});
                let mut images: Vec<_> = urls.map(image).collect();
                for file in files {
                    images.push(image(
                        &file.upload_media().ok_or("image upload is empty")?.url(),
                    ));
                }
                if let Some(first) = images.first() {
                    obj.insert("image".into(), first.clone());
                }
                if images.len() > 1 {
                    obj.insert("images".into(), images.into());
                }
                if let Some(file) = parts.iter().rev().find(|p| p.audit_role == Some("mask")) {
                    obj.insert(
                        "mask".into(),
                        image(&file.upload_media().ok_or("mask upload is empty")?.url()),
                    );
                } else if let Some(s) = parts
                    .iter()
                    .rev()
                    .find(|p| matches!(p.control.as_deref(), Some("mask" | "mask_image_url")))
                    .and_then(field)
                {
                    obj.insert("mask".into(), image(s));
                }
                obj
            }
        };
        obj.remove("size");
        obj.insert("model".into(), mapped.into());
        Ok(WireBody {
            content_type: "application/json".into(),
            bytes: serde_json::to_vec(&obj)
                .map_err(|_| "failed to encode image request")?
                .into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn edit_preserves_billing_size_and_audits_all_input_shapes() {
        let doc = json!({"model":"grok-imagine","prompt":"test","size":"4K","image":{"image_url":{"url":"https://example.invalid/a"}},
            "images":["https://example.invalid/b"],"reference_images":["https://example.invalid/c"],"mask":{"url":"https://example.invalid/m"}});
        let req =
            ImageRequest::read_grok(Endpoint::Edits, "application/json", doc.to_string().into())
                .await
                .unwrap();
        assert_eq!(req.grok_media().len(), 4);
        assert_eq!(req.size, "4K");
        let wire = req.grok_wire(model(&req.model)).unwrap();
        let body: Value = serde_json::from_slice(&wire.bytes).unwrap();
        assert_eq!(body["model"], "grok-imagine-image-quality");
        assert_eq!(body["image"]["url"], "https://example.invalid/a");
        assert_eq!(body["images"][0]["type"], "image_url");
        assert!(body.get("size").is_none());
        let mut over = doc;
        over["reference_images"] = json!(["one", "two"]);
        let req =
            ImageRequest::read_grok(Endpoint::Edits, "application/json", over.to_string().into())
                .await
                .unwrap();
        assert!(req.grok_wire("mapped").is_err());
    }

    #[tokio::test]
    async fn multipart_edit_combines_url_with_upload_and_prefers_uploaded_mask() {
        let form = concat!(
            "--x\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\ngrok-imagine\r\n",
            "--x\r\nContent-Disposition: form-data; name=\"image_url\"\r\n\r\nhttps://example.invalid/a\r\n",
            "--x\r\nContent-Disposition: form-data; name=\"image[]\"; filename=\"b.png\"\r\nContent-Type: image/png\r\n\r\nabc\r\n",
            "--x\r\nContent-Disposition: form-data; name=\"mask_image_url\"\r\n\r\nhttps://example.invalid/m\r\n",
            "--x\r\nContent-Disposition: form-data; name=\"mask\"; filename=\"m.png\"\r\nContent-Type: image/png\r\n\r\nm\r\n--x--\r\n"
        );
        let req = ImageRequest::read_grok(
            Endpoint::Edits,
            "multipart/form-data; boundary=x",
            Bytes::from_static(form.as_bytes()),
        )
        .await
        .unwrap();
        let body: Value = serde_json::from_slice(&req.grok_wire("mapped").unwrap().bytes).unwrap();
        assert_eq!(req.grok_media().len(), 4);
        assert_eq!(body["image"]["url"], "https://example.invalid/a");
        assert_eq!(body["images"][1]["url"], "data:image/png;base64,YWJj");
        assert_eq!(body["mask"]["url"], "data:image/png;base64,bQ==");
    }
}
