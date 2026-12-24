//! A narrow view of the settings already consumed by the OpenAI gateway.
//! Reuse the normal settings transaction, audit and step-up checks. Compare
//! just the submitted keys so edits in different panels can proceed independently.
use super::{
    Admin, AdminSettings, Error, Json, JsonRejection, State, Store, Value, ok, parse_settings,
};
use serde::Deserialize;
use serde_json::{Map, json};

const EDITABLE: &[&str] = &[
    "allow_user_view_error_requests",
    "allow_ungrouped_key_scheduling",
    "account_scheduling_thresholds",
    "openai_ttft_mode",
    "openai_fast_policy_settings",
    "openai_codex_client_version",
    "openai_codex_version_auto_sync_enabled",
    "min_codex_version",
    "max_codex_version",
    "codex_cli_only_blacklist",
    "codex_cli_only_whitelist",
    "codex_cli_only_allow_app_server_clients",
    "codex_cli_only_engine_fingerprint_signals",
];

fn document(settings: &AdminSettings) -> Value {
    let mut data = json!({
        "allow_user_view_error_requests": settings.public.allow_user_view_error_requests,
        "allow_ungrouped_key_scheduling": settings.allow_ungrouped_key_scheduling,
        "account_scheduling_thresholds": settings.account_scheduling_thresholds,
        "openai_ttft_mode": settings.openai_ttft_mode,
        "openai_fast_policy_settings": settings.openai_fast_policy_settings,
    });
    let versions = json!(settings.codex_versions);
    for key in EDITABLE
        .iter()
        .copied()
        .chain(["openai_codex_client_version_synced"])
    {
        if let Some(value) = versions
            .get(key)
            .or_else(|| settings.codex_restrictions.get(key))
        {
            data[key] = value.clone();
        }
    }
    data
}

pub(super) async fn read(_: Admin, State(store): State<Store>) -> Result<Json<Value>, Error> {
    Ok(ok(document(&store.admin_settings().await?)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Patch {
    changes: Map<String, Value>,
    expected: Map<String, Value>,
}

pub(super) fn check(before: &AdminSettings, expected: &Map<String, Value>) -> Result<(), Error> {
    let current = document(before);
    if expected.iter().any(|(k, old)| current.get(k) != Some(old)) {
        return Err(Error::GatewayRulesConflict);
    }
    Ok(())
}

pub(super) async fn update(
    Admin(who): Admin,
    State(store): State<Store>,
    body: Result<Json<Patch>, JsonRejection>,
) -> Result<Json<Value>, Error> {
    let Patch { changes, expected } = body.map_err(|_| Error::BadInput)?.0;
    if changes.is_empty()
        || changes.len() != expected.len()
        || changes.iter().any(|(k, v)| {
            !EDITABLE.contains(&k.as_str()) || !expected.contains_key(k) || v.is_null()
        })
        || changes.contains_key("min_codex_version") != changes.contains_key("max_codex_version")
        || changes
            .get("openai_ttft_mode")
            .is_some_and(|v| !matches!(v.as_str(), Some("visible" | "semantic")))
        || changes
            .get("account_scheduling_thresholds")
            .is_some_and(|v| v.get("openai").is_none())
    {
        return Err(Error::BadInput);
    }
    let changes = parse_settings(changes)?;
    let saved = store
        .update_settings(&who, &changes, Some(&expected))
        .await?;
    Ok(ok(document(&saved)))
}
