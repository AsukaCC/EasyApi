//! Six-hour process-local cache of the public models.dev registry.
use super::{PrivateFields, discovery::Fetched, model_map, preview};
use crate::{
    Store,
    accounts::{oauth_response, probe_account},
    proxies::ForwardProxy,
};
use reqwest::{
    Url,
    header::{self, HeaderMap},
};
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type Providers = Map<String, Value>;
#[derive(Default)]
pub(in crate::accounts::models) struct Registry(Mutex<Option<(Instant, Arc<Providers>)>>);
impl Registry {
    async fn get(&self, proxy: Option<&ForwardProxy>) -> Option<Arc<Providers>> {
        let start = Instant::now();
        if let Some((at, data)) = self.0.lock().ok()?.as_ref()
            && at.elapsed() < Duration::from_secs(6 * 3600)
        {
            return Some(data.clone());
        }
        // Only the selected proxy is shared with catalog discovery. The registry receives no account headers.
        let mut builder = reqwest::Client::builder()
            .no_proxy()
            .retry(reqwest::retry::never())
            .redirect(reqwest::redirect::Policy::none());
        if let Some(proxy) = proxy {
            builder = builder.proxy(proxy.route.clone());
        }
        let client = builder.timeout(Duration::from_secs(10)).build().ok()?;
        let response = client
            .get("https://models.dev/api.json")
            .header(header::ACCEPT, "application/json")
            .send()
            .await
            .ok()?;
        if !response.status().is_success() {
            return None;
        }
        let data: Providers = oauth_response::read_json(response, 8 << 20).await.ok()?;
        if data.is_empty() {
            return None;
        }
        let data = Arc::new(data);
        let mut cache = self.0.lock().ok()?;
        if cache.as_ref().is_none_or(|(at, _)| *at < start) {
            *cache = Some((start, data.clone()));
        }
        Some(data)
    }
}

fn base(url: &Url) -> String {
    let path = url.path().trim_end_matches('/');
    let path = if path.to_ascii_lowercase().ends_with("/models") {
        path[..path.len() - 7].trim_end_matches('/')
    } else {
        path
    };
    format!("{}{path}", url.origin().ascii_serialization())
}
fn provider<'a>(registry: &'a Providers, url: &Url) -> Option<&'a Providers> {
    let current = base(url);
    registry
        .values()
        .filter_map(|p| {
            let route = base(&Url::parse(p["api"].as_str()?).ok()?);
            let prefix = |a: &str, b: &str| {
                a.strip_prefix(b)
                    .is_some_and(|s| s.is_empty() || s.starts_with('/'))
            };
            (prefix(&current, &route) || prefix(&route, &current)).then_some((route.len(), p))
        })
        .max_by_key(|(length, _)| *length)
        .map(|(_, p)| p)
        .or_else(|| {
            matches!(url.host_str(), Some("api.openai.com" | "chatgpt.com"))
                .then(|| registry.get("openai"))
                .flatten()
        })?["models"]
        .as_object()
}

pub(super) struct Lookup<'a> {
    pub base: Option<&'a Url>,
    pub proxy: Option<&'a ForwardProxy>,
    pub headers: &'a HeaderMap,
}

impl Lookup<'_> {
    pub(super) async fn supplement(
        &self,
        store: &Store,
        found: &Fetched,
        fields: &PrivateFields,
        persist: bool,
        initial: (Value, Map<String, Value>),
    ) -> (Value, Map<String, Value>, &'static str) {
        let (catalog, saved) = initial;
        if !catalog["warnings"].is_array() {
            return (catalog, saved, "upstream");
        }
        let Some(url) = self.base else {
            return (catalog, saved, "upstream");
        };
        let Some(registry) = store.4.registry.get(self.proxy).await else {
            return (catalog, saved, "upstream");
        };
        let Some(models) = provider(&registry, url) else {
            return (catalog, saved, "upstream");
        };
        let ids = found
            .models
            .iter()
            .cloned()
            .chain(model_map(fields.credentials.get("model_mapping")).into_values())
            .collect();
        let mut entries = catalog["metadata"].as_object().cloned().unwrap_or_default();
        if !merge(models, &ids, &mut entries, |value| {
            probe_account::echoes_secret(
                &fields.credentials,
                Some(url),
                self.proxy,
                self.headers,
                value,
            )
        }) {
            return (catalog, saved, "upstream");
        }
        let (catalog, saved) = preview::catalog_with_metadata(found, fields, persist, entries);
        (catalog, saved, "models.dev")
    }
}

fn merge(
    models: &Providers,
    ids: &BTreeSet<String>,
    metadata: &mut Providers,
    secret: impl Fn(&str) -> bool,
) -> bool {
    let mut changed = false;
    for id in ids
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty() && !s.contains('*') && !super::retired(s))
    {
        let Some(entry) = models.get(id).or_else(|| {
            models
                .iter()
                .find(|(k, v)| {
                    k.trim().eq_ignore_ascii_case(id)
                        || v["id"]
                            .as_str()
                            .is_some_and(|s| s.trim().eq_ignore_ascii_case(id))
                })
                .map(|(_, v)| v)
        }) else {
            continue;
        };
        let item = json!({
            "display_name": entry["name"], "description": entry["description"],
            "reasoning": entry["reasoning"], "reasoning_options": entry["reasoning_options"],
            "modalities": entry["modalities"], "limit": entry["limit"],
            "max_context_window": entry["limit"]["context"]
        });
        let registry_id = entry["id"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(id);
        let Some(mut fallback) = preview::metadata_entry(registry_id, &item) else {
            continue;
        };
        if entry["reasoning"].is_null() && fallback["supported_reasoning_levels"].is_array() {
            fallback["reasoning"] = true.into();
        }
        if secret(&fallback.to_string()) {
            continue;
        }
        let row = metadata.entry(id.to_string()).or_insert_with(|| json!({}));
        let had_context = row["context_window"].as_i64().is_some_and(|v| v > 0);
        for (k, v) in fallback.as_object().into_iter().flatten() {
            if k == "max_context_window" && had_context {
                continue;
            }
            if row[k].is_null() || row[k].as_str() == Some("") {
                row[k] = v.clone();
                changed = true;
            }
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn oauth_catalog_completes_mapped_models_and_preserves_live_limits() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("app.sqlite")).await.unwrap();
        let registry = json!({"openai": {"models": {
            "fixture-text": {
                "name":"Fixture","reasoning":false,"modalities":{"input":["text"]},
                "limit":{"context":8192,"output":512}
            },
            "mapping": {
                "id":"Mapped-Text","reasoning_options":[{"type":"effort","values":["low","high"]}],
                "modalities":{"input":["text","image"]},"limit":{"context":12000}
            }
        }}});
        *store.4.registry.0.lock().unwrap() = Some((
            Instant::now(),
            Arc::new(registry.as_object().unwrap().clone()),
        ));
        let found = Fetched {
            body: br#"{"models":[{"slug":"fixture-text","context_window":4096}]}"#.to_vec(),
            models: BTreeSet::from(["fixture-text".to_string()]),
            configured: false,
        };
        let fields = PrivateFields {
            credentials: Map::from_iter([("model_mapping".into(), json!({"alias":"mapped-text"}))]),
            extra: None,
            notes: None,
            error_message: String::new(),
            temp_unschedulable_reason: String::new(),
        };
        let (catalog, saved, source) =
            preview::catalog(&store, "openai", "oauth", None, &found, &fields, true).await;
        assert_eq!(source, "models.dev");
        assert_eq!(catalog["models"], json!(["fixture-text"]));
        assert!(catalog.get("warnings").is_none());
        assert_eq!(saved["fixture-text"]["context_window"], 4096);
        assert!(saved["fixture-text"].get("max_context_window").is_none());
        assert_eq!(saved["fixture-text"]["max_output_tokens"], 512);
        assert_eq!(saved["mapped-text"]["id"], "Mapped-Text");
        assert_eq!(
            saved["mapped-text"]["supported_reasoning_levels"],
            json!(["low", "high"])
        );
        assert_eq!(saved["mapped-text"]["reasoning"], true);
    }
}
