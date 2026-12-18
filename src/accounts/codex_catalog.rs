use super::{Error, Result, crypto, models::model_map};
use crate::auth::keys::Keys;
use futures_util::TryStreamExt;
use serde::Deserialize;
use serde_json::Value;
use sqlx::SqliteConnection;
use std::collections::BTreeMap;

#[derive(Default, Deserialize)]
pub(crate) struct Metadata {
    pub display_name: Option<String>,
    pub description: Option<String>,
    pub reasoning: Option<bool>,
    pub default_reasoning_level: Option<String>,
    pub supported_reasoning_levels: Option<Vec<String>>,
    pub input_modalities: Option<Vec<String>>,
    pub context_window: Option<i64>,
    pub max_context_window: Option<i64>,
    pub codex_tool_capabilities: Option<BTreeMap<String, Value>>,
}

pub(crate) struct Member {
    pub id: String,
    pub platform: String,
    pub openai_official: bool,
    pub grok_official: Option<bool>,
    pub pin_eligible: bool,
    pub visible: bool,
    pub api_key: bool,
    pub raw_chat: bool,
    pub oauth: bool,
    pub passthrough: bool,
    pub forwarding: BTreeMap<String, String>,
    pub synced_models: BTreeMap<String, Metadata>,
    pub mapping: BTreeMap<String, String>,
}

/// Classifies an account's text endpoint for catalog metadata only.
fn grok_official(base: &str, oauth: bool) -> bool {
    if base.trim().is_empty() {
        return true;
    }
    let Ok(url) = reqwest::Url::parse(base.trim()) else {
        return oauth;
    };
    if oauth
        && (!url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || url.host_str().is_none())
    {
        return true;
    }
    let host = url.host_str().unwrap_or("").trim_end_matches('.');
    matches!(host, "api.x.ai" | "cli-chat-proxy.grok.com") || host.ends_with(".api.x.ai")
}

impl Member {
    fn forwarded(&self, public: &str) -> Option<&str> {
        super::model_forwarding::resolve(&self.forwarding, public)
    }

    fn mapped(&self, public: &str) -> Option<&str> {
        let normalized = match (self.platform.as_str(), public.trim()) {
            ("gemini" | "antigravity", "gemini-3.1-pro-preview-customtools") => {
                "gemini-3.1-pro-preview"
            }
            (_, name) => name,
        };
        super::dispatch::mapped(&self.mapping, public).or_else(|| {
            (normalized != public)
                .then(|| super::dispatch::mapped(&self.mapping, normalized))
                .flatten()
        })
    }

    pub fn resolve(&self, public: &str) -> Option<&str> {
        self.forwarded(public).or_else(|| self.mapped(public))
    }

    /// Mirrors Account.IsModelSupported when a Codex picker entry has no explicit claimant.
    pub fn supports(&self, public: &str) -> bool {
        use super::dispatch::retired;
        if retired(public) {
            return false;
        }
        if let Some(target) = self.forwarded(public) {
            return !retired(target);
        }
        if self.passthrough {
            return true;
        }
        if let Some(target) = self.mapped(public) {
            return !retired(target);
        }
        if !self.mapping.is_empty() {
            return false;
        }
        if self.platform == "deepseek" {
            return public.trim().is_empty() || super::model_names::deepseek_servable(public);
        }
        if !self.oauth {
            return true;
        }
        super::model_names::oauth_servable(public)
    }
}

/// Persistent eligibility controls pinned discovery. Ordinary discovery also checks cooldowns.
pub(crate) async fn members(
    db: &mut SqliteConnection,
    keys: &Keys,
    group: &str,
    platform: &str,
) -> Result<Vec<Member>> {
    read_members(db, keys, group, platform, None).await
}

/// Read just the best remaining eligible member from the current database snapshot.
pub(crate) async fn next_scheduled(
    db: &mut SqliteConnection,
    keys: &Keys,
    group: &str,
    excluded: &std::collections::HashSet<String>,
) -> Result<Option<Member>> {
    Ok(read_members(db, keys, group, "openai", Some(excluded))
        .await?
        .pop())
}

async fn read_members(
    db: &mut SqliteConnection,
    keys: &Keys,
    group: &str,
    platform: &str,
    excluded: Option<&std::collections::HashSet<String>>,
) -> Result<Vec<Member>> {
    let now = std::time::SystemTime::now().into();
    let global_threshold = if excluded.is_some() {
        super::scheduling_threshold::openai_threshold(db).await?
    } else {
        100
    };
    let defaults = if excluded.is_some() {
        crate::settings::ops::quota_defaults(db).await?
    } else {
        Default::default()
    };
    let mut rows = sqlx::query_as::<_,(String,String,String,Option<Vec<u8>>,bool,bool,bool)>(
        "SELECT a.id,a.platform,a.account_type,d.envelope,a.parent_account_id IS NULL,(d.auto_pause=0 OR d.expires_at IS NULL OR d.expires_at>unixepoch()),
         coalesce(d.rate_limit_reset_at,0)<=unixepoch() AND coalesce(d.overload_until,0)<=unixepoch()
         AND coalesce(d.temp_unschedulable_until,0)<=unixepoch()
         FROM upstream_account_groups ag JOIN managed_upstream_accounts a ON a.id=ag.account_id
         LEFT JOIN upstream_account_data d ON d.account_id=a.id
         WHERE ag.group_id=?1 AND a.platform=?2 AND a.deleted_at IS NULL
         AND (d.account_id IS NULL OR (d.status='active' AND d.schedulable=1))
         AND (NOT ?3 OR a.parent_account_id IS NULL OR EXISTS(
            SELECT 1 FROM managed_upstream_accounts p JOIN upstream_account_data pd ON pd.account_id=p.id
            WHERE p.id=a.parent_account_id AND p.platform='openai' AND p.account_type='oauth'
            AND p.parent_account_id IS NULL AND p.deleted_at IS NULL AND pd.status='active'
            AND (pd.auto_pause=0 OR pd.expires_at IS NULL OR pd.expires_at>unixepoch())
            AND coalesce(pd.temp_unschedulable_until,0)<=unixepoch()))
         ORDER BY CASE WHEN ?3 THEN d.priority ELSE ag.priority END,
                  CASE WHEN ?3 THEN d.last_used_us ELSE d.priority END,ag.priority,a.id"
    ).bind(group).bind(platform).bind(excluded.is_some()).fetch(db);
    let mut result = Vec::new();
    while let Some((id, platform, kind, envelope, parent, pin_eligible, ready)) =
        rows.try_next().await?
    {
        if excluded.is_some_and(|set| !pin_eligible || !ready || set.contains(&id)) {
            continue;
        }
        let private = crypto::open(keys, &id, envelope.as_deref().ok_or(Error::Storage)?)?;
        let extra = private.extra.as_ref();
        if excluded.is_some()
            && ((kind == "apikey" && super::quota::eligibility(extra, now).is_none())
                || (parent
                    && platform == "openai"
                    && kind == "oauth"
                    && super::scheduling_threshold::blocked_without_credit(
                        &private,
                        global_threshold,
                        now,
                    ))
                || super::openai_quota_pause::by_quota(
                    extra,
                    defaults,
                    now,
                    parent
                        && platform == "openai"
                        && kind == "oauth"
                        && extra.is_some_and(|e| {
                            super::scheduling_threshold::trusted(&private.credentials, e)
                        }),
                ))
        {
            continue;
        }
        let openai = platform == "openai";
        let base = private
            .credentials
            .get("base_url")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let openai_official = openai
            && (base.is_empty()
                || reqwest::Url::parse(base).ok().is_some_and(|u| {
                    u.host_str() == Some("api.openai.com")
                        || (kind == "oauth" && u.host_str() == Some("chatgpt.com"))
                }));
        let api_key = openai && kind == "apikey";
        let raw_chat = api_key && super::responses_probe::uses_chat(extra);
        result.push(Member {
            id,
            openai_official,
            grok_official: (platform == "grok").then(|| grok_official(base, kind == "oauth")),
            pin_eligible,
            platform,
            visible: pin_eligible && ready,
            api_key,
            raw_chat,
            oauth: openai && kind == "oauth",
            passthrough: openai && super::models::passthrough(&private),
            forwarding: if openai {
                model_map(private.credentials.get("model_forwarding"))
            } else {
                BTreeMap::new()
            },
            synced_models: extra
                .and_then(|m| m.get("upstream_model_metadata"))
                .and_then(|v| v.get("models"))
                .and_then(|v| BTreeMap::<String, Metadata>::deserialize(v).ok())
                .unwrap_or_default(),
            mapping: model_map(private.credentials.get("model_mapping")),
        });
        if excluded.is_some() {
            break;
        }
    }
    Ok(result)
}

mod oauth;
pub(super) use oauth::account_headers;
#[cfg(test)]
mod oauth_state_tests;

mod request;
pub(crate) use request::{ManifestError, ManifestRequest, manifest_request};

pub(crate) fn dedicated_media(id: &str) -> bool {
    let id = id.trim().to_ascii_lowercase();
    let canonical = id.rsplit('/').next().unwrap_or("").trim();
    if canonical.starts_with("gpt-image-")
        || [
            "gemini-3.1-flash-image",
            "gemini-3.1-flash-lite-image",
            "gemini-3-pro-image",
            "gemini-2.5-flash-image",
        ]
        .iter()
        .any(|p| {
            canonical == *p
                || canonical
                    .strip_prefix(p)
                    .is_some_and(|s| s.starts_with('-'))
        })
    {
        return true;
    }
    let grok = ["xai/", "x-ai/", "grok/"]
        .into_iter()
        .find_map(|p| id.strip_prefix(p))
        .unwrap_or(&id)
        .trim();
    grok.starts_with("imagine")
        || grok.starts_with("grok-imagine-video")
        || grok.starts_with("grok-imagine-image")
        || matches!(
            grok,
            "grok-imagine" | "grok-imagine-1" | "grok-imagine-edit" | "grok-video-1.5"
        )
}
