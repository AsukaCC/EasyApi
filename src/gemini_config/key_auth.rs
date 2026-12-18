use anyhow::{Context, Result};
use serde::Deserialize;

#[derive(Clone, Copy, Deserialize)]
#[serde(default)]
pub(crate) struct KeyAuth {
    pub lookup_concurrency: i64,
    pub invalid_abuse: InvalidAbuse,
}
#[derive(Clone, Copy, Deserialize)]
#[serde(default)]
pub(crate) struct InvalidAbuse {
    pub enabled: bool,
    pub threshold: i64,
    pub window_seconds: i64,
    pub block_seconds: i64,
    pub capacity: i64,
}
impl Default for KeyAuth {
    fn default() -> Self {
        Self {
            lookup_concurrency: 64,
            invalid_abuse: Default::default(),
        }
    }
}
impl Default for InvalidAbuse {
    fn default() -> Self {
        Self {
            enabled: true,
            threshold: 120,
            window_seconds: 60,
            block_seconds: 60,
            capacity: 16384,
        }
    }
}
impl KeyAuth {
    pub(super) fn apply_env(&mut self, get: impl Fn(&str) -> Option<String>) -> Result<()> {
        let abuse = &mut self.invalid_abuse;
        if let Some(v) = get("API_KEY_AUTH_CACHE_INVALID_ABUSE_ENABLED") {
            abuse.enabled = super::parse_switch(&v, "api_key_auth_cache.invalid_abuse.enabled")?;
        }
        for (name, field) in [
            (
                "API_KEY_AUTH_CACHE_LOOKUP_CONCURRENCY",
                &mut self.lookup_concurrency,
            ),
            (
                "API_KEY_AUTH_CACHE_INVALID_ABUSE_THRESHOLD",
                &mut abuse.threshold,
            ),
            (
                "API_KEY_AUTH_CACHE_INVALID_ABUSE_WINDOW_SECONDS",
                &mut abuse.window_seconds,
            ),
            (
                "API_KEY_AUTH_CACHE_INVALID_ABUSE_BLOCK_SECONDS",
                &mut abuse.block_seconds,
            ),
            (
                "API_KEY_AUTH_CACHE_INVALID_ABUSE_CAPACITY",
                &mut abuse.capacity,
            ),
        ] {
            if let Some(v) = get(name) {
                *field = v.parse().with_context(|| format!("invalid {name}"))?;
            }
        }
        Ok(())
    }
}
