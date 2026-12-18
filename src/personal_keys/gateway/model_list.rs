use super::{Error, Gateway, Result, usage};
use crate::accounts::{
    default_model_rows,
    dispatch::{mapped, retired},
    group_catalog,
};
use axum::{
    Json,
    extract::{Request, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashSet};

mod openai;
pub(super) use openai::{ManifestCache, codex_instructions, multiple_bindings};
#[cfg(test)]
mod tests;

pub(super) fn unique(ids: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = HashSet::new();
    ids.into_iter()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty() && seen.insert(s.clone()))
        .collect()
}

fn defaults(platform: &str) -> Vec<String> {
    if !matches!(platform, "" | "openai") {
        return Vec::new();
    }
    default_model_rows("openai")
        .iter()
        .filter_map(|v| v["id"].as_str().map(str::to_owned))
        .collect()
}

fn select(platform: &str, mut available: Vec<String>, selected: &[String]) -> Vec<String> {
    if available.is_empty() {
        available = defaults(platform);
    }
    if selected.is_empty() {
        return unique(available);
    }
    unique(selected.iter().cloned())
        .into_iter()
        .filter(|s| {
            available.iter().any(|p| {
                let p = p.trim();
                s == p
                    || p.strip_suffix('*')
                        .is_some_and(|prefix| s.starts_with(prefix))
            })
        })
        .collect()
}

fn codex_ids(
    platform: &str,
    catalogs: BTreeMap<String, BTreeSet<String>>,
    selected: &[String],
) -> Vec<String> {
    codex_select(platform, available(platform, catalogs), selected)
}

fn codex_select(platform: &str, source: Vec<String>, selected: &[String]) -> Vec<String> {
    let mut ids = select(platform, source, selected);
    ids.retain(|id| {
        !retired(id)
            && !id.contains('*')
            && !openai::media(id)
            && (!id.starts_with("codex-auto-") || selected.contains(id))
    });
    ids
}

fn available(platform: &str, mut catalogs: BTreeMap<String, BTreeSet<String>>) -> Vec<String> {
    if !matches!(platform, "openai") {
        return Vec::new();
    }
    catalogs
        .remove("openai")
        .unwrap_or_default()
        .into_iter()
        .collect()
}

fn item(platform: &str, custom: bool, id: &str) -> Value {
    if platform == "openai" && custom {
        default_model_rows(platform).iter().find(|r| r["id"]==id).cloned().unwrap_or_else(|| {
            json!({"id":id,"object":"model","owned_by":"openai","display_name":id,"created":1704067200,"type":"model"})
        })
    } else {
        json!({"id":id,"type":"model","display_name":id,"created_at":"2024-01-01T00:00:00Z"})
    }
}

#[derive(sqlx::FromRow)]
struct Group {
    id: String,
    platform: String,
    model_forwarding: Option<String>,
    models: Option<String>,
    pinned: Option<String>,
}

async fn groups(auth: &mut usage::Authorized) -> Result<Vec<Group>> {
    let mut ids = Vec::from_iter(auth.row.group_id.clone());
    if let Some(raw) = &auth.row.ordered_groups {
        ids.extend(serde_json::from_str::<Vec<String>>(raw)?);
    }
    let ids = serde_json::to_string(&unique(ids))?;
    Ok(sqlx::query_as(
        "SELECT g.id,g.platform,g.model_forwarding,g.admin_config->'models_list_config' models,
         g.admin_config->'codex_models_manifest_config' pinned
        FROM json_each(?) j JOIN managed_groups g ON g.id=j.value AND g.deleted_at IS NULL ORDER BY j.key",
    )
    .bind(ids)
    .fetch_all(&mut *auth.tx)
    .await?)
}

fn filter_visible(ids: &mut Vec<String>, forwarding: &BTreeMap<String, String>) {
    ids.retain(|s| crate::groups::forwarded_model(forwarding, s).is_none());
}

async fn collect(
    g: &Gateway,
    auth: &mut usage::Authorized,
    groups: &[Group],
    codex: bool,
) -> Result<(Vec<String>, String, bool)> {
    let mut merged = Vec::new();
    let mut platforms = HashSet::new();
    let mut custom = false;
    let mut primary = BTreeMap::new();
    for (index, group) in groups.iter().enumerate() {
        let incomplete = || {
            Error::new(
                503,
                "GROUP_ROUTING_UNAVAILABLE",
                "Group routing data is unavailable",
            )
        };
        let catalogs = group_catalog(&mut auth.tx, &g.store.1, &group.id, &group.platform)
            .await
            .map_err(|_| Error::storage())?;
        let cfg: Value = serde_json::from_str(group.models.as_deref().ok_or_else(incomplete)?)?;
        let selected: Vec<String> = if cfg["enabled"] == true && !cfg["models"].is_null() {
            serde_json::from_value(cfg["models"].clone())?
        } else {
            Vec::new()
        };
        custom |= !selected.is_empty();
        let mut ids = if codex {
            codex_ids(&group.platform, catalogs, &selected)
        } else {
            select(
                &group.platform,
                available(&group.platform, catalogs),
                &selected,
            )
        };
        let forwarding =
            serde_json::from_str(group.model_forwarding.as_deref().ok_or_else(incomplete)?)?;
        let had_ids = !ids.is_empty();
        filter_visible(&mut ids, &forwarding);
        custom |= had_ids && ids.is_empty();
        if index == 0 {
            primary = forwarding;
        }
        platforms.insert(group.platform.as_str());
        merged.extend(ids);
    }
    let mut ids = if groups.is_empty() {
        defaults("")
    } else {
        unique(merged)
    };
    if groups.len() > 1 {
        let had_ids = !ids.is_empty();
        filter_visible(&mut ids, &primary);
        custom |= had_ids && ids.is_empty();
    }
    let platform = if platforms.len() > 1 {
        "openai"
    } else {
        platforms.into_iter().next().unwrap_or("")
    };
    Ok((ids, platform.to_owned(), custom))
}

async fn ordinary(g: &Gateway, auth: &mut usage::Authorized, groups: &[Group]) -> Result<Response> {
    let (ids, platform, custom) = collect(g, auth, groups, false).await?;
    let rows: Vec<Value> = ids
        .iter()
        .filter(|id| !retired(id))
        .map(|id| item(&platform, custom, id))
        .collect();
    Ok((
        [(header::CACHE_CONTROL, "private, no-store")],
        Json(json!({"object":"list","data":rows})),
    )
        .into_response())
}

fn codex_request(path: &str, query: &str) -> bool {
    path == "/backend-api/codex/models"
        || form_urlencoded::parse(query.as_bytes())
            .find(|(k, _)| k == "client_version")
            .is_some_and(|(_, v)| !v.is_empty())
}

fn matches_validator(raw: &str, tag: &str) -> bool {
    raw.split(',').map(str::trim).any(|s| {
        s == "*"
            || s.strip_prefix("W/")
                .or_else(|| s.strip_prefix("w/"))
                .unwrap_or(s)
                .trim()
                == tag
    })
}

fn manifest(body: Vec<u8>, validator: &str) -> Response {
    let tag = format!("\"{:x}\"", Sha256::digest(&body));
    if matches_validator(validator, &tag) {
        (StatusCode::NOT_MODIFIED, [(header::ETAG, tag)]).into_response()
    } else {
        (
            [
                (header::CONTENT_TYPE, "application/json"),
                (header::ETAG, &tag),
            ],
            body,
        )
            .into_response()
    }
}

fn unsupported() -> Error {
    Error::new(
        501,
        "CODEX_MANIFEST_UNAVAILABLE",
        "Codex manifest is not implemented for this group",
    )
}

pub(super) async fn handle(State(g): State<Gateway>, req: Request) -> Result<Response> {
    let (req, _) = req.into_parts();
    let query = req.uri.query().unwrap_or("");
    let (_, _, mut auth) = g.authenticate(&req, !g.store.8.simple_mode, None).await?;
    let groups = groups(&mut auth).await?;
    let result = if codex_request(req.uri.path(), query) {
        let validator = req
            .headers
            .get(header::IF_NONE_MATCH)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if auth.row.group_id.is_none() {
            Ok((StatusCode::UNAUTHORIZED,Json(json!({"error":{"type":"invalid_request_error","message":"API key group is required"}}))).into_response())
        } else if let Some(primary) = groups.first()
            && primary.platform == "openai"
            && !openai::multiple_bindings(auth.row.ordered_groups.as_deref())?
        {
            let version = form_urlencoded::parse(query.as_bytes())
                .find(|(k, _)| k == "client_version")
                .map(|(_, v)| v)
                .unwrap_or_default();
            return openai::response(&g, auth, primary, validator, false, &version).await;
        } else if groups.len() > 1 {
            collect(&g, &mut auth, &groups, true)
                .await
                .and_then(|(ids, _, _)| openai::public_manifest(&ids, validator))
        } else if let [group] = groups.as_slice()
            && group.platform == "openai"
        {
            return openai::response(&g, auth, group, validator, true, "").await;
        } else {
            Err(unsupported())
        }
    } else {
        ordinary(&g, &mut auth, &groups).await
    };
    auth.finish(&g).await?;
    result
}
