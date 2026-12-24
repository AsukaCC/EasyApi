//! Read legacy archives for migration and reconciliation only.
mod migration;
mod repo;
use crate::{Store, proxies::null_default};
use serde::{Deserialize, Serialize};

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Config {
    #[serde(deserialize_with = "null_default")]
    enabled: bool,
    #[serde(deserialize_with = "null_default")]
    providers: Vec<Provider>,
}
#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Provider {
    #[serde(rename = "type", deserialize_with = "null_default")]
    kind: String,
    #[serde(
        skip_serializing_if = "String::is_empty",
        deserialize_with = "null_default"
    )]
    api_key: String,
    #[serde(skip_deserializing)]
    api_key_configured: bool,
    quota_limit: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    subscribed_at: Option<i64>,
    proxy_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    expires_at: Option<i64>,
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    quota_used: Option<i64>,
}

impl Config {
    fn validate(&self) -> Result<(), String> {
        if self.providers.len() > 10 {
            return Err("too many providers (max 10)".into());
        }
        let mut seen = std::collections::HashSet::new();
        for (i, p) in self.providers.iter().enumerate() {
            if !matches!(p.kind.as_str(), "brave" | "tavily") {
                return Err(format!("provider[{i}]: invalid provider type"));
            }
            if p.quota_limit.is_some_and(|n| n < 0) {
                return Err(format!("provider[{i}]: quota_limit must be > 0 or null"));
            }
            if !seen.insert(&p.kind) {
                return Err(format!("provider[{i}]: duplicate type {:?}", p.kind));
            }
        }
        Ok(())
    }
}

impl Store {
    pub const WEB_SEARCH_SETTING: &'static str = "web_search_emulation_config";
}
