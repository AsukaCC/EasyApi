//! Check every submitted field against the account's current memberships under the write lock.
use super::{Error, Input, Result, Store};
use crate::{accounts::proxy_selection::Selection, settings::ScopedKeyPolicy};
use axum::http::StatusCode;
use serde::de::DeserializeOwned;
use serde_json::{Value, value::RawValue};
use sqlx::{Sqlite, Transaction};
use std::collections::{BTreeMap, BTreeSet};

pub(in crate::accounts) type Fields<'a> = BTreeMap<String, &'a RawValue>;
pub(in crate::accounts) fn fields(bytes: &[u8]) -> Result<Fields<'_>> {
    serde_json::from_slice(bytes).map_err(|_| Error::Bad("请求格式无效"))
}

const BAD: Error = Error::Bad("请求参数无效");
const MISSING: Error = Error::ProxyFailure(StatusCode::NOT_FOUND, "", "账户不存在");
const DENIED: Error = Error::ProxyFailure(StatusCode::FORBIDDEN, "", "操作未授权");

pub(in crate::accounts) fn public_error(err: Error) -> Error {
    match err {
        Error::Bad(_) | Error::ProxyFailure(StatusCode::BAD_REQUEST, ..) => BAD,
        Error::Denied | Error::ProxyFailure(StatusCode::FORBIDDEN, ..) => DENIED,
        Error::AccountNotFound | Error::ProxyFailure(StatusCode::NOT_FOUND, ..) => MISSING,
        Error::Conflict | Error::ProxyFailure(StatusCode::CONFLICT, ..) => {
            Error::ProxyFailure(StatusCode::CONFLICT, "", "账户正在处理，请稍后重试")
        }
        _ => Error::ProxyFailure(StatusCode::SERVICE_UNAVAILABLE, "", "账户服务暂不可用"),
    }
}

fn decode<T: DeserializeOwned>(raw: &RawValue) -> Result<T> {
    serde_json::from_str(raw.get()).map_err(|_| BAD)
}

pub(in crate::accounts) struct Patch {
    input: Input,
    proxy: Selection,
    permissions: BTreeSet<&'static str>,
}

pub(in crate::accounts) fn credential_patch(
    raw: &RawValue,
    permissions: &mut BTreeSet<&'static str>,
    creating: bool,
) -> Result<super::dto::Object> {
    let fields: Fields<'_> = serde_json::from_str(raw.get()).map_err(|_| BAD)?;
    if fields.is_empty() {
        return Err(BAD);
    }
    let mut patch = super::dto::Object::new();
    for (name, raw) in fields {
        let value: Value = decode(raw)?;
        let permission = match name.as_str() {
            "login_username" | "login_password" | "login_totp_secret"
                if !creating && value.as_str().is_some_and(|s| s.len() <= 4096) =>
            {
                "accounts.login.write"
            }
            "api_key" | "access_token" | "refresh_token" | "id_token" | "session_key"
                if value.is_null() || value.as_str().is_some_and(|s| s.len() <= 65536) =>
            {
                "accounts.credentials"
            }
            "base_url" if value.is_null() || value.as_str().is_some_and(|s| s.len() <= 65536) => {
                "accounts.network"
            }
            "model_mapping" => {
                if raw.get().len() > 65536
                    || !value.is_null()
                        && !value.as_object().is_some_and(|m| {
                            m.iter().all(|(k, v)| {
                                !k.trim().is_empty()
                                    && v.as_str().is_some_and(|s| !s.trim().is_empty())
                            })
                        })
                {
                    return Err(BAD);
                }
                "accounts.models.write"
            }
            "email"
            | "chatgpt_account_id"
            | "chatgpt_user_id"
            | "organization_id"
            | "plan_type"
            | "subscription_expires_at"
            | "client_id"
                if value.is_null() || value.as_str().is_some_and(|s| s.len() <= 4096) =>
            {
                "accounts.credentials"
            }
            "expires_at" if value.as_i64().is_some_and(|t| t >= 0) => "accounts.credentials",
            _ => return Err(BAD),
        };
        permissions.insert(permission);
        patch.insert(name, value);
    }
    crate::accounts::login_records::normalize(&mut patch).map_err(|_| BAD)?;
    Ok(patch)
}

struct Resource {
    id: String,
    platform: String,
    kind: String,
    status: String,
    linked: bool,
    groups: Vec<String>,
}

impl Resource {
    async fn load(db: &mut sqlx::SqliteConnection, raw: &str) -> Result<Self> {
        let id = super::account_id(raw).map_err(|_| MISSING)?;
        let (platform, kind, status, linked, memberships): (String, String, String, bool, String) = sqlx::query_as(
            "SELECT a.platform,a.account_type,d.status,a.parent_account_id IS NOT NULL OR EXISTS(
             SELECT 1 FROM managed_upstream_accounts child WHERE child.parent_account_id=a.id AND child.quota_dimension='spark' AND child.deleted_at IS NULL),
             (SELECT json_group_array(group_id ORDER BY priority,group_id) FROM upstream_account_groups WHERE account_id=a.id)
             FROM managed_upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id
             WHERE a.id=? AND a.deleted_at IS NULL")
            .bind(&id).fetch_optional(db).await?.ok_or(MISSING)?;
        let groups = serde_json::from_str(&memberships).map_err(|_| Error::Storage)?;
        Ok(Self {
            id,
            platform,
            kind,
            status,
            linked,
            groups,
        })
    }
}

pub(in crate::accounts) async fn authorize_action(
    db: &mut sqlx::SqliteConnection,
    raw: &str,
    policy: &ScopedKeyPolicy,
    action: &str,
) -> Result<(String, String)> {
    let r = Resource::load(db, raw).await?;
    if !policy.allows_account(action, &r.platform, &r.kind, &r.groups) {
        return Err(MISSING);
    }
    if r.linked {
        return Err(DENIED);
    }
    Ok((r.id, r.status))
}

impl Patch {
    pub(in crate::accounts) fn parse(fields: &Fields<'_>) -> Result<Self> {
        if fields.is_empty() {
            return Err(BAD);
        }
        let mut input = Input {
            scoped_patch: true,
            ..Default::default()
        };
        let mut permissions = BTreeSet::new();
        let mut proxy = Selection::default();
        for (key, raw) in fields {
            let permission = match key.as_str() {
                "name" => {
                    input.name = decode(raw)?;
                    "accounts.update"
                }
                "notes" => {
                    input.notes = decode(raw)?;
                    "accounts.update"
                }
                "status" => {
                    let s: String = decode(raw)?;
                    if !matches!(s.as_str(), "active" | "inactive" | "error") {
                        return Err(BAD);
                    }
                    input.status = Some(s);
                    "accounts.status"
                }
                "schedulable" => {
                    input.schedulable = decode(raw)?;
                    "accounts.status"
                }
                "concurrency" => {
                    input.concurrency = decode(raw)?;
                    "accounts.schedule"
                }
                "priority" => {
                    input.priority = decode(raw)?;
                    "accounts.schedule"
                }
                "expires_at" => {
                    input.expires_at = decode(raw)?;
                    "accounts.schedule"
                }
                "load_factor" => {
                    input.load_factor = decode(raw)?;
                    "accounts.schedule"
                }
                "auto_pause_on_expired" => {
                    input.auto_pause_on_expired = decode(raw)?;
                    "accounts.schedule"
                }
                "rate_multiplier" => {
                    let rate = decode(raw)?;
                    crate::groups::account_rate(&rate).ok_or(BAD)?;
                    input.rate_multiplier = Some(rate);
                    "accounts.rate.write"
                }
                "group_ids" => {
                    input.group_ids = decode(raw)?;
                    "accounts.groups"
                }
                "proxy_id" => {
                    // In a restricted patch null behaves like an omitted pointer. An
                    // empty string explicitly clears the binding.
                    let id: Option<String> = decode(raw)?;
                    input.proxy_id = id.map(Some);
                    "accounts.network"
                }
                "proxy_mode" => {
                    proxy.proxy_mode = decode(raw)?;
                    "accounts.network"
                }
                "random_proxy" => {
                    proxy.random_proxy = decode(raw)?;
                    "accounts.network"
                }
                "credentials" => {
                    input.credentials = Some(credential_patch(raw, &mut permissions, false)?);
                    continue;
                }
                _ => return Err(BAD),
            };
            permissions.insert(permission);
        }
        Ok(Self {
            input,
            proxy,
            permissions,
        })
    }

    pub(in crate::accounts) async fn apply(
        &self,
        store: &Store,
        mut tx: Transaction<'_, Sqlite>,
        raw: &str,
        policies: &[&ScopedKeyPolicy],
    ) -> Result<Value> {
        let Resource {
            id,
            platform,
            kind,
            linked,
            groups,
            ..
        } = Resource::load(&mut tx, raw).await?;
        if policies.is_empty()
            || policies
                .iter()
                .any(|p| !p.account_in_scope(&platform, &kind, &groups))
        {
            return Err(MISSING);
        }
        if linked
            || !self.permissions.iter().all(|action| {
                policies
                    .iter()
                    .all(|p| p.allows_account(action, &platform, &kind, &groups))
            })
        {
            return Err(DENIED);
        }
        let mut input = self.input.clone();
        if let Some(requested) = input.group_ids.take() {
            let allowed = |g: &str| {
                policies.iter().all(|p| {
                    p.allows_account_group("accounts.groups", &platform, &kind, &groups, g)
                })
            };
            let mut merged: Vec<_> = groups.iter().filter(|g| !allowed(g)).cloned().collect();
            for group in requested {
                if !allowed(&group) {
                    return Err(DENIED);
                }
                if !merged.contains(&group) {
                    merged.push(group);
                }
            }
            input.group_ids = Some(merged);
        }
        if self.permissions.contains(&"accounts.network") {
            let requested = input.proxy_id.take().flatten();
            input.proxy_id = self
                .proxy
                .select(&mut tx, requested, false)
                .await?
                .map(Some);
        }
        super::update(store, tx, &id, input).await
    }
}
