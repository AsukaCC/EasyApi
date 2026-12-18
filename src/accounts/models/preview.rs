use super::{PrivateFields, discovery};
use crate::{Store, auth::scoped::AdminCredential, proxies};
use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::{collections::BTreeMap, time::Duration};

#[derive(Deserialize)]
pub(in crate::accounts) struct Draft {
    platform: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
    api_key: Option<String>,
    base_url: Option<String>,
    model_mapping: Option<BTreeMap<String, String>>,
}

pub(super) fn failure(status: StatusCode, message: &str) -> Response {
    (
        status,
        Json(json!({"code":status.as_u16(),"message":message})),
    )
        .into_response()
}

pub(super) fn unsupported(platform: &str, kind: &str) -> Response {
    let name = match platform {
        "anthropic" => "Anthropic",
        "openai" => "OpenAI",
        "gemini" => "Gemini",
        _ => {
            return failure(
                StatusCode::BAD_REQUEST,
                &format!("Unsupported platform for upstream model sync: {platform}"),
            );
        }
    };
    failure(
        StatusCode::BAD_REQUEST,
        &format!("Unsupported {name} account type for upstream model sync: {kind}"),
    )
}

pub(in crate::accounts) async fn preview(
    State(store): State<Store>,
    actor: AdminCredential,
    body: Result<Json<Draft>, JsonRejection>,
) -> Result<Response, proxies::Error> {
    let authorize = async || -> Result<(), proxies::Error> {
        let mut tx = store.0.begin().await?;
        super::authorize_sync(&mut tx, &actor).await?;
        tx.commit().await?;
        Ok(())
    };
    authorize().await?;
    let Ok(Json(draft)) = body else {
        return Ok(failure(
            StatusCode::BAD_REQUEST,
            "Invalid request: invalid JSON or field type",
        ));
    };
    let required = [
        ("Platform", &draft.platform),
        ("Type", &draft.kind),
        ("APIKey", &draft.api_key),
    ];
    let missing = required
        .iter()
        .filter(|(_, v)| v.as_deref().unwrap_or("").is_empty())
        .map(|(name, _)| {
            format!(
                "Key: '.{name}' Error:Field validation for '{name}' failed on the 'required' tag"
            )
        })
        .collect::<Vec<_>>();
    if !missing.is_empty() {
        return Ok(failure(
            StatusCode::BAD_REQUEST,
            &format!("Invalid request: {}", missing.join("\n")),
        ));
    }
    let kind = draft.kind.unwrap_or_default();
    if !crate::accounts::managed_platform(draft.platform.as_deref().unwrap_or_default()) {
        return Ok(failure(
            StatusCode::BAD_REQUEST,
            "Unsupported account platform",
        ));
    }
    let mapping = draft.model_mapping.unwrap_or_default();
    let credentials = Map::from_iter([
        ("api_key".into(), json!(draft.api_key)),
        ("base_url".into(), json!(draft.base_url.unwrap_or_default())),
        ("model_mapping".into(), json!(mapping)),
    ]);
    let private = PrivateFields {
        credentials,
        extra: None,
        notes: None,
        error_message: String::new(),
        temp_unschedulable_reason: String::new(),
    };
    let platform = draft.platform.as_deref().unwrap_or_default();
    if platform == "openai" && kind == "oauth" {
        // The draft contract carries only an API key. Only a saved OAuth account can supply a bearer token.
        return Ok(failure(
            StatusCode::BAD_GATEWAY,
            super::sync::CODEX_REQUEST_FAILED,
        ));
    }
    let Some(provider) = discovery::Provider::for_sync(platform, &kind) else {
        return Ok(unsupported(platform, &kind));
    };
    let result = tokio::time::timeout(
        Duration::from_secs(20),
        discovery::fetch(&store, provider, &kind, None, &private, false),
    )
    .await;
    let response = match result {
        Ok(Ok(found)) => {
            let (catalog, _, _) =
                catalog(&store, platform, &kind, None, &found, &private, false).await;
            proxies::success(catalog)
        }
        Ok(Err((status, message))) => failure(status, &message),
        Err(_) => failure(
            StatusCode::BAD_GATEWAY,
            "Failed to request upstream model list",
        ),
    };
    authorize().await?;
    Ok(response)
}

pub(super) async fn catalog(
    store: &Store,
    platform: &str,
    kind: &str,
    proxy_id: Option<&str>,
    found: &discovery::Fetched,
    private: &PrivateFields,
    persist: bool,
) -> (Value, Map<String, Value>, &'static str) {
    let initial = catalog_with_metadata(found, private, persist, metadata(&found.body, false));
    if !initial.0["warnings"].is_array() {
        return (initial.0, initial.1, "upstream");
    }
    let base = discovery::Provider::registry_base(
        platform,
        kind,
        &private.credentials,
        &store.8.url_allowlist,
    );
    let proxy = if let Some(id) = proxy_id {
        let Ok(mut db) = store.0.acquire().await else {
            return (initial.0, initial.1, "upstream");
        };
        let Ok(proxy) = proxies::ForwardProxy::load(&mut db, &store.1, id).await else {
            return (initial.0, initial.1, "upstream");
        };
        Some(proxy)
    } else {
        None
    };
    let headers = crate::accounts::header_overrides::effective(&private.credentials);
    super::registry::Lookup {
        base: base.as_ref(),
        proxy: proxy.as_ref(),
        headers: &headers,
    }
    .supplement(store, found, private, persist, initial)
    .await
}

pub(super) fn catalog_with_metadata(
    found: &discovery::Fetched,
    private: &PrivateFields,
    persist: bool,
    mut metadata: Map<String, Value>,
) -> (Value, Map<String, Value>) {
    let mut catalog = json!({"models":found.models});
    let mapping = private
        .credentials
        .get("model_mapping")
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|m| m.values())
        .filter_map(Value::as_str);
    let capability_ids = found
        .models
        .iter()
        .map(String::as_str)
        .chain(mapping)
        .map(str::trim)
        .filter(|id| {
            !id.is_empty()
                && !id.contains('*')
                && !super::retired(id)
                && !crate::accounts::codex_catalog::dedicated_media(id)
        })
        .collect::<std::collections::BTreeSet<_>>();
    let prior = private
        .extra
        .as_ref()
        .and_then(|extra| extra.get("upstream_model_metadata"))
        .and_then(|snap| snap["models"].as_object());
    let mut saved = Map::new();
    for &id in &capability_ids {
        if let Some(old) = prior.and_then(|m| m.get(id)) {
            let current = metadata.entry(id).or_insert_with(|| json!({"id":""}));
            if current["context_window"].as_i64().unwrap_or(0) <= 0
                && old["context_window"].as_i64().is_some_and(|v| v > 0)
            {
                current["context_window"] = old["context_window"].clone();
            }
            let context = current["context_window"].as_i64().unwrap_or(0);
            if current["max_context_window"].as_i64().unwrap_or(0) <= 0
                && old["max_context_window"]
                    .as_i64()
                    .is_some_and(|v| v > 0 && v >= context)
            {
                current["max_context_window"] = old["max_context_window"].clone();
            }
        }
        if let Some(row) = metadata.get(id).filter(|v| complete(v)) {
            let mut entry = row.clone();
            if entry["id"].as_str().is_none_or(|s| s.trim().is_empty()) {
                entry["id"] = json!(id);
            }
            saved.insert(id.into(), entry);
        }
    }
    if found.configured
        && let Some(prior) = prior
    {
        for (id, row) in prior {
            saved.entry(id).or_insert_with(|| row.clone());
        }
    }
    let needs_metadata = capability_ids
        .iter()
        .any(|id| !metadata.get(*id).is_some_and(complete));
    if !metadata.is_empty() {
        catalog["metadata"] = Value::Object(metadata)
    }
    if needs_metadata {
        catalog["warnings"] = if persist && !saved.is_empty() {
            json!([{"code":"upstream_model_metadata_partial","message":"Some model capabilities were saved; remaining models are still incomplete."}])
        } else {
            json!([{"code":"upstream_model_metadata_incomplete","message":"Model IDs were synced, but capability metadata is incomplete."}])
        };
    }
    (catalog, saved)
}

fn complete(row: &Value) -> bool {
    row["context_window"].as_i64().unwrap_or(0) > 0
        && row["input_modalities"]
            .as_array()
            .is_some_and(|v| !v.is_empty())
        && row["reasoning"].as_bool().is_some_and(|v| {
            !v || row["supported_reasoning_levels"]
                .as_array()
                .is_some_and(|v| !v.is_empty())
        })
}

fn level(raw: &str) -> Option<String> {
    let value = raw.trim().to_ascii_lowercase();
    match value.as_str() {
        "off" | "disabled" => Some("none".into()),
        "extra-high" | "extra_high" => Some("xhigh".into()),
        "none" | "minimal" | "low" | "medium" | "high" | "xhigh" | "max" | "ultra" => Some(value),
        _ => None,
    }
}
pub(super) fn metadata(body: &[u8], grok: bool) -> Map<String, Value> {
    let mut result = Map::new();
    let Ok(root) = serde_json::from_slice::<Value>(body) else {
        return result;
    };
    for entry in [
        root.as_array(),
        root["data"].as_array(),
        root["models"].as_array(),
    ]
    .into_iter()
    .flatten()
    .flatten()
    {
        let grok_id;
        let id = if grok {
            grok_id =
                crate::accounts::grok_quota::billing::catalog::entry_id(entry).unwrap_or_default();
            grok_id.as_str()
        } else {
            let Some(raw) = ["id", "slug", "name"]
                .iter()
                .filter_map(|k| entry[k].as_str().map(str::trim))
                .find(|s| !s.is_empty())
            else {
                continue;
            };
            raw.strip_prefix("models/").unwrap_or(raw).trim()
        };
        if id.is_empty() || super::retired(id) {
            continue;
        }
        if let Some(row) = metadata_entry(id, entry) {
            result.insert(id.into(), row);
        }
    }
    result
}

fn service_tiers(value: &Value) -> Option<Value> {
    if value.is_null() {
        return Some(json!([]));
    }
    let mut tiers = Vec::new();
    for raw in value.as_array()? {
        let fields = raw.as_object()?;
        let mut tier = Map::new();
        for name in ["id", "name", "description"] {
            if let Some(value) = fields.get(name).filter(|v| !v.is_null()) {
                tier.insert(name.into(), json!(value.as_str()?));
            }
        }
        tiers.push(tier);
    }
    Some(json!(tiers))
}

fn tool_capabilities(entry: &Value) -> Map<String, Value> {
    let nested = &entry["codex_tool_capabilities"];
    let mut fields = Map::new();
    if let Some(tiers) = nested.get("service_tiers").and_then(service_tiers) {
        fields.insert("service_tiers".into(), tiers);
    }
    for name in [
        "supports_search_tool",
        "use_responses_lite",
        "apply_patch_tool_type",
        "comp_hash",
        "tool_mode",
    ] {
        let boolean = matches!(name, "supports_search_tool" | "use_responses_lite");
        if let Some(value) = [nested, entry]
            .into_iter()
            .filter_map(|v| v.get(name))
            .find(|v| {
                v.is_null()
                    || if boolean {
                        v.is_boolean()
                    } else {
                        v.is_string()
                    }
            })
        {
            fields.insert(name.into(), value.clone());
        }
    }
    fields
}

pub(super) fn metadata_entry(id: &str, entry: &Value) -> Option<Value> {
    let mut row = json!({});
    for (key, value) in [
        (
            "display_name",
            entry["display_name"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .or_else(|| entry["name"].as_str().map(str::trim).filter(|s| *s != id)),
        ),
        ("description", entry["description"].as_str().map(str::trim)),
    ] {
        if let Some(s) = value.filter(|s| !s.is_empty()) {
            row[key] = json!(s)
        }
    }
    for (key, choices) in [
        (
            "context_window",
            vec![
                &entry["context_window"],
                &entry["max_context_window"],
                &entry["limit"]["context"],
            ],
        ),
        ("max_context_window", vec![&entry["max_context_window"]]),
        (
            "max_output_tokens",
            vec![&entry["max_output_tokens"], &entry["limit"]["output"]],
        ),
    ] {
        if let Some(n) = choices
            .into_iter()
            .filter_map(Value::as_i64)
            .find(|n| *n > 0)
        {
            row[key] = json!(n)
        }
    }
    let mut levels = Vec::new();
    for v in entry["supported_reasoning_levels"]
        .as_array()
        .into_iter()
        .flatten()
    {
        if let Some(s) = v.as_str().or_else(|| v["effort"].as_str()).and_then(level)
            && !levels.contains(&s)
        {
            levels.push(s)
        }
    }
    if levels.is_empty() {
        for opt in entry["reasoning_options"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|o| {
                o["type"]
                    .as_str()
                    .is_some_and(|s| s.trim().eq_ignore_ascii_case("effort"))
            })
        {
            for val in opt["values"].as_array().into_iter().flatten() {
                let s = if val.is_null() {
                    Some("none".into())
                } else {
                    val.as_str().and_then(level)
                };
                if let Some(s) = s
                    && !levels.contains(&s)
                {
                    levels.push(s)
                }
            }
        }
    }
    if let Some(reasoning) = entry["reasoning"]
        .as_bool()
        .or_else(|| (!levels.is_empty()).then(|| levels != ["none"]))
    {
        row["reasoning"] = json!(reasoning)
    }
    if !levels.is_empty() {
        row["supported_reasoning_levels"] = json!(levels)
    }
    let mut inputs = Vec::new();
    for v in entry["input_modalities"]
        .as_array()
        .filter(|a| !a.is_empty())
        .or_else(|| entry["modalities"]["input"].as_array())
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        let s = v.trim().to_ascii_lowercase();
        if matches!(s.as_str(), "text" | "image") && !inputs.contains(&s) {
            inputs.push(s)
        }
    }
    if !inputs.is_empty() {
        row["input_modalities"] = json!(inputs)
    }
    let capabilities = tool_capabilities(entry);
    if !capabilities.is_empty() {
        row["codex_tool_capabilities"] = capabilities.into();
    }
    if row.as_object().is_some_and(|m| !m.is_empty()) {
        if let Some(s) = entry["default_reasoning_level"]
            .as_str()
            .and_then(level)
            .or_else(|| levels.first().cloned())
        {
            row["default_reasoning_level"] = json!(s)
        }
        row["id"] = json!(id);
        return Some(row);
    }
    None
}
