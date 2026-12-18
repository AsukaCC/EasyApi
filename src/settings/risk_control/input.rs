//! Select the last user turn before protocol conversion or compaction.
use crate::image_request::{ImageRequest, Media, select_media};
use serde_json::{Map, Value};
use std::borrow::Cow;

#[derive(Clone, Copy)]
pub(crate) enum Body<'a> {
    SystemOne(&'a str),
    Images(&'a ImageRequest),
    AlphaSearch(&'a Map<String, Value>),
    Embeddings(&'a Map<String, Value>),
    Gemini(&'a Map<String, Value>),
    Chat(&'a Map<String, Value>),
    Responses(&'a Map<String, Value>),
    Messages(&'a Map<String, Value>),
}

#[derive(Default)]
struct Parts<'a> {
    text: String,
    images: Vec<Media<'a>>,
    length: usize,
    keyword: bool,
    unlimited: bool,
}

impl<'a> Parts<'a> {
    fn add(&mut self, value: &str) {
        if (!self.unlimited && self.length >= 12000) || value.contains("<system-reminder>") {
            return;
        }
        for word in value.split_whitespace() {
            if !self.text.is_empty() {
                self.text.push(' ');
                self.length += 1;
            }
            if self.unlimited {
                self.text.push_str(word);
            } else {
                for ch in word.chars().take(12000 - self.length) {
                    self.text.push(ch);
                    self.length += 1;
                }
                if self.length == 12000 {
                    return;
                }
            }
        }
    }

    fn image_url(&mut self, value: &'a Value) {
        let url = value.as_str().unwrap_or("").trim();
        if ["data:", "http://", "https://"]
            .iter()
            .any(|prefix| url.starts_with(prefix))
        {
            self.images.push(Media::Url(Cow::Borrowed(url)));
        }
    }
    fn image_data(&mut self, obj: &Value, mime_field: &str) {
        let mime = obj[mime_field].as_str().unwrap_or("").trim();
        let data = obj["data"].as_str().unwrap_or("").trim();
        if !mime.is_empty() && !data.is_empty() {
            self.images
                .push(Media::Url(Cow::Owned(format!("data:{mime};base64,{data}"))));
        }
    }

    fn gemini_contents(&mut self, doc: &'a Map<String, Value>) {
        if let Some(m) = doc
            .get("contents")
            .and_then(Value::as_array)
            .and_then(|a| a.last())
            && (role(m).is_empty() || role(m).eq_ignore_ascii_case("user"))
            && let Some(items) = m["parts"].as_array()
        {
            for part in items {
                self.gemini_part(part);
            }
        }
    }

    fn gemini_part(&mut self, part: &'a Value) {
        if let Some(text) = part["text"].as_str() {
            self.add(text);
        }
        if !self.keyword {
            self.image_data(&part["inline_data"], "mime_type");
            self.image_data(&part["inlineData"], "mimeType");
            self.image_url(&part["file_data"]["file_uri"]);
            self.image_url(&part["fileData"]["fileUri"]);
        }
    }

    fn media(&mut self, value: &'a Value) {
        let source = &value["source"];
        for v in [
            &value["image_url"]["url"],
            &value["image_url"],
            &value["url"],
        ] {
            self.image_url(v);
        }
        for (obj, field) in [
            (source, "media_type"),
            (source, "mediaType"),
            (value, "media_type"),
            (value, "mime_type"),
            (value, "mimeType"),
        ] {
            self.image_data(obj, field);
        }
        for v in [&source["data"], &value["data"], &value["base64"]] {
            self.image_url(v);
        }
    }

    fn collect(&mut self, value: &'a Value, anthropic: bool) {
        match value {
            Value::String(s) => self.add(s),
            Value::Array(items) => {
                for item in items {
                    self.collect(item, anthropic);
                }
            }
            Value::Object(_) => {
                let kind = value["type"]
                    .as_str()
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase();
                if kind == "input_audio" {
                    if let Some(text) = value["transcript"].as_str() {
                        self.add(text);
                    }
                    return;
                }
                if !self.keyword
                    && (!anthropic
                        || matches!(kind.as_str(), "image" | "image_url" | "input_image"))
                {
                    self.media(value);
                }
                if matches!(kind.as_str(), "" | "text" | "input_text" | "message") {
                    match &value["text"] {
                        Value::Null => (),
                        Value::String(s) => self.add(s),
                        v => self.add(&v.to_string()),
                    }
                    self.collect(&value["content"], anthropic);
                }
            }
            _ => (),
        }
    }
}

impl<'a> Body<'a> {
    fn parts(self, keyword: bool) -> Parts<'a> {
        let anthropic = matches!(self, Self::Messages(_));
        let mut parts = Parts {
            keyword,
            unlimited: keyword && anthropic,
            ..Default::default()
        };
        match self {
            Self::SystemOne(text) => {
                parts.text = if keyword {
                    text.to_owned()
                } else {
                    text.chars().take(12000).collect()
                }
            }
            Self::Images(req) => parts.add(&req.prompt),
            Self::Gemini(doc) => parts.gemini_contents(doc),
            Self::Messages(doc) | Self::Chat(doc) => {
                if let Some(last) = doc.get("messages").and_then(Value::as_array).and_then(|a| {
                    a.iter()
                        .rev()
                        .find(|v| !anthropic || !role(v).eq_ignore_ascii_case("system"))
                }) && role(last).eq_ignore_ascii_case("user")
                {
                    parts.collect(&last["content"], anthropic && !keyword);
                }
            }
            Self::AlphaSearch(doc) | Self::Embeddings(doc) | Self::Responses(doc) => {
                if let Some(input) = doc.get("input")
                    && let Some(item) = input.as_array().map_or(Some(input), |items| items.last())
                {
                    if let Some(text) = item.as_str() {
                        if input.is_string() || matches!(self, Self::Responses(_)) {
                            parts.add(text);
                        }
                    } else if role(item).is_empty() || role(item).eq_ignore_ascii_case("user") {
                        parts.collect(&item["content"], false);
                        if item["type"] == "input_text" || item.get("text").is_some() {
                            parts.collect(item, false);
                        }
                    }
                }
            }
        }
        if let Self::Embeddings(doc) | Self::AlphaSearch(doc) = self {
            if let Some(m) = doc
                .get("messages")
                .and_then(Value::as_array)
                .and_then(|a| a.last())
                && role(m).eq_ignore_ascii_case("user")
            {
                parts.collect(&m["content"], false);
            }
            parts.gemini_contents(doc);
        }
        parts
    }
    pub(super) fn keyword_text(self) -> String {
        self.parts(true).text
    }
    pub(super) fn classifier(self) -> (String, [u8; 32], Option<Media<'a>>) {
        let parts = self.parts(false);
        let (digest, media) = match self {
            Self::Images(req) => req.audit_media(&parts.text),
            _ => select_media(&parts.text, parts.images),
        };
        (parts.text, digest, media)
    }
}

fn role(v: &Value) -> &str {
    v["role"].as_str().unwrap_or("").trim()
}
