mod activity;
pub(super) mod legacy;
pub(crate) use activity::Pending;
mod session;
mod snapshot;
#[cfg(test)]
mod tests;
pub(crate) use session::SessionCipher;

use super::{
    Error, Result, crypto,
    dto::{Object, PrivateFields},
};
#[cfg(feature = "legacy-postgres")]
use crate::Store;
use crate::{auth::keys::Keys, proxies};
use axum::http::StatusCode;
use futures_util::TryStreamExt;
use serde::Deserialize;
use serde_json::{Value, json};
use snapshot::Snapshot;
use sqlx::SqliteConnection;
use std::collections::HashMap;

const SESSION: &str = "ollama_cloud_usage_session";
const AUTO: &str = "ollama_cloud_usage_auto_refresh";
pub(super) const SNAPSHOT: &str = "ollama_cloud_usage_snapshot";
const NO_FIXED_KEY: Error = Error::ProxyFailure(
    StatusCode::BAD_REQUEST,
    "OLLAMA_CLOUD_USAGE_ENCRYPTION_KEY_NOT_CONFIGURED",
    "cannot store an Ollama web session without a fixed TOTP_ENCRYPTION_KEY",
);
const CHANGED: Error = Error::ProxyFailure(
    StatusCode::CONFLICT,
    "OLLAMA_CLOUD_USAGE_IDENTITY_CHANGED",
    "account identity or Ollama web session changed during refresh; retry",
);

pub(super) fn eligible(platform: &str, kind: &str, creds: &Object) -> bool {
    if kind != "apikey" || !super::opencode::usage::mount(platform) {
        return false;
    }
    let Some(base) = creds.get("base_url").and_then(Value::as_str) else {
        return false;
    };
    let base = base.trim();
    let origin = base.strip_suffix("/v1").unwrap_or(base);
    [
        "https://ollama.com",
        "https://www.ollama.com",
        "https://ollama.com:443",
        "https://www.ollama.com:443",
    ]
    .iter()
    .any(|allowed| origin.eq_ignore_ascii_case(allowed))
}
pub(super) fn group(keys: &Keys, platform: &str, kind: &str, creds: &Object) -> String {
    if eligible(platform, kind, creds)
        && let Some(key) = creds
            .get("api_key")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
    {
        return hex::encode(crypto::tag(keys, b"ollama-cloud-usage", key.as_bytes()));
    }
    String::new()
}
pub(super) const MANAGED_FIELDS: [&str; 3] = [SESSION, AUTO, SNAPSHOT];
pub(super) fn clear(extra: &mut Object) {
    for name in MANAGED_FIELDS {
        extra.remove(name);
    }
}

#[derive(Default)]
pub(super) struct Managed {
    values: Object,
    snapshot: Option<Snapshot>,
}
impl Managed {
    pub(super) fn load(fields: &PrivateFields) -> Self {
        let mut values = Object::new();
        if let Some(extra) = &fields.extra {
            for key in MANAGED_FIELDS {
                if let Some(value) = extra.get(key) {
                    values.insert(key.into(), value.clone());
                }
            }
        }
        let snapshot = values.get(SNAPSHOT).and_then(Snapshot::read);
        Self { values, snapshot }
    }
    fn configured(&self) -> bool {
        self.values
            .get(SESSION)
            .and_then(Value::as_str)
            .is_some_and(|s| !s.trim().is_empty())
    }
    fn enabled(&self) -> bool {
        self.configured() && self.values.get(AUTO).and_then(Value::as_bool) == Some(true)
    }
    pub(super) fn view(&self, id: &str, eligible: bool, keys: &Keys) -> Value {
        let mut view = json!({"account_id":id,"eligible":eligible,"configured":eligible && self.configured(),"auto_refresh_enabled":eligible && self.enabled(),"encryption_key_configured":keys.ollama_session.is_some()});
        if eligible && let Some(snapshot) = &self.snapshot {
            view["snapshot"] = json!(snapshot);
        }
        view
    }
    fn merge(&mut self, mut other: Self) {
        if !other.configured() {
            return;
        }
        if !self.configured() {
            *self = other;
            return;
        }
        if self.values[SESSION] == other.values[SESSION]
            && let Some(snapshot) = other.snapshot.take()
            && self
                .snapshot
                .as_ref()
                .is_none_or(|old| old.last_attempt_at < snapshot.last_attempt_at)
        {
            self.snapshot = Some(snapshot);
            self.values.insert(
                SNAPSHOT.into(),
                other.values.remove(SNAPSHOT).expect("decoded observation"),
            );
        }
    }
}
pub(super) async fn resolve(
    db: &mut SqliteConnection,
    keys: &Keys,
    tags: &[String],
) -> Result<HashMap<String, Managed>> {
    let mut groups = HashMap::<String, Managed>::new();
    if tags.is_empty() {
        return Ok(groups);
    }
    let mut rows=sqlx::query_as::<_,(String,String,String,String,Vec<u8>)>("SELECT d.ollama_usage_group,a.id,a.platform,a.account_type,d.envelope FROM upstream_account_data d JOIN managed_upstream_accounts a ON a.id=d.account_id LEFT JOIN account_import_origins b ON b.account_id=a.id WHERE d.ollama_usage_group IN (SELECT value FROM json_each(?)) AND d.ollama_usage_group<>'' AND a.deleted_at IS NULL ORDER BY d.updated_at COLLATE directory_time DESC,coalesce(b.source_account_id,a.id),a.id")
        .bind(json!(tags).to_string()).fetch(db);
    while let Some((tag, id, platform, kind, sealed)) = rows.try_next().await? {
        let fields = crypto::open(keys, &id, &sealed)?;
        if group(keys, &platform, &kind, &fields.credentials) != tag {
            return Err(CHANGED);
        }
        groups.entry(tag).or_default().merge(Managed::load(&fields));
    }
    Ok(groups)
}
