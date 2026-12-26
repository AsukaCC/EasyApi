//! Account-only transfer. Both directions use the same allowlists: new local
//! scheduling, proxy or group fields must never become portable by accident.
use super::{
    Bundle, Error, Result, crypto,
    dto::{Object, Row},
};
use crate::{
    auth::keys::Keys,
    proxies::{BackupAccount, BackupProxy},
};
use futures_util::TryStreamExt;
use serde::Deserialize;
use serde_json::Value;
use sqlx::SqliteConnection;
use std::collections::HashSet;

pub(super) const KIND: &str = "easyapi-account-config";
pub(super) const INVALID: &str = "Invalid portable account settings";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigFile {
    #[serde(rename = "type")]
    kind: String,
    version: i64,
    accounts: Vec<BackupAccount>,
    #[serde(default)]
    skipped_shadows: i64,
}

pub(super) fn decode(raw: &str) -> Result<Bundle<BackupProxy, BackupAccount>> {
    // A legacy backup always has a proxies array. Keep its parser, validation
    // and source-bound migration contract intact.
    if let Ok(bundle) = serde_json::from_str::<Bundle<BackupProxy, BackupAccount>>(raw) {
        bundle.check()?;
        return Ok(bundle);
    }
    let file: ConfigFile =
        serde_json::from_str(raw).map_err(|_| Error::Bad("Invalid import request"))?;
    if file.kind != KIND || file.version != 1 || file.accounts.is_empty() {
        return Err(Error::Bad(INVALID));
    }
    if file.accounts.len() > 10_000 {
        return Err(Error::TooLarge);
    }
    Ok(Bundle {
        kind: file.kind,
        version: file.version,
        exported_at: String::new(),
        proxies: Vec::new(),
        accounts: file.accounts,
        skipped_shadows: file.skipped_shadows,
    })
}

// Provider identity claims are part of OAuth authentication. Local record
// identifiers, rate limits, runtime probes and quota counters are never copied.
const AUTH: &[&str] = &[
    "auth_mode",
    "openai_auth_mode",
    "login_username",
    "login_password",
    "login_totp_secret",
    "access_token",
    "refresh_token",
    "id_token",
    "token_type",
    "scope",
    "expires_at",
    "expires_in",
    "client_id",
    "chatgpt_account_id",
    "chatgpt_user_id",
    "chatgpt_account_is_fedramp",
    "organization_id",
    "session_token",
    "session_expires_at",
    "device_id",
];
const CONNECTION: &[&str] = &[
    "model_mapping",
    "compact_model_mapping",
    "model_forwarding",
    "model_reasoning_efforts",
    "api_protocol",
    "user_agent",
    super::dto::OPENAI_CAPABILITIES,
    super::header_overrides::ENABLED,
    super::header_overrides::MAPPING,
];
const OPTIONS: &[&str] = &[
    "openai_responses_mode",
    "openai_compact_mode",
    "openai_responses_flatten_namespaces",
    "openai_chat_reasoning_content",
    "openai_chat_session_id",
    "openai_ws_force_http",
    "openai_oauth_responses_websockets_v2_mode",
    "openai_oauth_responses_websockets_v2_enabled",
    "responses_websockets_v2_enabled",
    "openai_ws_enabled",
    "openai_oauth_passthrough",
    "openai_passthrough",
    "openai_image_size_tiers",
    "codex_image_generation_bridge",
    "codex_image_generation_bridge_enabled",
    "codex_image_generation_explicit_tool_policy",
    "codex_cli_only",
    "codex_cli_only_allow_app_server",
    "codex_cli_only_allowed_clients",
    "codex_fingerprint_mode",
    "model_forwarding",
    super::dto::REQUEST_ID_HEADER,
];

pub(super) fn retain_core(kind: &str, credentials: &mut Object, extra: Option<&mut Object>) {
    let agent = kind == "oauth"
        && credentials.get("auth_mode").and_then(Value::as_str) == Some("agentIdentity");
    credentials.retain(|key, _| {
        let key = key.as_str();
        super::dto::PUBLIC_CREDENTIAL_FIELDS.contains(&key)
            || CONNECTION.contains(&key)
            || (kind == "oauth" && AUTH.contains(&key))
            || (agent && matches!(key, "agent_runtime_id" | "agent_private_key"))
            || (kind == "apikey" && key == "api_key")
    });
    if let Some(extra) = extra {
        extra.retain(|key, _| OPTIONS.contains(&key.as_str()));
    }
}

pub(super) fn prepare(row: &mut Row) -> bool {
    if row.platform != "openai"
        || !matches!(row.kind.as_str(), "oauth" | "apikey")
        || row.proxy_key.is_some()
        || row.subscription_deadline_at.is_some()
    {
        return false;
    }
    retain_core(&row.kind, &mut row.credentials, row.extra.as_mut());
    let has = |k: &str| {
        row.credentials
            .get(k)
            .and_then(Value::as_str)
            .is_some_and(|s| !s.trim().is_empty())
    };
    let valid = if row.kind == "apikey" {
        has("api_key")
    } else {
        has("access_token")
            || has("refresh_token")
            || has("session_token")
            || (has("agent_runtime_id")
                && has("agent_private_key")
                && has("chatgpt_account_id")
                && has("chatgpt_user_id"))
            || (has("login_password") && (has("login_username") || has("email")))
    };
    // Mirror the OpenAI create form, not the source instance's scheduler.
    row.auto_pause_on_expired = None;
    row.rate_multiplier = None;
    row.concurrency = 10;
    row.priority = 1;
    valid
}

// The legacy credential tag covers the entire original map. A normal export
// strips private, instance-specific fields. Index only matching names, once
// per batch, so importing that export back into its source stays idempotent.
pub(super) async fn existing_tags(
    db: &mut SqliteConnection,
    keys: &Keys,
    accounts: &[Value],
) -> Result<HashSet<Vec<u8>>> {
    let names: HashSet<_> = accounts
        .iter()
        .filter_map(|row| row.get("name")?.as_str())
        .collect();
    let mut rows = sqlx::query_as::<_, (String, String, Vec<u8>)>(
        "SELECT a.id, a.account_type, d.envelope
         FROM upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id
         WHERE a.platform='openai' AND a.deleted_at IS NULL AND a.parent_account_id IS NULL
           AND a.account_type IN ('oauth', 'apikey') AND a.name IN (SELECT value FROM json_each(?))",
    ).bind(serde_json::to_string(&names).map_err(|_| Error::Storage)?).fetch(db);
    let mut tags = HashSet::new();
    while let Some((id, kind, envelope)) = rows.try_next().await? {
        let mut fields = crypto::open(keys, &id, &envelope)?.credentials;
        retain_core(&kind, &mut fields, None);
        tags.insert(crypto::credential_tag(keys, "openai", &kind, &fields)?);
    }
    Ok(tags)
}
