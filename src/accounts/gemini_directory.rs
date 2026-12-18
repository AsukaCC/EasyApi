//! Account selection for the Gemini SDK's read-only AI Studio endpoints.
use super::{Result, crypto, dto::Object, models, refresh};
use crate::{Store, auth::keys::Keys};
use chrono::{DateTime, Utc};
use futures_util::TryStreamExt;
use serde_json::Value;
use sqlx::SqliteConnection;
use std::{
    collections::BTreeSet,
    time::{Duration, SystemTime},
};

pub(crate) struct Candidate {
    id: String,
    kind: String,
    proxy: Option<String>,
    envelope: Vec<u8>,
    fields: Object,
}

impl Candidate {
    fn text(&self, key: &str) -> &str {
        self.fields
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
    }

    fn rank(&self) -> u16 {
        match self.kind.as_str() {
            "apikey" if !self.text("api_key").is_empty() => 0,
            "oauth" if self.text("project_id").is_empty() => 1,
            "oauth" if self.text("oauth_type") == "ai_studio" => 2,
            "oauth" => 3,
            "apikey" => 9,
            "service_account" => 999,
            _ => 10,
        }
    }

    pub fn same_account(&self, other: &Self) -> bool {
        self.id == other.id && self.proxy == other.proxy
    }

    pub fn refresh_due(&self) -> bool {
        self.kind == "oauth"
            && refresh::grok::expiry(&self.fields).is_some_and(|end| {
                end < DateTime::<Utc>::from(SystemTime::now()) + chrono::Duration::minutes(3)
            })
    }

    pub async fn refresh(&self, store: &Store) -> Result<()> {
        refresh::rotate_google_account_token(
            store,
            "gemini",
            &self.id,
            &self.envelope,
            self.proxy.as_deref(),
            false,
        )
        .await
    }

    pub fn echoes_credential(&self, value: &str) -> bool {
        ["api_key", "access_token", "refresh_token"]
            .into_iter()
            .map(|key| self.text(key))
            .any(|secret| !secret.is_empty() && value.contains(secret))
    }

    async fn remember_project(&self, store: &Store, project: String, tier: String) -> Result<()> {
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        let current:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM managed_upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id WHERE a.id=? AND a.platform='gemini' AND a.account_type='oauth' AND a.deleted_at IS NULL AND a.proxy_id IS ? AND d.envelope=?)")
            .bind(&self.id).bind(&self.proxy).bind(&self.envelope).fetch_one(&mut *tx).await?;
        if current {
            let mut fields = crypto::open(&store.1, &self.id, &self.envelope)?;
            fields
                .credentials
                .insert("project_id".into(), project.into());
            if !tier.is_empty() {
                fields.credentials.insert("tier_id".into(), tier.into());
            }
            refresh::persist(&mut tx, store, &self.id, "gemini", "oauth", &mut fields).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    pub async fn get(
        &self,
        store: &Store,
        model: Option<&str>,
    ) -> std::result::Result<reqwest::Response, &'static str> {
        let mut url =
            super::gemini_request::studio_base(&store.8.url_allowlist, self.text("base_url"))?;
        if url.query().is_some() || url.fragment().is_some() {
            return Err("invalid base_url");
        }
        {
            let mut path = url.path_segments_mut().map_err(|_| "invalid base_url")?;
            path.pop_if_empty().extend(["v1beta", "models"]);
            if let Some(model) = model {
                path.push(model);
            }
        }
        let client = models::model_client(store, self.proxy.as_deref(), &url)
            .await
            .map_err(|_| "Gemini upstream unavailable")?
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|_| "Gemini upstream unavailable")?;
        if self.kind == "oauth"
            && self.text("project_id").is_empty()
            && (self.text("auto_detect_project_id") == "true"
                || self.fields.get("auto_detect_project_id") == Some(&Value::Bool(true)))
            && !self.text("access_token").is_empty()
            && let Some((id, tier)) =
                super::gemini_oauth::discover_project(&client, self.text("access_token")).await
        {
            let _ = self.remember_project(store, id, tier).await;
        }
        let request = client.get(url);
        let request = match self.kind.as_str() {
            "apikey" if self.text("api_key").is_empty() => {
                return Err("gemini api_key not configured");
            }
            "apikey" => request.header("x-goog-api-key", self.text("api_key")),
            "oauth" if self.text("access_token").is_empty() => {
                return Err("access_token not found in credentials");
            }
            "oauth" => request.bearer_auth(self.text("access_token")),
            _ => return Err("unsupported account type for Gemini model discovery"),
        };
        request
            .send()
            .await
            .map_err(|_| "Gemini upstream request failed")
    }
}

pub(crate) struct Directory {
    pub declared: BTreeSet<String>,
    pub selected: Option<Candidate>,
    pub antigravity: bool,
}

pub(crate) async fn load(
    db: &mut SqliteConnection,
    keys: &Keys,
    group: &str,
    simple: bool,
) -> Result<Directory> {
    let mut rows=sqlx::query_as::<_,(String,String,String,Option<String>,Option<Vec<u8>>)>(
        "SELECT a.id,a.platform,a.account_type,a.proxy_id,d.envelope FROM managed_upstream_accounts a
         LEFT JOIN upstream_account_groups ag ON ag.account_id=a.id AND ag.group_id=?1
         LEFT JOIN upstream_account_data d ON d.account_id=a.id
         WHERE (?2 OR ag.account_id IS NOT NULL) AND a.platform IN ('gemini','antigravity') AND a.deleted_at IS NULL
         AND (d.account_id IS NULL OR (d.status='active' AND d.schedulable
          AND coalesce(d.temp_unschedulable_until,0)<=unixepoch()
          AND coalesce(d.overload_until,0)<=unixepoch() AND coalesce(d.rate_limit_reset_at,0)<=unixepoch()
          AND (NOT d.auto_pause OR d.expires_at IS NULL OR d.expires_at>unixepoch())))
         ORDER BY d.priority,d.last_used_us,(a.account_type='oauth') DESC,CASE WHEN NOT ?2 THEN ag.priority END,a.id"
    ).bind(group).bind(simple).fetch(db);
    let mut directory = Directory {
        declared: BTreeSet::new(),
        selected: None,
        antigravity: false,
    };
    let mut all_declared = true;
    while let Some((id, platform, kind, proxy, envelope)) = rows.try_next().await? {
        let envelope = envelope.ok_or(super::Error::Storage)?;
        if platform == "antigravity" {
            directory.antigravity = true;
            continue;
        }
        let fields = crypto::open(keys, &id, &envelope)?.credentials;
        if all_declared {
            let mapping = models::model_map(fields.get("model_mapping"));
            all_declared = !mapping.is_empty();
            if all_declared {
                directory.declared.extend(mapping.into_keys());
            } else {
                directory.declared.clear();
            }
        }
        let candidate = Candidate {
            id,
            kind,
            proxy,
            envelope,
            fields,
        };
        if directory
            .selected
            .as_ref()
            .is_none_or(|old| candidate.rank() < old.rank())
        {
            directory.selected = Some(candidate);
        }
    }
    Ok(directory)
}
