//! Grok video creation uses the same moderation inputs as Grok Images. Its
//! forwarding and billing fields differ, including for multipart requests.
use super::{Body, Endpoint, ImageRequest, WireBody};
use axum::body::Bytes;
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Operation {
    Generate,
    Edit,
    Extend,
}
impl Operation {
    pub(crate) fn from_path(path: &str) -> Option<Self> {
        match path.strip_prefix("/v1").unwrap_or(path) {
            "/videos" | "/videos/generations" => Some(Self::Generate),
            "/videos/edits" => Some(Self::Edit),
            "/videos/extensions" => Some(Self::Extend),
            _ => None,
        }
    }
    pub(crate) fn path(self) -> &'static str {
        match self {
            Self::Generate => "/v1/videos/generations",
            Self::Edit => "/v1/videos/edits",
            Self::Extend => "/v1/videos/extensions",
        }
    }
}

pub(crate) struct Video {
    pub operation: Operation,
    pub resolution: &'static str,
    pub seconds: i64,
    content_type: String,
    // The fixed gateway only rewrites JSON. Keep the original multipart bytes and boundary.
    form: Option<Bytes>,
}
impl ImageRequest {
    pub(crate) async fn read_video(
        operation: Operation,
        mime: &str,
        body: Bytes,
    ) -> Result<Self, String> {
        let mut req = Self::read_grok(Endpoint::Generations, mime, body.clone()).await?;
        let (res, seconds, form) = match &req.body {
            Body::Json(obj) => (
                obj.get("resolution").and_then(Value::as_str),
                obj.get("duration").and_then(number_seconds),
                None,
            ),
            Body::Form(parts) => {
                let fields = |name: &'static str| {
                    parts
                        .iter()
                        .rev()
                        .filter(move |p| p.control.as_deref() == Some(name))
                        .filter_map(|p| std::str::from_utf8(&p.data).ok().map(str::trim))
                };
                (
                    fields("resolution").next(),
                    fields("duration").find_map(|v| v.parse().ok()),
                    Some(body),
                )
            }
        };
        let resolution = crate::groups::video_resolution(res.unwrap_or("")).unwrap_or("480p");
        req.video = Some(Video {
            operation,
            resolution,
            seconds: duration(seconds.unwrap_or(0)),
            content_type: mime.into(),
            form,
        });
        Ok(req)
    }
    pub(crate) fn media_path(&self) -> &'static str {
        self.video
            .as_ref()
            .map_or_else(|| self.endpoint.path(), |v| v.operation.path())
    }
    pub(super) fn video_wire(&self, video: &Video, mapped: &str) -> Result<WireBody, &'static str> {
        let bytes = if let Some(form) = &video.form {
            form.clone()
        } else {
            let Body::Json(original) = &self.body else {
                return Err("invalid video request");
            };
            let mut obj = original.clone();
            if video.operation == Operation::Generate {
                for key in ["image", "images", "reference_images"] {
                    if let Some(item) = obj.get_mut(key) {
                        for v in item.as_array_mut().into_iter().flatten() {
                            super::grok::canonical(v, false);
                        }
                        if !item.is_array() {
                            super::grok::canonical(item, false);
                        }
                    }
                }
            }
            obj.insert("model".into(), mapped.into());
            serde_json::to_vec(&obj)
                .map_err(|_| "failed to encode video request")?
                .into()
        };
        Ok(WireBody {
            bytes,
            content_type: if video.content_type.trim().is_empty() {
                "application/json".into()
            } else {
                video.content_type.clone()
            },
        })
    }
}
pub(crate) fn number_seconds(value: &Value) -> Option<i64> {
    let number = value.as_number()?;
    use num_traits::ToPrimitive;
    number
        .as_str()
        .parse::<bigdecimal::BigDecimal>()
        .ok()?
        .to_i64()
}
pub(crate) fn duration(value: i64) -> i64 {
    if value <= 0 { 8 } else { value.min(15) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[tokio::test]
    async fn generation_normalizes_references_and_preserves_request_duration() {
        let input = json!({"model":"grok-imagine-video-1.5","resolution":"full_hd","duration":32,"image":{"image_url":"synthetic","detail":"low"},"size":"fixture"});
        let req = ImageRequest::read_video(
            Operation::Generate,
            "application/json",
            input.to_string().into(),
        )
        .await
        .unwrap();
        let video = req.video.as_ref().unwrap();
        assert_eq!((video.resolution, video.seconds), ("1080p", 15));
        let wire = req.grok_wire("routed").unwrap();
        let body: Value = serde_json::from_slice(&wire.bytes).unwrap();
        assert_eq!(
            body,
            json!({"model":"routed","resolution":"full_hd","duration":32,"image":{"url":"synthetic","detail":"low"},"size":"fixture"})
        );
    }

    #[tokio::test]
    async fn video_form_keeps_boundary_and_bytes() {
        let form=Bytes::from_static(b"--x\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\ngrok-video\r\n--x\r\nContent-Disposition: form-data; name=\"duration\"\r\n\r\n5\r\n--x--\r\n");
        let mime = "multipart/form-data; boundary=x";
        let req = ImageRequest::read_video(Operation::Edit, mime, form.clone())
            .await
            .unwrap();
        let video = req.video.as_ref().unwrap();
        assert_eq!((video.resolution, video.seconds), ("480p", 5));
        let wire = req.grok_wire("account-model").unwrap();
        assert_eq!(wire.content_type, mime);
        assert_eq!(wire.bytes, form);
    }
}
