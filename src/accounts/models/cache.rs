use super::{PrivateFields, retired};
use crate::accounts::dispatch::mapped;
use crate::accounts::go_json;
use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
struct Snapshot {
    config_hash: String,
    synced_at: DateTime<FixedOffset>,
    catalog: Catalog,
    configured: Option<bool>,
    mapping: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct Catalog {
    models: Vec<String>,
}

pub(super) fn config_hash(
    platform: &str,
    kind: &str,
    credentials: &Map<String, Value>,
) -> Option<String> {
    #[derive(Serialize)]
    #[serde(rename_all = "PascalCase")]
    struct Config<'a> {
        platform: &'a str,
        #[serde(rename = "Type")]
        kind: &'a str,
        credentials: Map<String, Value>,
    }
    let mut credentials = credentials.clone();
    credentials.remove("model_mapping");
    credentials
        .values_mut()
        .try_for_each(go_json::normalize_numbers)?;
    let serialized = go_json::encode(&Config {
        platform,
        kind,
        credentials,
    })?;
    Some(hex::encode(Sha256::digest(serialized)))
}

pub(in crate::accounts) fn model_map(value: Option<&Value>) -> BTreeMap<String, String> {
    value
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
        .collect()
}

fn ids<'a>(values: impl Iterator<Item = &'a str>) -> BTreeSet<&'a str> {
    values
        .map(str::trim)
        .filter(|id| !id.is_empty() && !id.contains('*') && !retired(id))
        .collect()
}

fn model(id: &str) -> Value {
    json!({"id":id,"display_name":id,"object":"model","type":"model","owned_by":"openai","created":0})
}

fn image(id: &str) -> bool {
    id.trim().to_ascii_lowercase().starts_with("gpt-image-")
}

pub(super) fn openai_picker(
    private: &PrivateFields,
    kind: &str,
    direct: bool,
    passthrough: bool,
    defaults: &[Value],
) -> Option<Vec<Value>> {
    let raw = private.extra.as_ref()?.get("upstream_model_catalog")?;
    let snapshot: Snapshot = serde_json::from_value(raw.clone()).ok()?;
    if snapshot.synced_at.timestamp() == -62135596800
        && snapshot.synced_at.timestamp_subsec_nanos() == 0
        || snapshot.config_hash != config_hash("openai", kind, &private.credentials)?
    {
        return None;
    }
    let mut mapping = model_map(private.credentials.get("model_mapping"));
    let saved = snapshot.mapping.as_deref().unwrap_or_default();
    // On a direct-mode miss, upstream checks the persisted account a second time.
    if snapshot.configured == Some(true)
        && !(direct && saved.is_empty())
        && !ids(mapping.values().map(String::as_str))
            .into_iter()
            .eq(saved.iter().map(String::as_str))
    {
        return None;
    }
    if direct {
        mapping.clear();
    }
    let mut seen = ids(snapshot.catalog.models.iter().map(String::as_str));
    let mut result: Vec<_> = seen.iter().map(|id| model(id)).collect();
    if matches!(kind, "oauth" | "setup-token") {
        let forwarding = model_map(private.credentials.get("model_forwarding"));
        for entry in defaults {
            let id = entry["id"].as_str()?;
            if !image(id) {
                continue;
            }
            let forwarded = crate::accounts::model_forwarding::resolve(&forwarding, id);
            let supported = match forwarded {
                Some(target) => !retired(target),
                None => {
                    passthrough
                        || mapping.is_empty()
                        || mapped(&mapping, id).is_some_and(|target| !retired(target))
                }
            };
            if supported && seen.insert(id) {
                result.push(entry.clone());
            }
        }
        for id in mapping.keys() {
            if image(id) && !id.contains('*') && seen.insert(id) {
                result.push(model(id));
            }
        }
    }
    (!result.is_empty()).then_some(result)
}
