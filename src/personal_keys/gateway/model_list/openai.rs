use super::{Error, Gateway, Group, Result, manifest, mapped, retired, usage};
use crate::accounts::codex_catalog::{self, Member};
use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
#[path = "profiles.rs"]
mod profiles;
pub(in crate::personal_keys::gateway) use profiles::codex_instructions;
#[path = "remote.rs"]
mod remote;
pub(crate) use remote::ManifestCache;

pub(in crate::personal_keys::gateway) fn multiple_bindings(raw: Option<&str>) -> Result<bool> {
    let ids: Vec<String> = serde_json::from_str(raw.unwrap_or("[]"))?;
    Ok(super::unique(ids).len() > 1)
}

fn incomplete() -> Error {
    Error::new(
        503,
        "GROUP_ROUTING_UNAVAILABLE",
        "Group routing data is unavailable",
    )
}

fn configured(members: &[Member], selected: &[String]) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    for member in members.iter().filter(|member| member.visible) {
        for (id, target) in &member.mapping {
            let id = id.trim();
            if !id.is_empty() && !id.contains('*') && !retired(id) && !retired(target) {
                ids.insert(id.to_owned());
            }
        }
        for id in selected.iter().map(|id| id.trim()) {
            if !id.is_empty()
                && !id.contains('*')
                && !retired(id)
                && mapped(&member.mapping, id).is_some_and(|t| !t.trim().is_empty() && !retired(t))
            {
                ids.insert(id.to_owned());
            }
        }
    }
    ids
}

pub(super) use crate::accounts::codex_catalog::dedicated_media as media;

pub(super) fn public_manifest(ids: &[String], validator: &str) -> Result<Response> {
    // Multi-group manifests and OpenCode Go have no matching platform catalog accounts.
    let models = ids
        .iter()
        .map(|id| profiles::descriptor(id, id, &[]))
        .collect::<Vec<_>>();
    Ok(manifest(
        serde_json::to_vec(&json!({"models":models}))?,
        validator,
    ))
}

fn no_accounts(pinned: bool) -> Response {
    let message = if pinned {
        "No available pinned OpenAI accounts"
    } else {
        "No available OpenAI accounts"
    };
    (
        StatusCode::SERVICE_UNAVAILABLE,
        Json(json!({"error":{"type":"upstream_error","message":message}})),
    )
        .into_response()
}

enum Prepared {
    Local(Response),
    Remote(remote::Plan),
}

pub(super) async fn response(
    g: &Gateway,
    mut auth: usage::Authorized,
    group: &Group,
    validator: &str,
    routed: bool,
    version: &str,
) -> Result<Response> {
    let prepared = prepare(g, &mut auth, group, validator, routed, version).await;
    auth.finish(g).await?;
    match prepared? {
        Prepared::Local(resp) => Ok(resp),
        Prepared::Remote(plan) => plan.run(g, &group.id, version, validator).await,
    }
}

async fn prepare(
    g: &Gateway,
    auth: &mut usage::Authorized,
    group: &Group,
    validator: &str,
    routed: bool,
    version: &str,
) -> Result<Prepared> {
    let members = codex_catalog::members(&mut auth.tx, &g.store.1, &group.id, &group.platform)
        .await
        .map_err(|_| Error::storage())?;
    let cfg: Value = serde_json::from_str(group.models.as_deref().ok_or_else(incomplete)?)?;
    let selected: Vec<String> = if cfg["enabled"] == true && !cfg["models"].is_null() {
        serde_json::from_value(cfg["models"].clone())?
    } else {
        Vec::new()
    };
    let ids: Vec<String> = if routed {
        let has_passthrough = members.iter().any(|m| m.visible && m.passthrough);
        let names: BTreeSet<String> = members
            .iter()
            .filter(|m| m.visible && !has_passthrough)
            .flat_map(|m| m.mapping.iter())
            .filter(|(name, target)| !retired(name) && !retired(target))
            .map(|(name, _)| name.clone())
            .collect();
        super::codex_select(&group.platform, names.into_iter().collect(), &selected)
    } else {
        configured(&members, &selected).into_iter().collect()
    };
    if routed || !ids.is_empty() {
        let forwarding: BTreeMap<String, String> =
            serde_json::from_str(group.model_forwarding.as_deref().ok_or_else(incomplete)?)?;
        let visible = ids.iter().filter(|id| {
            !media(id)
                && !retired(id)
                && !id.contains('*')
                && (!id.starts_with("codex-auto-") || selected.contains(id))
                && (selected.is_empty() || selected.contains(id))
                && crate::groups::forwarded_model(&forwarding, id).is_none()
        });
        let mut models = Vec::new();
        for id in visible {
            let target = profiles::metadata_model(id, &members);
            if media(target) || retired(target) {
                continue;
            }
            models.push(profiles::descriptor(id, target, &members));
        }
        return Ok(Prepared::Local(manifest(
            serde_json::to_vec(&json!({"models":models}))?,
            validator,
        )));
    }
    let pinned: Value = serde_json::from_str(group.pinned.as_deref().ok_or_else(incomplete)?)?;
    let scheduler_available = members.iter().any(|m| m.visible);
    let mut fixed = None;
    if pinned["enabled"] == true
        && pinned["account_ids"]
            .as_array()
            .is_some_and(|ids| !ids.is_empty())
    {
        let mut projections = [json!({"id":group.id,"codex_models_manifest_config":pinned})];
        crate::groups::routing_ids::resolve(&mut auth.tx, &mut projections).await?;
        let cfg = &projections[0]["codex_models_manifest_config"];
        let ids: Vec<String> = serde_json::from_value(cfg["account_ids"].clone())?;
        let mut eligible: BTreeMap<_, _> = members
            .into_iter()
            .filter(|m| m.pin_eligible)
            .map(|m| (m.id.clone(), m))
            .collect();
        let mut requests = Vec::new();
        for id in super::unique(ids) {
            let Some(member) = eligible.remove(&id) else {
                continue;
            };
            let request = codex_catalog::manifest_request(&mut auth.tx, &g.store, &id, version)
                .await
                .map_err(|_| Error::storage())?;
            requests.push((member, request));
        }
        if requests.is_empty() && cfg["fallback_to_scheduler"] != true {
            return Ok(Prepared::Local(no_accounts(true)));
        }
        if !requests.is_empty() {
            fixed = Some(remote::Pinned {
                requests,
                fallback: cfg["fallback_to_scheduler"] == true,
            });
        }
    }
    if fixed.is_none() && !scheduler_available {
        return Ok(Prepared::Local(no_accounts(false)));
    }
    let forwarding =
        serde_json::from_str(group.model_forwarding.as_deref().ok_or_else(incomplete)?)?;
    Ok(Prepared::Remote(remote::Plan {
        fixed,
        selected,
        forwarding,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn configured_uses_visible_explicit_and_selected_wildcard_names() {
        let make = |visible: bool, pairs: &[(&str, &str)]| Member {
            id: "id".into(),
            platform: "openai".into(),
            openai_official: true,
            grok_official: None,
            pin_eligible: true,
            visible,
            api_key: true,
            raw_chat: false,
            oauth: false,
            passthrough: false,
            forwarding: Default::default(),
            synced_models: Default::default(),
            mapping: pairs
                .iter()
                .map(|(s, t)| (s.to_string(), t.to_string()))
                .collect(),
        };
        let members = [
            make(
                true,
                &[
                    ("a-*", "ok"),
                    ("explicit", "ok"),
                    ("retired", "gpt-5.4"),
                    ("a-retired", "gpt-5.5"),
                ],
            ),
            make(false, &[("cooldown", "ok")]),
        ];
        assert_eq!(
            configured(&members, &["a-picked".into(), "a-retired".into()])
                .into_iter()
                .collect::<Vec<_>>(),
            ["a-picked", "explicit"]
        );
        assert!(media("models/gemini-3.1-flash-image-preview"));
        assert!(media("xai/grok-imagine-video"));
        assert!(!media("gemini-3.1-flash-imageable"));
    }
}
