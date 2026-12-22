//! The upstream restricted handler writes directly, outside the full administrator's
//! idempotency wrapper. Bind only groups the caller explicitly requested.
use super::{Error, Input, Result, Store};
use crate::accounts::{
    edit::scoped::{credential_patch, fields},
    privacy::CreationScope,
    proxy_selection::Selection,
};
use crate::settings::ScopedKeyPolicy;
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::collections::BTreeSet;

const BAD: Error = Error::Bad("请求参数无效");

pub(super) async fn create(
    store: &Store,
    db: &mut SqliteConnection,
    policy: &ScopedKeyPolicy,
    fingerprint: String,
    bytes: &[u8],
) -> Result<(Value, Option<(String, CreationScope)>)> {
    let fields = fields(bytes)?;
    let mut input: Input = serde_json::from_slice(bytes).map_err(|_| BAD)?;
    let proxy: Selection = serde_json::from_slice(bytes).map_err(|_| BAD)?;
    if input.name.trim().is_empty()
        || !super::dto::valid_new_name(&input.name)
        || !fields.contains_key("group_ids")
        || input.concurrency < 0
        || input.priority < 0
        || !crate::accounts::managed_platform(&input.platform)
        || !matches!(
            input.kind.as_str(),
            "oauth" | "setup-token" | "apikey" | "upstream" | "bedrock" | "service_account"
        )
    {
        return Err(BAD);
    }
    let mut permissions = BTreeSet::from(["accounts.create"]);
    for (key, raw) in &fields {
        let permission = match key.as_str() {
            "name" | "notes" | "type" | "platform" | "group_ids" => continue,
            "concurrency" | "priority" | "load_factor" | "expires_at" | "subscription_deadline_at" | "auto_pause_on_expired" => {
                "accounts.schedule"
            }
            "rate_multiplier"
                if input
                    .rate_multiplier
                    .as_ref()
                    .and_then(crate::groups::account_rate)
                    .is_some() =>
            {
                "accounts.rate.write"
            }
            "proxy_id" | "proxy_mode" | "random_proxy" => "accounts.network",
            "credentials" => {
                input.credentials = credential_patch(raw, &mut permissions, true)?;
                continue;
            }
            "extra" if input.platform == "openai" && input.kind == "oauth" => {
                let options = input.extra.as_mut().ok_or(BAD)?;
                if options.is_empty()
                    || !options.iter().all(|(k, v)| match k.as_str() {
                        "email" | "privacy_mode" => v.as_str().is_some_and(|s| s.len() <= 512),
                        "openai_long_context_billing_enabled"
                        | "openai_oauth_responses_websockets_v2_enabled" => v.is_boolean(),
                        "openai_oauth_responses_websockets_v2_mode" => matches!(
                            v.as_str(),
                            Some(
                                "off"
                                    | "shared"
                                    | "dedicated"
                                    | "ctx_pool"
                                    | "passthrough"
                                    | "http_bridge"
                            )
                        ),
                        _ => false,
                    })
                {
                    return Err(BAD);
                }
                options.remove("privacy_mode");
                "accounts.options.write"
            }
            _ => return Err(BAD),
        };
        permissions.insert(permission);
    }

    let groups = input.group_ids.as_deref().unwrap_or_default();
    if permissions
        .iter()
        .any(|p| !policy.allows_account(p, &input.platform, &input.kind, groups))
        || groups.iter().any(|g| {
            !policy.allows_account_group("accounts.create", &input.platform, &input.kind, groups, g)
        })
    {
        return Err(Error::Denied);
    }
    input.proxy_id = proxy.select(db, input.proxy_id.take(), true).await?;
    let privacy = (input.kind == "oauth"
        && crate::accounts::managed_platform(&input.platform)
        && input
            .credentials
            .get("access_token")
            .and_then(Value::as_str)
            .is_some_and(|v| !v.trim().is_empty()))
    .then(|| CreationScope {
        fingerprint,
        platform: input.platform.clone(),
        permissions,
    });
    let detail = input.insert(db, store, true).await?;
    let id = detail["id"].as_str().ok_or(Error::Storage)?;
    Ok((
        json!({"id":id, "status":detail["status"]}),
        privacy.map(|scope| (id.to_owned(), scope)),
    ))
}
