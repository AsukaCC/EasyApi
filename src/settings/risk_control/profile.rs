use super::{Fault, config::bounded, invalid};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};

pub(super) type Thresholds = BTreeMap<String, f64>;
pub(super) const CATEGORIES: [(&str, f64); 13] = [
    ("harassment", 0.98),
    ("harassment/threatening", 0.90),
    ("hate", 0.65),
    ("hate/threatening", 0.65),
    ("illicit", 0.95),
    ("illicit/violent", 0.95),
    ("self-harm", 0.65),
    ("self-harm/intent", 0.85),
    ("self-harm/instructions", 0.65),
    ("sexual", 0.65),
    ("sexual/minors", 0.65),
    ("violence", 0.95),
    ("violence/graphic", 0.95),
];
fn thresholds() -> Thresholds {
    CATEGORIES.into_iter().map(|(k, v)| (k.into(), v)).collect()
}

pub(super) fn key_hash(engine: &str, key: &str) -> String {
    let mut digest = Sha256::new();
    if engine == "typesafe" {
        digest.update(b"typesafe\0");
    }
    digest.update(key.as_bytes());
    hex::encode(digest.finalize())
}

#[derive(Serialize, Deserialize)]
pub(super) struct Profile {
    pub(super) base_url: String,
    pub(super) model: String,
    pub(super) proxy_id: Option<String>,
    pub(super) keys: Vec<String>,
    pub(super) timeout_ms: i64,
    pub(super) retry_count: i64,
    pub(super) thresholds: Thresholds,
}

#[derive(Default, Deserialize)]
pub(super) struct ProfilePatch {
    base_url: Option<String>,
    model: Option<String>,
    #[serde(default, deserialize_with = "specified_proxy")]
    proxy_id: Option<Option<String>>,
    api_key: Option<String>,
    api_keys: Option<Vec<String>>,
    api_keys_mode: Option<String>,
    clear_api_key: Option<bool>,
    delete_api_key_hashes: Option<Vec<String>>,
    timeout_ms: Option<i64>,
    retry_count: Option<i64>,
    thresholds: Option<Thresholds>,
}
pub(super) fn specified_proxy<'de, D: Deserializer<'de>>(
    d: D,
) -> Result<Option<Option<String>>, D::Error> {
    Ok(Some(
        Option::<String>::deserialize(d)?
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty()),
    ))
}
impl Profile {
    pub(super) fn new(engine: &str) -> Self {
        let (base_url, model) = if engine == "typesafe" {
            ("https://api.typesafe.ai", "jev-latest")
        } else {
            ("https://api.openai.com", "omni-moderation-latest")
        };
        Self {
            base_url: base_url.into(),
            model: model.into(),
            proxy_id: None,
            keys: vec![],
            timeout_ms: 3000,
            retry_count: 2,
            thresholds: thresholds(),
        }
    }
    pub(super) fn update(&mut self, engine: &str, input: ProfilePatch) -> Result<(), Fault> {
        let defaults = Self::new(engine);
        if let Some(value) = input.base_url {
            let s = value.trim();
            self.base_url = if s.is_empty() {
                defaults.base_url
            } else {
                s.trim_end_matches('/').to_owned()
            };
        }
        if self.base_url.parse::<axum::http::Uri>().is_err()
            || !(self.base_url.starts_with('/') || self.base_url.contains(':'))
        {
            return Err(invalid(
                "INVALID_CONTENT_MODERATION_BASE_URL",
                "审计 Base URL 无效",
            ));
        }
        if let Some(value) = input.model {
            let s = value.trim();
            self.model = if s.is_empty() {
                defaults.model
            } else {
                s.into()
            };
        }
        if let Some(proxy) = input.proxy_id {
            self.proxy_id = proxy;
        }
        if let Some(n) = input.timeout_ms {
            self.timeout_ms = bounded(n, 3000, 30000);
        }
        if let Some(n) = input.retry_count {
            self.retry_count = n.clamp(0, 5);
        }
        if let Some(values) = input.thresholds {
            self.set_thresholds(values);
        }
        if input.clear_api_key == Some(true) {
            self.keys.clear();
            return Ok(());
        }
        let replace = input
            .api_keys_mode
            .as_deref()
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("replace"));
        if replace && input.api_keys.is_some() {
            self.keys.clear();
        }
        if !replace && let Some(hashes) = input.delete_api_key_hashes {
            let hashes: HashSet<_> = hashes
                .into_iter()
                .map(|v| v.trim().to_ascii_lowercase())
                .collect();
            self.keys
                .retain(|key| !hashes.contains(&key_hash(engine, key)));
        }
        self.keys.extend(
            input
                .api_keys
                .unwrap_or_default()
                .into_iter()
                .chain(input.api_key)
                .map(|key| key.trim().to_owned())
                .filter(|key| !key.is_empty()),
        );
        let mut seen = HashSet::new();
        self.keys.retain(|key| seen.insert(key.clone()));
        Ok(())
    }
    pub(super) fn set_thresholds(&mut self, values: Thresholds) {
        self.thresholds = thresholds();
        for (name, score) in values {
            if let Some(value) = self.thresholds.get_mut(&name) {
                *value = score.clamp(0.0, 1.0);
            }
        }
    }
    pub(super) fn view(&self, engine: &str, health: &super::health::Health) -> Map<String, Value> {
        let mut masks = vec![];
        let mut statuses = vec![];
        for (index, key) in self.keys.iter().enumerate() {
            let masked = mask(key);
            statuses.push(health.status(engine, key, index, true));
            masks.push(masked);
        }
        let view = json!({"engine":engine,"base_url":self.base_url,"model":self.model,"proxy_id":self.proxy_id,
            "timeout_ms":self.timeout_ms,"retry_count":self.retry_count,"thresholds":self.thresholds,
            "api_key_configured":!masks.is_empty(),"api_key_masked":masks.first().map_or("",String::as_str),
            "api_key_count":masks.len(),"api_key_masks":masks,"api_key_statuses":statuses});
        match view {
            Value::Object(obj) => obj,
            _ => unreachable!(),
        }
    }
}

pub(super) fn mask(key: &str) -> String {
    if key.chars().count() <= 4 {
        "****".into()
    } else {
        let tail: String = key
            .chars()
            .rev()
            .take(4)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        format!("********{tail}")
    }
}
