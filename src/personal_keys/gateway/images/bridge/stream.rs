//! The hosted tool holds output_item.done results until the terminal response,
//! or a clean EOF. Preview events can be delivered immediately.
use super::*;
use crate::{image_request::Endpoint, personal_keys::gateway::messages::stream::Output};

#[derive(Clone, Copy)]
pub(in crate::personal_keys::gateway::images) enum Missing {
    EmptyCompletion,
    UnexpectedEof,
}

impl Missing {
    pub(in crate::personal_keys::gateway::images) fn message(self) -> &'static str {
        match self {
            Self::EmptyCompletion => "upstream did not return image output",
            Self::UnexpectedEof => "stream disconnected before image generation completed",
        }
    }
}

pub(in crate::personal_keys::gateway::images) struct Stream {
    meta: Value,
    prefix: &'static str,
    url: bool,
    created: i64,
    pending: Vec<Image>,
    seen: HashSet<[u8; 32]>,
    retained: usize,
    limit: usize,
    pub(in crate::personal_keys::gateway::images) done: bool,
    pub(in crate::personal_keys::gateway::images) failure: Option<Failure>,
    pub(in crate::personal_keys::gateway::images) sizes: Vec<String>,
    pub(in crate::personal_keys::gateway::images) usage: Option<Usage>,
    pub(in crate::personal_keys::gateway::images) missing: Option<Missing>,
    tool: Value,
}

fn now() -> i64 {
    chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp()
}

impl Stream {
    pub(in crate::personal_keys::gateway::images) fn new(
        request: &ImageRequest,
        model: &str,
        limit: usize,
    ) -> Self {
        Self {
            meta: json!({"model":model}),
            prefix: match request.endpoint {
                Endpoint::Edits => "image_edit",
                Endpoint::Generations => "image_generation",
            },
            url: request.response_format == "url",
            created: 0,
            pending: Vec::new(),
            seen: HashSet::new(),
            retained: 0,
            limit,
            done: false,
            failure: None,
            sizes: Vec::new(),
            usage: Some(Usage::default()),
            missing: None,
            tool: Value::Null,
        }
    }

    fn keep(&mut self, mut image: Image) -> Result<(), ()> {
        merge(&mut image.meta, &self.meta);
        let key = image.key();
        if self.seen.contains(&key) {
            return Ok(());
        }
        // Count per-image metadata too: a lifecycle frame can set it once for
        // many small images. A read limit bounds all retained, uncommitted data.
        let weight = image.data.len()
            + image.prompt.len()
            + META
                .iter()
                .map(|k| field(&image.meta, k).len())
                .sum::<usize>()
            + std::mem::size_of::<Image>()
            + 32;
        self.retained = self
            .retained
            .checked_add(weight)
            .filter(|n| *n <= self.limit)
            .ok_or(())?;
        self.pending.push(image);
        self.seen.insert(key);
        Ok(())
    }

    pub(in crate::personal_keys::gateway::images) fn event(
        &mut self,
        mut event: Value,
    ) -> Result<Option<Value>, ()> {
        if self.done || self.failure.is_some() {
            return Ok(None);
        }
        let kind = field(&event, "type").to_owned();
        let response = &event["response"];
        if matches!(
            kind.as_str(),
            "response.created" | "response.in_progress" | "response.completed"
        ) {
            merge(&mut self.meta, &response["tools"][0]);
            if let Some(at) = response["created_at"].as_i64().filter(|n| *n > 0) {
                self.created = at;
            }
        }
        if matches!(
            kind.as_str(),
            "response.completed"
                | "response.done"
                | "response.failed"
                | "response.incomplete"
                | "response.canceled"
                | "response.cancelled"
        ) && (response["usage"].is_object()
            || response["tool_usage"]["image_gen"].is_object()
            || event["usage"].is_object())
        {
            self.usage = terminal_usage(&event);
        }
        match kind.as_str() {
            "response.image_generation_call.partial_image" => {
                if field(&event, "partial_image_b64").is_empty() {
                    return Ok(None);
                }
                let mut preview = self.meta.clone();
                for key in ["output_format", "background"] {
                    if !field(&event, key).is_empty() {
                        preview[key] = event[key].take();
                    }
                }
                preview["partial_image_index"] =
                    event["partial_image_index"].as_i64().unwrap_or(0).into();
                preview["b64_json"] = event["partial_image_b64"].take();
                self.decorate(&mut preview, "partial_image");
                return Ok(Some(preview));
            }
            "response.output_item.done" => {
                if let Some(img) = Image::read(&mut event["item"]) {
                    merge(&mut self.meta, &img.meta);
                    self.keep(img)?;
                }
            }
            "response.completed" => {
                let previous = std::mem::take(&mut self.pending);
                self.seen.clear();
                self.retained = 0;
                self.tool = response["tool_usage"]["image_gen"].clone();
                if let Some(items) = event
                    .get_mut("response")
                    .and_then(|r| r.get_mut("output"))
                    .and_then(Value::as_array_mut)
                {
                    if let Some(item) = items.iter().find(|item| {
                        item["type"] == "image_generation_call" && !field(item, "result").is_empty()
                    }) {
                        merge(&mut self.meta, item);
                    }
                    for img in items.iter_mut().filter_map(Image::read) {
                        self.keep(img)?;
                    }
                }
                for img in previous {
                    self.keep(img)?;
                }
                self.finish(Missing::EmptyCompletion);
            }
            _ => self.failure = Failure::event(&event),
        }
        Ok(None)
    }

    pub(in crate::personal_keys::gateway::images) fn finish(&mut self, missing: Missing) {
        if self.failure.is_some() || self.done {
            return;
        }
        if self.pending.is_empty() {
            self.missing = Some(missing);
        }
        self.done = true;
    }
    fn decorate(&self, doc: &mut Value, suffix: &str) {
        doc["type"] = format!("{}.{suffix}", self.prefix).into();
        doc["created_at"] = if self.created > 0 {
            self.created
        } else {
            now()
        }
        .into();
        if self.url {
            let mime = codex::mime(field(doc, "output_format"));
            doc["url"] = format!("data:{mime};base64,{}", field(doc, "b64_json")).into();
        }
    }
    pub(in crate::personal_keys::gateway::images) async fn flush(&mut self, out: &mut Output<'_>) {
        if !self.done {
            return;
        }
        let mut emitted = HashSet::new();
        for mut img in std::mem::take(&mut self.pending) {
            merge(&mut img.meta, &self.meta);
            if !emitted.insert(img.key()) {
                continue;
            }
            if let Some(size) = codex::dimensions(&img.data) {
                img.meta["size"] = size.into();
            }
            self.sizes.push(field(&img.meta, "size").into());
            if out.connected() {
                img.meta["b64_json"] = img.data.into();
                self.decorate(&mut img.meta, "completed");
                if self.tool.is_object() {
                    img.meta["usage"] = self.tool.clone();
                }
                Self::send(out, &img.meta).await;
            }
        }
    }
    pub(in crate::personal_keys::gateway::images) async fn send(
        out: &mut Output<'_>,
        event: &Value,
    ) {
        let mut wire = format!("event: {}\ndata: ", field(event, "type")).into_bytes();
        serde_json::to_writer(&mut wire, event).expect("JSON values serialize to Vec");
        wire.extend_from_slice(b"\n\n");
        out.send(wire, false).await;
    }
}
