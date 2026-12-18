//! OpenAI-compatible Images request bodies. The caller authenticates the key,
//! bounds the whole body, resolves the model and reserves funds before sending.
pub(crate) mod codex;
pub(crate) mod gemini;
pub(crate) mod grok;
mod moderation;
pub(crate) mod video;
pub(crate) use moderation::{Media, select_media};
mod multipart;
pub mod output;
use axum::body::Bytes;
use serde_json::{Map, Value};
use std::borrow::Cow;

const NATIVE_OPTIONS: &[&str] = &[
    "quality",
    "complexity",
    "background",
    "output_format",
    "moderation",
    "input_fidelity",
    "style",
    "output_compression",
    "partial_images",
    "frame_count",
    "frame_duration_ms",
    "svg",
    "markup",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Endpoint {
    Generations,
    Edits,
}

impl Endpoint {
    pub(crate) fn codex_path(self) -> &'static str {
        match self {
            Self::Generations => "/backend-api/codex/images/generations",
            Self::Edits => "/backend-api/codex/images/edits",
        }
    }

    pub fn path(self) -> &'static str {
        match self {
            Self::Generations => "/v1/images/generations",
            Self::Edits => "/v1/images/edits",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Capability {
    Basic,
    Native,
    ApiKey,
}

enum Body {
    Json(Map<String, Value>),
    Form(Vec<multipart::Part>),
}

pub struct ImageRequest {
    pub endpoint: Endpoint,
    pub model: String,
    pub size: String,
    pub count: u64,
    pub stream: bool,
    pub prompt: String,
    pub(crate) response_format: String,
    pub(crate) grok: bool,
    pub(crate) video: Option<video::Video>,
    native_options: bool,
    explicit_model: bool,
    mask: bool,
    body: Body,
}

pub struct WireBody {
    pub content_type: String,
    pub bytes: Bytes,
}

pub fn native_model(model: &str) -> bool {
    let model = model.trim().to_ascii_lowercase();
    model.starts_with("gpt-image-")
        || matches!(model.as_str(), "grok-imagine" | "grok-imagine-edit")
        || model.starts_with("grok-imagine-image")
}

pub(crate) fn compatible_model(model: &str) -> bool {
    native_model(model) || gemini_model(model)
}

fn gemini_model(model: &str) -> bool {
    let model = model.trim().to_ascii_lowercase();
    model.starts_with("gemini-") && (model.ends_with("-image") || model.contains("-image-"))
}

fn string_field(v: Option<&Value>) -> Cow<'_, str> {
    match v {
        Some(Value::String(s)) => Cow::Borrowed(s.trim()),
        None | Some(Value::Null) => Cow::Borrowed(""),
        Some(v) => Cow::Owned(v.to_string()),
    }
}

fn valid_svg(v: &Value) -> bool {
    let string = |v: Option<&Value>| v.is_none_or(|v| v.is_null() || v.is_string());
    v.is_null()
        || v.is_object()
            && string(v.get("model"))
            && v.get("reasoning")
                .is_none_or(|r| r.is_null() || r.is_object() && string(r.get("effort")))
}

impl ImageRequest {
    fn new(endpoint: Endpoint) -> Self {
        Self {
            endpoint,
            model: String::new(),
            count: 1,
            stream: false,
            size: String::new(),
            prompt: String::new(),
            response_format: String::new(),
            grok: false,
            video: None,
            native_options: false,
            explicit_model: false,
            mask: false,
            body: Body::Json(Map::new()),
        }
    }

    /// The model can still be a public model alias here.
    pub async fn read(endpoint: Endpoint, content_type: &str, body: Bytes) -> Result<Self, String> {
        let mut req = Self::new(endpoint);
        match multer::parse_boundary(content_type) {
            Ok(boundary) if !boundary.trim().is_empty() => {
                req.body = Body::Form(multipart::read(&mut req, body, boundary).await?);
            }
            Ok(_) | Err(multer::Error::NoBoundary) => {
                return Err("multipart boundary is required".into());
            }
            Err(_) => {
                if body.is_empty() {
                    return Err("request body is empty".into());
                }
                let object: Map<String, Value> =
                    serde_json::from_slice(&body).map_err(|_| "failed to parse request body")?;
                return Self::json(endpoint, object);
            }
        }
        Ok(req.with_defaults())
    }

    pub fn json(endpoint: Endpoint, object: Map<String, Value>) -> Result<Self, String> {
        let mut req = Self::new(endpoint);
        req.read_json(&object)?;
        req.body = Body::Json(object);
        Ok(req.with_defaults())
    }

    fn with_defaults(mut self) -> Self {
        self.explicit_model = !self.model.is_empty();
        if !self.explicit_model {
            self.model = "gpt-image-2".into();
        }
        self
    }

    fn read_json(&mut self, body: &Map<String, Value>) -> Result<(), String> {
        self.model = string_field(body.get("model")).into_owned();
        self.prompt = string_field(body.get("prompt")).into_owned();
        self.size = string_field(body.get("size")).into_owned();
        self.response_format = string_field(body.get("response_format")).to_ascii_lowercase();
        if let Some(value) = body.get("stream") {
            self.stream = value.as_bool().ok_or("invalid stream field type")?;
        }
        if let Some(value) = body.get("n") {
            let number = value.as_number().ok_or("invalid n field type")?;
            // gjson.Int truncates fractional JSON numbers. Keep exact integral
            // counts on the i64 path, including those beyond binary64 precision.
            let count = number.as_i64().or_else(|| {
                let n = number.as_f64()?;
                (1.0..9_223_372_036_854_775_808.0)
                    .contains(&n)
                    .then_some(n as i64)
            });
            self.count = count.filter(|&n| n > 0).ok_or("n must be greater than 0")? as u64;
        }
        for name in ["output_compression", "partial_images"] {
            if body.get(name).is_some_and(|v| !v.is_number()) {
                return Err(format!("invalid {name} field type"));
            }
        }
        for name in ["frame_count", "frame_duration_ms"] {
            if body
                .get(name)
                .is_some_and(|v| !v.is_null() && v.as_i64().is_none())
            {
                return Err(format!("invalid {name} field value"));
            }
        }
        if body.get("svg").is_some_and(|v| !valid_svg(v)) {
            return Err("invalid svg field value".into());
        }
        self.mask = body.contains_key("mask");
        self.native_options = NATIVE_OPTIONS.iter().any(|k| body.contains_key(*k));
        if self.endpoint == Endpoint::Edits {
            let mut input = false;
            if let Some(images) = body.get("images") {
                for image in images.as_array().ok_or("invalid images field type")? {
                    if !string_field(image.get("image_url")).is_empty() {
                        input = true;
                    } else if image.get("file_id").is_some() {
                        return Err(
                            "images[].file_id is not supported (use images[].image_url instead)"
                                .into(),
                        );
                    }
                }
            }
            if body.get("mask").and_then(|v| v.get("file_id")).is_some() {
                return Err("mask.file_id is not supported (use mask.image_url instead)".into());
            }
            if let Some(markup) = body.get("markup").filter(|v| !v.is_null()) {
                if !markup.is_object() {
                    return Err("invalid markup field type".into());
                }
                if markup.get("file_id").is_some() {
                    return Err(
                        "markup.file_id is not supported (use markup.image_url instead)".into(),
                    );
                }
                if string_field(markup.get("image_url")).is_empty() {
                    return Err("markup.image_url is required".into());
                }
            }
            if !input {
                return Err("images[].image_url is required".into());
            }
        }
        Ok(())
    }

    pub fn capability(&self, model: &str) -> Result<Capability, &'static str> {
        if gemini_model(model) || gemini_model(&self.model) && native_model(model) {
            return Ok(Capability::ApiKey);
        }
        if !native_model(model) {
            return Err("images endpoint requires an image model");
        }
        let basic = !self.explicit_model
            && self.size.is_empty()
            && !self.stream
            && self.count == 1
            && !self.mask
            && !self.native_options
            && model.trim().to_ascii_lowercase().starts_with("gpt-image-")
            && (self.endpoint == Endpoint::Generations || matches!(self.body, Body::Form(_)))
            && matches!(self.response_format.as_str(), "" | "b64_json");
        Ok(if basic {
            Capability::Basic
        } else {
            Capability::Native
        })
    }

    /// Re-encode only after routing, so aliases in uploaded forms work too.
    pub fn into_wire(self, mapped_model: &str) -> Result<WireBody, &'static str> {
        self.wire(mapped_model)
    }
    pub(crate) fn wire(&self, mapped_model: &str) -> Result<WireBody, &'static str> {
        self.capability(mapped_model)?;
        let mapped_model = mapped_model.trim();
        match &self.body {
            Body::Json(original) => {
                let mut object: std::collections::BTreeMap<_, _> =
                    original.iter().map(|(k, v)| (k.as_str(), v)).collect();
                let model = Value::String(mapped_model.into());
                object.insert("model", &model);
                Ok(WireBody {
                    content_type: "application/json".into(),
                    bytes: serde_json::to_vec(&object)
                        .map_err(|_| "failed to encode image request")?
                        .into(),
                })
            }
            Body::Form(parts) => Ok(multipart::rewrite(parts, Some(mapped_model))),
        }
    }
}
