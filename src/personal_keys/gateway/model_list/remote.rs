use super::{
    Error, Gateway, Member, Response, Result, manifest, media, no_accounts, profiles, retired,
};
use crate::accounts::codex_catalog::{self, ManifestError, ManifestRequest};
#[path = "remote/cache.rs"]
mod cache;
use axum::{Json, http::StatusCode, response::IntoResponse};
pub(crate) use cache::ManifestCache;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
#[cfg(test)]
#[path = "remote/tests.rs"]
mod tests;

pub(super) struct Pinned {
    pub requests: Vec<(Member, std::result::Result<ManifestRequest, ManifestError>)>,
    pub fallback: bool,
}

pub(super) struct Plan {
    pub fixed: Option<Pinned>,
    pub selected: Vec<String>,
    pub forwarding: BTreeMap<String, String>,
}

fn failure(error: ManifestError) -> Response {
    if matches!(error, ManifestError::Unsupported) {
        return super::super::unsupported().into_response();
    }
    let status = if matches!(error, ManifestError::Internal(_)) {
        StatusCode::INTERNAL_SERVER_ERROR
    } else {
        StatusCode::BAD_GATEWAY
    };
    (
        status,
        Json(json!({"error":{"type":"upstream_error","message":error.to_string()}})),
    )
        .into_response()
}

struct Fetched {
    doc: Value,
    original: Option<Vec<u8>>,
}

impl Fetched {
    fn oauth(body: Vec<u8>) -> std::result::Result<Self, ManifestError> {
        let invalid =
            ManifestError::Retryable("codex models manifest upstream returned an invalid envelope");
        let mut doc: Value = serde_json::from_slice(&body).map_err(|_| invalid.clone())?;
        if !doc["models"].is_array() {
            return Err(invalid);
        }
        let changed = drop_retired(&mut doc);
        Ok(Self {
            doc,
            original: (!changed).then_some(body),
        })
    }

    fn bytes(
        mut self,
        selected: &[String],
        forwarding: &BTreeMap<String, String>,
    ) -> serde_json::Result<Vec<u8>> {
        let changed = filter(&mut self.doc, selected, forwarding);
        if !changed && let Some(original) = self.original {
            return Ok(original);
        }
        serde_json::to_vec(&self.doc)
    }
}

async fn fetch(
    gateway: &Gateway,
    member: &Member,
    request: std::result::Result<ManifestRequest, ManifestError>,
) -> std::result::Result<Fetched, ManifestError> {
    let request = request?;
    if request.is_oauth() {
        return Fetched::oauth(request.oauth_body(&gateway.store).await?);
    }
    let doc = gateway
        .manifests
        .load(&gateway.store, &member.id, request)
        .await?;
    Ok(Fetched {
        doc: complete(&doc.body, member).map_err(ManifestError::Local)?,
        original: None,
    })
}

impl Plan {
    pub async fn run(
        self,
        gateway: &Gateway,
        group: &str,
        version: &str,
        validator: &str,
    ) -> Result<Response> {
        let finish = |body: Fetched| {
            Ok(manifest(
                body.bytes(&self.selected, &self.forwarding)?,
                validator,
            ))
        };
        if let Some(pinned) = self.fixed {
            let results =
                futures_util::future::join_all(pinned.requests.into_iter().map(
                    |(member, request)| async move { fetch(gateway, &member, request).await },
                ))
                .await;
            let mut bodies = Vec::new();
            let mut last_error = None;
            for result in results {
                match result {
                    Ok(body) => bodies.push(body.doc),
                    Err(e) => last_error = Some(e),
                }
            }
            if !bodies.is_empty() {
                return finish(Fetched {
                    doc: merge(bodies),
                    original: None,
                });
            }
            if !pinned.fallback {
                return Ok(failure(last_error.expect("nonempty pinned requests")));
            }
        }
        let mut excluded = HashSet::new();
        let mut last_error = None;
        loop {
            let mut tx =
                crate::accounts::scheduling_threshold::openai_selection(&gateway.store, group)
                    .await
                    .map_err(|_| Error::storage())?;
            let member = codex_catalog::next_scheduled(&mut tx, &gateway.store.1, group, &excluded)
                .await
                .map_err(|_| Error::storage())?;
            let Some(member) = member else {
                tx.commit().await?;
                return Ok(last_error.map_or_else(|| no_accounts(false), failure));
            };
            let request =
                codex_catalog::manifest_request(&mut tx, &gateway.store, &member.id, version)
                    .await
                    .map_err(|_| Error::storage())?;
            tx.commit().await?;
            match fetch(gateway, &member, request).await {
                Ok(body) => return finish(body),
                Err(e)
                    if e.retryable() && excluded.len() < gateway.store.8.max_account_switches() =>
                {
                    excluded.insert(member.id);
                    last_error = Some(e);
                }
                Err(e) => return Ok(failure(e)),
            }
        }
    }
}

const TOOL_FIELDS: &[&str] = &[
    "service_tiers",
    "supports_search_tool",
    "use_responses_lite",
    "apply_patch_tool_type",
    "comp_hash",
    "tool_mode",
];

fn fill(current: &mut Value, defaults: Value) {
    let (Some(fields), Value::Object(defaults)) = (current.as_object_mut(), defaults) else {
        return;
    };
    for (key, fallback) in defaults {
        match fields.get_mut(&key) {
            None => {
                fields.insert(key, fallback);
            }
            Some(_) if TOOL_FIELDS.contains(&key.as_str()) => {}
            Some(value) if value.is_null() => *value = fallback,
            Some(value) if value.is_object() && fallback.is_object() => fill(value, fallback),
            _ => {}
        }
    }
}

fn capability(key: &str, value: &Value) -> Option<Value> {
    if value.is_null() {
        return Some(if key == "service_tiers" {
            json!([])
        } else {
            Value::Null
        });
    }
    let valid = match key {
        "service_tiers" => value.as_array().is_some_and(|tiers| {
            tiers.iter().all(|tier| {
                tier.is_null()
                    || tier.is_object()
                        && ["id", "name", "description"]
                            .iter()
                            .all(|field| tier[field].is_null() || tier[field].is_string())
            })
        }),
        "supports_search_tool" | "use_responses_lite" => value.is_boolean(),
        _ => value.is_string(),
    };
    valid.then(|| value.clone())
}

fn complete(body: &[u8], member: &Member) -> std::result::Result<Value, &'static str> {
    let invalid = "codex models manifest upstream returned an invalid envelope";
    let mut envelope: Value = serde_json::from_slice(body).map_err(|_| invalid)?;
    let members = std::slice::from_ref(member);
    let converted = envelope.get("models").is_none();
    if converted {
        let entries = envelope["data"].as_array().ok_or(invalid)?;
        let mut ids = Vec::new();
        let mut entries_by_id = BTreeMap::new();
        for entry in entries {
            if !entry.is_object() && !entry.is_null() {
                return Err(invalid);
            }
            let Some(id) = entry["id"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            if entries_by_id.insert(id, entry).is_none() {
                ids.push(id);
            }
        }
        if ids.is_empty() {
            return Err(invalid);
        }
        let mut models = Vec::new();
        for id in ids {
            let target = member.resolve(id).unwrap_or(id);
            if retired(id) || retired(target) || media(id) || media(target) {
                continue;
            }
            let mut model = profiles::descriptor(id, target, members);
            for &key in TOOL_FIELDS {
                if let Some(value) = entries_by_id[id].get(key).and_then(|v| capability(key, v)) {
                    model[key] = value;
                }
            }
            models.push(model);
        }
        envelope = json!({"models":models});
    }
    drop_retired(&mut envelope);
    let models = envelope["models"].as_array_mut().ok_or(invalid)?;
    for model in models {
        let Some(slug) = model["slug"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let target = member.resolve(slug).unwrap_or(slug);
        let lite_disabled = profiles::api_key_disables_lite(target);
        if !converted {
            let mut defaults = profiles::descriptor(slug, slug, members);
            if let Some(meta) = member.synced_models.get(target)
                && let Some(caps) = &meta.codex_tool_capabilities
            {
                for &key in TOOL_FIELDS {
                    if let Some(value) = caps.get(key).and_then(|v| capability(key, v)) {
                        defaults[key] = value;
                    }
                }
            }
            fill(model, defaults);
        }
        if lite_disabled && model["use_responses_lite"] == true {
            model["use_responses_lite"] = json!(false);
        }
    }
    Ok(envelope)
}

fn drop_retired(envelope: &mut Value) -> bool {
    let mut changed = false;
    for field in ["models", "data"] {
        if let Some(rows) = envelope.get_mut(field).and_then(Value::as_array_mut) {
            let count = rows.len();
            rows.retain(|row| {
                !["slug", "id"]
                    .iter()
                    .any(|key| row[key].as_str().is_some_and(retired))
            });
            changed |= count != rows.len();
        }
    }
    changed
}

fn merge(mut bodies: Vec<Value>) -> Value {
    let mut base = bodies[0].take();
    let mut rows = Vec::new();
    let mut slugs = HashSet::new();
    let mut opaque = HashSet::new();
    for body in std::iter::once(&mut base).chain(bodies.iter_mut().skip(1)) {
        for row in body["models"]
            .as_array_mut()
            .expect("validated manifest")
            .drain(..)
        {
            let keep = match row["slug"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(slug) => slugs.insert(slug.to_owned()),
                None => opaque.insert(row.to_string()),
            };
            if keep {
                rows.push(row);
            }
        }
    }
    base["models"] = Value::Array(rows);
    base
}

fn filter(body: &mut Value, selected: &[String], forwarding: &BTreeMap<String, String>) -> bool {
    let allowed: HashSet<_> = selected.iter().map(|s| s.trim()).collect();
    let rows = body["models"].as_array_mut().expect("validated manifest");
    let count = rows.len();
    let mut changed = false;
    rows.retain_mut(|row| {
        let Some(slug) = row["slug"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return selected.is_empty();
        };
        if media(slug)
            || crate::groups::forwarded_model(forwarding, slug).is_some()
            || !selected.is_empty() && !allowed.contains(slug)
        {
            return false;
        }
        if slug.starts_with("codex-auto-") {
            if !allowed.contains(slug) {
                return false;
            }
            changed |= row["visibility"] != "list";
            row["visibility"] = json!("list");
        }
        true
    });
    changed || rows.len() != count
}
