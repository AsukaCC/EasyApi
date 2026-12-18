//! Antigravity's Google RPC quota responses carry a model scope distinct from
//! the account-wide Gemini rate limit. The public error body omits these details.
use super::{
    Account,
    cooldown::provider_reset,
    count::{Failure, Reply},
};
use crate::{
    Store,
    accounts::{Error, Result, temp_rules},
    gemini_config::{positive_duration, safe_path_segment},
};
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::{
    collections::HashMap,
    future::Future,
    pin::Pin,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant, SystemTime},
};

const GEMINI: &str = "antigravity:gemini";
const ARGON: &str = "antigravity:gemini:argon";

pub(super) fn normalized(raw: &str) -> String {
    let name = raw.trim().to_ascii_lowercase();
    name.rsplit_once("/models/")
        .map(|(_, model)| model)
        .unwrap_or_else(|| name.strip_prefix("models/").unwrap_or(&name))
        .to_owned()
}

pub(in crate::accounts) fn shared_limit(model: &str) -> Option<&'static str> {
    normalized(model).starts_with("gemini-").then_some(GEMINI)
}

fn family(model: &str, plan: &str) -> Option<&'static str> {
    let name = normalized(model);
    if !name.starts_with("gemini-") || name.contains("-image") {
        return None;
    }
    if matches!(
        plan.trim().to_ascii_lowercase().as_str(),
        "pro" | "g1-pro-tier"
    ) && (name == "gemini-4-argon" || name.starts_with("gemini-4-argon-"))
    {
        Some(ARGON)
    } else {
        Some(GEMINI)
    }
}

pub(in crate::accounts) struct ModelQuota {
    pub(in crate::accounts) model: String,
    pub wait: Duration,
}

pub(in crate::accounts) enum Exhaustion {
    Rate(ModelQuota),
    Capacity(String),
}

// A capacity outage belongs to the provider model, across all local accounts.
// Only short-lived retry suppression is stored here. Account quota lives in SQLite.
static CAPACITY: LazyLock<Mutex<HashMap<String, Instant>>> = LazyLock::new(Default::default);

pub(in crate::accounts) fn capacity_cooling(model: &str) -> bool {
    let now = Instant::now();
    let mut windows = CAPACITY.lock().unwrap_or_else(|e| e.into_inner());
    windows.retain(|_, until| *until > now);
    windows.contains_key(model)
}

pub(in crate::accounts) fn finish_capacity(model: &str, exhausted: bool) {
    let mut windows = CAPACITY.lock().unwrap_or_else(|e| e.into_inner());
    if exhausted {
        windows.insert(model.to_owned(), Instant::now() + Duration::from_secs(10));
    } else {
        windows.remove(model);
    }
}

impl ModelQuota {
    pub(in crate::accounts) fn change(
        &self,
        now: DateTime<Utc>,
        plan: &str,
    ) -> Result<temp_rules::Change> {
        let seconds = i64::try_from(self.wait.as_secs())
            .ok()
            .and_then(|s| s.checked_add(i64::from(self.wait.subsec_nanos() > 0)))
            .ok_or(Error::Storage)?;
        let until = now
            .timestamp()
            .checked_add(seconds)
            .filter(|t| DateTime::from_timestamp(*t, 0).is_some())
            .ok_or(Error::Storage)?;
        Ok(temp_rules::Change::ProviderModelLimits {
            model: self.model.clone(),
            family: family(&self.model, plan),
            until,
        })
    }
}

pub(in crate::accounts) fn parse_model_quota(
    body: &[u8],
    allowed: impl Fn(&str) -> bool,
) -> Option<Exhaustion> {
    let doc: Value = serde_json::from_slice(body).ok()?;
    let error = &doc["error"];
    let capacity = error["status"] == "UNAVAILABLE";
    if !capacity && error["status"] != "RESOURCE_EXHAUSTED" {
        return None;
    }
    let mut model = None;
    let mut matched_reason = false;
    let mut wait = Duration::from_secs(30);
    for detail in error["details"].as_array()? {
        match detail["@type"].as_str() {
            Some("type.googleapis.com/google.rpc.ErrorInfo") => {
                matched_reason |= detail["reason"]
                    == if capacity {
                        "MODEL_CAPACITY_EXHAUSTED"
                    } else {
                        "RATE_LIMIT_EXCEEDED"
                    };
                if let Some(raw) = detail.pointer("/metadata/model").and_then(Value::as_str) {
                    let name = normalized(raw);
                    if safe_path_segment(&name) && allowed(&name) {
                        model = Some(name);
                    }
                }
            }
            Some("type.googleapis.com/google.rpc.RetryInfo") => {
                if let Some(delay) = detail["retryDelay"]
                    .as_str()
                    .filter(|s| s.ends_with(['s', 'm', 'h']))
                    .and_then(|s| positive_duration(s).ok())
                {
                    wait = delay;
                }
            }
            _ => {}
        }
    }
    if !matched_reason {
        return None;
    }
    let model = model?;
    Some(if capacity {
        Exhaustion::Capacity(model)
    } else {
        Exhaustion::Rate(ModelQuota { model, wait })
    })
}

impl Account {
    pub(super) fn model_quota(&self, body: &[u8], personal_key: &str) -> Option<Exhaustion> {
        parse_model_quota(body, |name| {
            self.redact_error_text(name) == name
                && !self.echoes_secret(name)
                && !name.contains(&personal_key.to_ascii_lowercase())
        })
    }

    pub(super) async fn retry_in_place<F>(
        &self,
        signal: Exhaustion,
        mut reply: Reply,
        personal_key: &str,
        mut closed: Pin<&mut impl Future<Output = ()>>,
        send: impl Fn() -> F,
    ) -> std::result::Result<Reply, Failure>
    where
        F: Future<Output = std::result::Result<Reply, Failure>>,
    {
        let (attempts, mut delay, mut remaining) = match &signal {
            Exhaustion::Capacity(model) => {
                if capacity_cooling(model) {
                    return Ok(reply);
                }
                (60, Duration::from_secs(1), Duration::from_secs(60))
            }
            Exhaustion::Rate(info) => {
                let attempts = if info.wait < Duration::from_secs(7) {
                    1
                } else {
                    3
                };
                (attempts, info.wait, Duration::from_secs(30))
            }
        };
        for _ in 0..attempts {
            let wait = delay
                .clamp(Duration::from_secs(1), Duration::from_secs(15))
                .min(remaining);
            if wait.is_zero() {
                break;
            }
            tokio::select! {
                biased;
                _ = &mut closed => return Err(Failure::Cancelled),
                _ = tokio::time::sleep(wait) => {}
            }
            remaining -= wait;
            match send().await {
                Ok(next) if matches!(next.status.as_u16(), 429 | 503) => {
                    reply.body = next.body;
                    if matches!(signal, Exhaustion::Rate(_)) {
                        match self.model_quota(&reply.body, personal_key) {
                            Some(Exhaustion::Capacity(_)) => delay = Duration::from_secs(1),
                            Some(Exhaustion::Rate(info)) => delay = info.wait,
                            None => {}
                        }
                    }
                }
                Ok(next) => {
                    if let Exhaustion::Capacity(model) = &signal {
                        finish_capacity(model, false);
                    }
                    return Ok(next);
                }
                Err(Failure::Connect) => continue,
                Err(err) => return Err(err),
            }
        }
        if let Exhaustion::Capacity(model) = signal {
            finish_capacity(&model, true);
        }
        Ok(reply)
    }

    pub(super) async fn cool_model(
        &self,
        store: &Store,
        body: &[u8],
        quota: Option<&ModelQuota>,
    ) -> Result<()> {
        let now = DateTime::<Utc>::from(SystemTime::now());
        let plan = self
            .fields
            .credentials
            .get("plan_type")
            .and_then(Value::as_str)
            .unwrap_or("");
        let change = if let Some(quota) = quota {
            quota.change(now, plan)?
        } else {
            let until = provider_reset(now, body)
                .or_else(|| {
                    now.timestamp()
                        .checked_add(store.8.antigravity_cooldown_seconds())
                })
                .filter(|t| DateTime::from_timestamp(*t, 0).is_some())
                .ok_or(Error::Storage)?;
            temp_rules::Change::ProviderModelLimits {
                model: self.model.clone(),
                family: family(&self.model, plan),
                until,
            }
        };
        self.save_limit_state(store, change, now).await
    }

    pub(super) async fn save_limit_state(
        &self,
        store: &Store,
        change: temp_rules::Change,
        now: DateTime<Utc>,
    ) -> Result<()> {
        save_limit_state(
            store,
            &self.id,
            self.proxy.as_ref().map(|p| p.id.as_str()),
            &self.credential_tag,
            change,
            now,
        )
        .await
    }
}

pub(super) async fn save_limit_state(
    store: &Store,
    id: &str,
    proxy: Option<&str>,
    tag: &[u8],
    change: temp_rules::Change,
    now: DateTime<Utc>,
) -> Result<()> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let current: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM managed_upstream_accounts WHERE id=? AND deleted_at IS NULL AND proxy_id IS ?)")
            .bind(id).bind(proxy).fetch_one(&mut *tx).await?;
    if current {
        temp_rules::apply_on(&mut tx, store, id, tag, change, now.timestamp()).await?;
    }
    tx.commit().await?;
    Ok(())
}

pub(crate) async fn messages_rate_limit(
    store: &Store,
    route: &super::super::Route,
    model: &str,
    body: &[u8],
) -> Result<()> {
    let now = DateTime::<Utc>::from(SystemTime::now());
    let until = provider_reset(now, body)
        .or_else(|| {
            now.timestamp()
                .checked_add(store.8.antigravity_cooldown_seconds())
        })
        .filter(|t| DateTime::from_timestamp(*t, 0).is_some())
        .ok_or(Error::Storage)?;
    save_limit_state(
        store,
        &route.account_id,
        route.proxy.as_ref().map(|p| p.id.as_str()),
        &route.credential_tag,
        temp_rules::Change::ProviderModelLimits {
            model: model.into(),
            family: family(model, ""),
            until,
        },
        now,
    )
    .await
}
