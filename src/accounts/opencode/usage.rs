use super::super::{
    Error, Result, crypto,
    dto::{Object, PrivateFields},
};
use crate::auth::keys::Keys;
use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use futures_util::TryStreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::collections::HashMap;

const CHANGED: Error = Error::ProxyFailure(
    StatusCode::CONFLICT,
    "OPENCODE_GO_USAGE_IDENTITY_CHANGED",
    "account identity or proxy changed during refresh; retry",
);
pub(in crate::accounts) const AUTO: &str = "opencode_go_usage_auto_refresh";
pub(in crate::accounts) const SNAPSHOT: &str = "opencode_go_usage_snapshot";

pub(in crate::accounts) fn mount(platform: &str) -> bool {
    matches!(
        platform,
        "openai" | "anthropic" | "kimi" | "zhipu" | "deepseek" | "minimax"
    )
}

pub(in crate::accounts) fn eligible(platform: &str, kind: &str, creds: &Object) -> bool {
    if kind != "apikey" {
        return false;
    }
    if platform == "opencode_go" {
        return creds
            .get("account_mode")
            .and_then(Value::as_str)
            .map(str::trim)
            != Some("zen");
    }
    if !mount(platform) {
        return false;
    }
    let Some(base) = creds.get("base_url").and_then(Value::as_str) else {
        return false;
    };
    // Match the literal official origins and paths before URL normalization.
    base.trim()
        .to_ascii_lowercase()
        .strip_prefix("https://opencode.ai")
        .is_some_and(|suffix| {
            matches!(
                suffix.strip_prefix(":443").unwrap_or(suffix),
                "/zen/go" | "/zen/go/" | "/zen/go/v1" | "/zen/go/v1/"
            )
        })
}

pub(in crate::accounts) fn group(
    keys: &Keys,
    platform: &str,
    kind: &str,
    creds: &Object,
) -> String {
    if eligible(platform, kind, creds)
        && let Some(key) = creds
            .get("api_key")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
    {
        return hex::encode(crypto::tag(keys, b"opencode-go-usage", key.as_bytes()));
    }
    String::new()
}

fn zero_time() -> DateTime<Utc> {
    DateTime::from_timestamp(-62135596800, 0).expect("year one")
}
#[derive(Clone, Deserialize, Serialize)]
struct Window {
    #[serde(default)]
    status: String,
    #[serde(default)]
    percent: f64,
    #[serde(default = "zero_time")]
    resets_at: DateTime<Utc>,
}
impl Default for Window {
    fn default() -> Self {
        Self {
            status: String::new(),
            percent: 0.0,
            resets_at: zero_time(),
        }
    }
}
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
struct Windows {
    rolling: Window,
    weekly: Window,
    monthly: Window,
}

#[derive(Clone, Deserialize, Serialize)]
struct Snapshot {
    status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    data: Option<Windows>,
    #[serde(skip_serializing_if = "Option::is_none")]
    fetched_at: Option<DateTime<Utc>>,
    #[serde(default = "zero_time")]
    last_attempt_at: DateTime<Utc>,
    #[serde(default = "zero_time")]
    next_refresh_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "is_zero")]
    failure_count: i64,
    #[serde(default, skip_serializing_if = "is_zero")]
    http_status: i64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    last_error: String,
}
fn is_zero(n: &i64) -> bool {
    *n == 0
}

#[derive(Default)]
pub(in crate::accounts) struct Managed {
    auto: bool,
    snapshot: Option<Snapshot>,
    auto_source: Value,
    snapshot_source: Value,
}

impl Managed {
    pub(in crate::accounts) fn load(fields: &PrivateFields) -> Self {
        let extra = fields.extra.as_ref();
        let snapshot = extra
            .and_then(|m| m.get(SNAPSHOT))
            .and_then(|v| Snapshot::deserialize(v).ok())
            .filter(|s| matches!(s.status.as_str(), "ok" | "failed" | "unauthorized"))
            .map(|mut s| {
                if !matches!(
                    s.last_error.as_str(),
                    "request_failed"
                        | "empty_response"
                        | "response_host_mismatch"
                        | "redirect_blocked"
                        | "unauthorized"
                        | "forbidden"
                        | "http_error"
                        | "response_read_failed"
                        | "response_too_large"
                        | "invalid_json"
                ) {
                    s.last_error.clear();
                }
                s
            });
        Self {
            auto_source: extra.and_then(|m| m.get(AUTO)).cloned().unwrap_or_default(),
            snapshot_source: extra
                .and_then(|m| m.get(SNAPSHOT))
                .cloned()
                .unwrap_or_default(),
            auto: extra
                .and_then(|m| m.get(AUTO))
                .and_then(Value::as_bool)
                .unwrap_or(false),
            snapshot,
        }
    }
    pub(in crate::accounts) fn view(&self, id: &str, eligible: bool) -> Value {
        let mut v = json!({"account_id":id,"eligible":eligible,"auto_refresh_enabled":eligible && self.auto});
        if eligible && let Some(snapshot) = &self.snapshot {
            v["snapshot"] = json!(snapshot);
        }
        v
    }
}

// Read siblings for all groups on a page in a single indexed query. The latest
// account owns the switch, while the most recent observation owns the snapshot.
pub(in crate::accounts) async fn resolve(
    db: &mut SqliteConnection,
    keys: &Keys,
    tags: &[String],
) -> Result<HashMap<String, Managed>> {
    let mut groups = HashMap::new();
    if tags.is_empty() {
        return Ok(groups);
    }
    let mut rows=sqlx::query_as::<_,(String,String,Vec<u8>)>(
        "SELECT d.opencode_usage_group,a.id,d.envelope FROM upstream_account_data d JOIN managed_upstream_accounts a ON a.id=d.account_id
         WHERE d.opencode_usage_group IN (SELECT value FROM json_each(?)) AND d.opencode_usage_group<>'' AND a.deleted_at IS NULL
         ORDER BY d.updated_at COLLATE directory_time DESC,a.id"
    ).bind(json!(tags).to_string()).fetch(db);
    while let Some((tag, id, sealed)) = rows.try_next().await? {
        let fields = crypto::open(keys, &id, &sealed)?;
        let state = Managed::load(&fields);
        let entry = match groups.entry(tag) {
            std::collections::hash_map::Entry::Vacant(slot) => {
                slot.insert(state);
                continue;
            }
            std::collections::hash_map::Entry::Occupied(slot) => slot.into_mut(),
        };
        if let Some(current) = state.snapshot
            && entry
                .snapshot
                .as_ref()
                .is_none_or(|s| s.last_attempt_at < current.last_attempt_at)
        {
            entry.snapshot = Some(current);
            entry.snapshot_source = state.snapshot_source;
        }
    }
    Ok(groups)
}
