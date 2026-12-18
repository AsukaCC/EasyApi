//! Image billing evidence from completed outputs in JSON replies and SSE events.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};

pub(crate) fn normalize_image(item: &mut Value) {
    if item["type"] == "image_generation_call"
        && matches!(item["status"].as_str(), Some("generating" | "in_progress"))
        && item["result"]
            .as_str()
            .is_some_and(|s| !s.trim().is_empty())
    {
        item["status"] = "completed".into();
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub enum Tier {
    #[serde(rename = "1K")]
    One,
    #[serde(rename = "2K")]
    Two,
    #[serde(rename = "4K")]
    Four,
}

impl Tier {
    pub fn classify(raw: &str) -> Option<Self> {
        let size = raw.trim().to_ascii_lowercase();
        match size.as_str() {
            "1k" => Some(Self::One),
            "2k" => Some(Self::Two),
            "4k" => Some(Self::Four),
            _ => {
                let (w, h) = size.split_once('x')?;
                let edge = |s: &str| s.trim().parse::<i64>().ok().filter(|&n| n > 0);
                match edge(w)?.max(edge(h)?) {
                    ..=1024 => Some(Self::One),
                    ..=2048 => Some(Self::Two),
                    _ => Some(Self::Four),
                }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Input,
    Output,
    Default,
}

#[derive(Serialize, Deserialize, PartialEq, Eq, Debug)]
pub struct ImageOutput {
    pub count: u64,
    pub tier: Tier,
    pub input_size: String,
    pub output_size: Option<String>,
    pub source: Source,
    pub breakdown: BTreeMap<Tier, u64>,
}

/// Persisted together at the sending-to-metered transition. Keep the raw
/// context size for interval prices even when cache buckets exceed that size.
#[derive(Serialize, Deserialize)]
pub(crate) struct MeteredImage {
    #[serde(flatten)]
    pub output: ImageOutput,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream_endpoint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_costs: Option<TokenCosts>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub billing_mode: Option<String>,
    pub reported_input: u32,
    pub image_input_tokens: u32,
    pub image_cached_tokens: u32,
}

#[derive(Serialize, Deserialize, PartialEq)]
pub(crate) struct TokenCosts {
    pub input: serde_json::Number,
    pub output: serde_json::Number,
    pub read: serde_json::Number,
    pub write: serde_json::Number,
    pub image_input: serde_json::Number,
    pub image_output: serde_json::Number,
    pub long_context: bool,
}

fn field<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().map(str::trim).unwrap_or("")
}

fn partial(value: &Value) -> bool {
    fn marker(s: &str) -> bool {
        s.match_indices('_').any(|(i, _)| {
            i >= 7
                && s.as_bytes()
                    .get(i - 7..i + 6)
                    .is_some_and(|part| part.eq_ignore_ascii_case(b"partial_image"))
        })
    }
    match value {
        Value::String(s) => marker(s),
        Value::Object(m) => m.iter().any(|(key, v)| marker(key) || partial(v)),
        Value::Array(a) => a.iter().any(partial),
        _ => false,
    }
}

#[derive(Default)]
pub(crate) struct ImageCounter {
    by_id: HashMap<[u8; 32], usize>,
    sizes: Vec<String>,
    data_count: u64,
    data_sizes: Vec<String>,
}

impl ImageCounter {
    pub(crate) fn has_output(&self) -> bool {
        self.data_count > 0 || !self.sizes.is_empty()
    }

    fn data(&mut self, data: &Value) {
        let mut count = 0;
        let mut sizes = Vec::new();
        for item in data.as_array().into_iter().flatten() {
            if field(item, "url").is_empty() && field(item, "b64_json").is_empty() {
                continue;
            }
            count += 1;
            let size = field(item, "size");
            if !size.is_empty() {
                sizes.push(size.to_owned());
            }
        }
        self.data_count = self.data_count.max(count);
        if !sizes.is_empty() {
            self.data_sizes = sizes;
        }
    }

    fn item(&mut self, item: &Value) {
        if !matches!(
            field(item, "type"),
            "" | "image_generation_call" | "image_generation.completed"
        ) || partial(item)
        {
            return;
        }
        let Some(result) = ["result", "b64_json", "url"]
            .into_iter()
            .map(|k| field(item, k))
            .find(|s| !s.is_empty())
        else {
            return;
        };
        let identity = ["id", "call_id"]
            .into_iter()
            .map(|k| field(item, k))
            .find(|s| !s.is_empty());
        let mut hash = Sha256::new();
        hash.update([u8::from(identity.is_some())]);
        hash.update(identity.unwrap_or(result).as_bytes());
        let index = *self.by_id.entry(hash.finalize().into()).or_insert_with(|| {
            self.sizes.push(String::new());
            self.sizes.len() - 1
        });
        if self.sizes[index].is_empty() {
            self.sizes[index].push_str(field(item, "size"));
        }
    }

    fn array(&mut self, value: &Value) {
        for item in value.as_array().into_iter().flatten() {
            self.item(item);
        }
    }

    pub(crate) fn json(&mut self, value: &Value) {
        self.data(&value["data"]);
        self.array(&value["output"]);
        self.array(&value["response"]["output"]);
    }

    pub(crate) fn event(&mut self, value: &Value) {
        self.data(&value["data"]);
        match field(value, "type") {
            "response.output_item.done" => self.item(&value["item"]),
            "response.completed" | "response.done" => self.array(&value["response"]["output"]),
            "image_generation.completed" => self.item(
                value
                    .get("item")
                    .or_else(|| value.get("output"))
                    .unwrap_or(value),
            ),
            _ => (),
        }
    }

    pub(crate) fn finish(self, input: &str, fallback: u64) -> ImageOutput {
        let reported = (self.sizes.len() as u64).max(self.data_count);
        let mut sizes = self.sizes;
        sizes.retain(|s| !s.is_empty());
        if sizes.is_empty() {
            sizes = self.data_sizes;
        }
        let mut breakdown = BTreeMap::new();
        for tier in sizes.iter().filter_map(|s| Tier::classify(s)) {
            *breakdown.entry(tier).or_default() += 1;
        }
        let (tier, source) = if let Some((&tier, _)) = breakdown.last_key_value() {
            (tier, Source::Output)
        } else if let Some(tier) = Tier::classify(input) {
            (tier, Source::Input)
        } else {
            (Tier::Two, Source::Default)
        };
        ImageOutput {
            count: if reported > 0 { reported } else { fallback },
            tier,
            source,
            breakdown,
            input_size: input.trim().into(),
            output_size: sizes.into_iter().next(),
        }
    }
}

impl ImageOutput {
    pub(crate) fn from_completed_sizes(sizes: Vec<String>, input: &str) -> Self {
        ImageCounter {
            sizes,
            ..Default::default()
        }
        .finish(input, 0)
    }

    pub fn from_json(reply: &Value, requested: u64, input: &str, count_billing: bool) -> Self {
        let mut counter = ImageCounter::default();
        counter.json(reply);
        counter.finish(input, if count_billing { 1 } else { requested })
    }
}
