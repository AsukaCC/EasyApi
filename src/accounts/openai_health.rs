//! Account-level and model-level state for direct Responses API-key dispatch.
mod cn;
pub(super) mod quota;
pub(crate) mod transient;
use super::{
    Result,
    openai_ws::Account,
    temp_rules::{self, Change},
};
use crate::Store;
use axum::http::HeaderMap;
use serde_json::Value;
use sqlx::SqliteConnection;

pub(crate) const IMAGE_FAMILY: &str = "openai:image_generation";

/// Fixed ten-second observation window shared by requests in this service instance.
#[derive(Default)]
pub(crate) struct OAuthRateLimits(std::sync::Mutex<Option<(std::time::Instant, u8)>>);

impl OAuthRateLimits {
    const WINDOW: std::time::Duration = std::time::Duration::from_secs(10);
    const THRESHOLD: u8 = 20;

    pub(crate) fn record(&self, now: std::time::Instant) {
        let mut window = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let (start, count) = window.get_or_insert((now, 0));
        if now.saturating_duration_since(*start) >= Self::WINDOW {
            *start = now;
            *count = 0;
        }
        *count = count.saturating_add(1);
    }

    pub(crate) fn concentrated(&self, now: std::time::Instant) -> bool {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some_and(|(start, count)| {
                count >= Self::THRESHOLD && now.saturating_duration_since(start) < Self::WINDOW
            })
    }
}

/// Record supplier quota headers for the physical account that served the request.
pub(crate) fn observe_codex_quota(store: &Store, account: &Account, headers: &HeaderMap) {
    use std::time::{Duration, SystemTime};
    if account.parent_credential.is_some() {
        return;
    }
    let now = chrono::DateTime::<chrono::Utc>::from(SystemTime::now()).timestamp();
    let (updates, _) = quota::codex(headers, now);
    if updates.is_empty()
        || !store
            .2
            .codex_snapshots
            .begin(&account.id, false, Duration::from_secs(30))
    {
        return;
    }
    let store = store.clone();
    let id = account.id.clone();
    let tag = account.credential_tag.clone();
    tokio::spawn(async move {
        let write = async {
            let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
            let current: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM upstream_account_data d JOIN managed_upstream_accounts a ON a.id=d.account_id
                 WHERE d.account_id=? AND d.credential_tag=? AND a.parent_account_id IS NULL AND a.deleted_at IS NULL)"
            ).bind(&id).bind(&tag).fetch_one(&mut *tx).await?;
            if current {
                super::openai_quota::save_snapshot(&store, &mut tx, &id, updates).await?;
                tx.commit().await?;
                super::openai_quota::check_automatic(&store, &id);
            }
            Result::Ok(())
        };
        if !matches!(
            tokio::time::timeout(Duration::from_secs(5), write).await,
            Ok(Ok(()))
        ) {
            store.log_warning("gateway.openai", "Could not save Codex quota observation");
        }
    });
}

pub(crate) async fn cool_image_tool(store: &Store, account: &Account) -> Result<()> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    if let Some((id, tag)) = &account.parent_credential {
        let current:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM managed_upstream_accounts c JOIN managed_upstream_accounts p ON c.parent_account_id=p.id JOIN upstream_account_data d ON d.account_id=p.id WHERE c.id=? AND p.id=? AND p.deleted_at IS NULL AND d.credential_tag=?)")
            .bind(&account.id).bind(id).bind(tag).fetch_one(&mut *tx).await?;
        if !current {
            return Ok(());
        }
    }
    let minutes = crate::settings::cooldown::image_tool_minutes(&mut tx).await?;
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp();
    temp_rules::apply_on(
        &mut tx,
        store,
        &account.id,
        &account.credential_tag,
        Change::Model {
            model: IMAGE_FAMILY.into(),
            until: now + 60 * minutes,
            reason: "openai_images_oauth_tool_unavailable".into(),
        },
        now,
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

pub(crate) struct Rejection<'a> {
    pub status: u16,
    pub headers: &'a HeaderMap,
    pub raw: &'a str,
    pub json: &'a Value,
    pub message: &'a str,
    pub capacity: bool,
}

pub(crate) fn error_code(json: &Value) -> Option<String> {
    let code = |v: &Value| {
        v["error"]["code"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    code(json).or_else(|| {
        let inner = json["error"]["message"].as_str()?.trim();
        if !inner.starts_with('{') {
            return None;
        }
        code(&serde_json::from_str::<Value>(&inner[..=inner.rfind('}')?]).ok()?)
    })
}

impl Rejection<'_> {
    fn rule_text(&self) -> std::borrow::Cow<'_, str> {
        if !self.capacity || self.json.is_null() {
            return self.raw.into();
        }
        let flat;
        let error = if let Some(obj) = self.json["response"]["error"]
            .as_object()
            .or(self.json["error"].as_object())
        {
            obj
        } else {
            flat = ["code", "type", "message", "param", "headers"]
                .into_iter()
                .filter_map(|k| self.json.get(k).map(|v| (k.to_owned(), v.clone())))
                .collect();
            &flat
        };
        serde_json::json!({"error":error})
            .to_string()
            .to_lowercase()
            .into()
    }

    fn missing_model(&self) -> bool {
        match self.status {
            404 => {
                let words = self
                    .raw
                    .replace(['_', '-'], " ")
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                words.contains("model")
                    && (words.contains("not found") || words.contains("unknown model"))
            }
            401 => {
                if let Some(code) = error_code(self.json) {
                    return code.eq_ignore_ascii_case("model_not_found");
                }
                let text = if self.message.trim().is_empty() && self.json.is_null() {
                    self.raw
                } else {
                    self.message
                };
                let lower = text.to_lowercase();
                [
                    "unknown provider for model",
                    "unknown model",
                    "model not found",
                    "model is not supported",
                ]
                .iter()
                .any(|p| lower.contains(p))
            }
            _ => false,
        }
    }
}

// The counter and resulting scheduling change must see the same credential generation.
async fn forbidden(db: &mut SqliteConnection, account: &Account, now: i64) -> Result<Change> {
    let hits:i64=sqlx::query_scalar("INSERT INTO openai_forbidden_counts(account_id,credential_tag,hits,expires_at) VALUES(?,?,1,?)
      ON CONFLICT(account_id) DO UPDATE SET hits=CASE WHEN credential_tag<>excluded.credential_tag OR expires_at<=?4 THEN 1 ELSE hits+1 END,
      expires_at=CASE WHEN credential_tag<>excluded.credential_tag OR expires_at<=?4 THEN excluded.expires_at ELSE expires_at END,
      credential_tag=excluded.credential_tag RETURNING hits")
        .bind(&account.id).bind(&account.credential_tag).bind(now+10800).bind(now).fetch_one(db).await?;
    Ok(if hits >= 3 {
        Change::AuthError(format!("Access forbidden (403): consecutive_403={hits}/3"))
    } else {
        Change::Account {
            until: now + 600,
            reason: format!("OpenAI 403 temporary cooldown ({hits}/3): Access forbidden (403)"),
        }
    })
}

pub(crate) async fn observe(
    store: &Store,
    account: &Account,
    rejection: Rejection<'_>,
) -> Result<bool> {
    let status = rejection.status;
    if status < 400 {
        return Ok(false);
    }
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp();
    let handled = account.handles_error(status);
    let credential_401 = status == 401
        && (account.oauth.is_some()
            || account.platform == "openai"
                && (matches!(
                    error_code(rejection.json).as_deref(),
                    Some("token_revoked" | "token_invalidated")
                ) || rejection.json["detail"] == "Unauthorized"));
    let rule = if credential_401 {
        None
    } else {
        temp_rules::matched(
            &account.rules,
            &account.model,
            status,
            &rejection.rule_text(),
            now,
            rejection.capacity,
            |k| account.echoes_credential(k),
        )?
    };
    // A request-scoped overload accepts only an explicit model-scoped rule.
    let mut change = if rejection.capacity {
        if let Some(Change::Model { .. }) = rule {
            rule
        } else {
            return Ok(false);
        }
    } else if handled && rejection.missing_model() {
        Some(Change::Model {
            model: account.model.clone(),
            until: now + 1800,
            reason: format!("upstream_{status}_model_not_found"),
        })
    } else {
        rule
    };
    if status == 429
        && account.platform == "openai"
        && account.oauth.is_some()
        && account.parent_credential.is_none()
        && change.is_none()
    {
        store
            .2
            .openai_oauth_rate_limits
            .record(std::time::Instant::now());
    }
    if change.is_none() && (!handled || account.pool.is_some() && account.handled_codes.is_none()) {
        return Ok(false);
    }
    let credential_failure = status == 401 && change.is_none();
    if change.is_none() {
        let balance_low = account.platform == "opencode_go" && status == 402
            || super::cn_protocol::is_cn_provider(account.platform)
                && (status == 402
                    || status == 429
                        && [
                            "余额不足",
                            "insufficient balance",
                            "insufficient_credit",
                            "balance is not enough",
                            "no enough balance",
                        ]
                        .iter()
                        .any(|pattern| rejection.raw.contains(pattern)));
        let reason = match status {
            _ if balance_low => {
                change = Some(Change::ProviderBalanceLow {
                    platform: account.platform,
                    until: now.saturating_add(store.8.cn_balance_cooldown_seconds()),
                });
                None
            }
            400 => {
                let msg = super::sanitize_provider_message(rejection.message);
                let prefix = msg[..msg.floor_char_boundary(msg.len().min(512))].to_lowercase();
                if prefix.contains("organization has been disabled") {
                    Some("Organization disabled (400)")
                } else if prefix.contains("identity verification is required") {
                    Some("Identity verification required (400)")
                } else {
                    return Ok(false);
                }
            }
            401 if matches!(
                error_code(rejection.json).as_deref(),
                Some("token_invalidated" | "token_revoked")
            ) =>
            {
                Some("Token revoked (401): account authentication permanently revoked")
            }
            401 if rejection.json["detail"] == "Unauthorized" => {
                Some("Unauthorized (401): account authentication failed permanently")
            }
            401 if account.oauth.is_some() && account.refreshable => {
                change = Some(Change::Account {
                    until: now.saturating_add(store.8.oauth_401_minutes().saturating_mul(60)),
                    reason: "Authentication failed (401): invalid or expired credentials".into(),
                });
                None
            }
            401 if account.oauth.is_some() => {
                Some("Authentication failed (401): refresh_token missing, cannot recover")
            }
            401 => Some("Authentication failed (401): invalid or expired credentials"),
            402 if rejection.json["detail"]["code"] == "deactivated_workspace" => {
                Some("Workspace deactivated (402): workspace has been deactivated")
            }
            402 => Some("Payment required (402): insufficient balance or billing issue"),
            403 if rejection.raw.trim_start().starts_with("<!doctype html")
                || rejection.raw.trim_start().starts_with("<html")
                || rejection.raw.contains("error code: 1010") =>
            {
                return Ok(false);
            }
            403 | 429 => None,
            529 => {
                super::cooldown::overload(store, &account.id, &account.credential_tag, now).await?;
                return Ok(false);
            }
            _ if account.handled_codes.is_some() => Some("Custom error code triggered"),
            _ => return Ok(false),
        };
        if let Some(reason) = reason {
            change = Some(Change::AuthError(reason.to_owned()));
        }
    }
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let state:Option<(Vec<u8>,String)>=sqlx::query_as("SELECT d.envelope,a.account_type FROM upstream_account_data d JOIN managed_upstream_accounts a ON a.id=d.account_id
        WHERE a.id=? AND d.credential_tag=? AND a.deleted_at IS NULL")
        .bind(&account.id).bind(&account.credential_tag).fetch_optional(&mut *tx).await?;
    let Some((envelope, kind)) = state else {
        return Ok(false);
    };
    if status == 403 && change.is_none() && super::cn_protocol::is_cn_provider(account.platform) {
        let fields = super::crypto::open(&store.1, &account.id, &envelope)?;
        let reset = if cn::concurrency(account.platform, rejection.message) {
            let cfg = crate::settings::cooldown::effective(&mut tx).await?;
            if !cfg.enabled {
                return Ok(true);
            }
            Some(now + cfg.cooldown_seconds)
        } else if cn::exhausted(&fields, rejection.message, &rejection.json["error"]) {
            let reset = cn::window_reset(account.platform, &fields, "", now);
            if reset.is_none() {
                change = Some(Change::Account {
                    until: now + 600,
                    reason: "cn_quota_exhausted".into(),
                });
            }
            reset
        } else {
            None
        };
        if let Some(reset) = reset {
            quota::set_reset(&mut tx, &account.id, now, reset).await?;
            super::record_change(&mut tx, &account.id).await?;
            tx.commit().await?;
            return Ok(true);
        }
    }
    if status == 429 && change.is_none() {
        // A Spark shadow obtains its window from the dedicated usage bucket.
        if account.parent_credential.is_some() {
            return Ok(false);
        }
        quota::observe(&mut tx, store, account, &kind, &envelope, &rejection, now).await?;
        tx.commit().await?;
        if account.platform == "openai" && !quota::codex(rejection.headers, now).0.is_empty() {
            super::openai_quota::check_automatic(store, &account.id);
        }
        return Ok(false);
    }
    let change = match change {
        Some(c) => c,
        None => forbidden(&mut tx, account, now).await?,
    };
    let (affected_id, affected_tag) =
        if credential_failure && let Some((owner, tag)) = &account.parent_credential {
            let current: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM managed_upstream_accounts child
                 JOIN managed_upstream_accounts parent ON parent.id=child.parent_account_id
                 JOIN upstream_account_data pd ON pd.account_id=parent.id
                 WHERE child.id=? AND parent.id=? AND pd.credential_tag=?
                   AND parent.deleted_at IS NULL AND parent.parent_account_id IS NULL
                   AND parent.platform='openai' AND parent.account_type='oauth')",
            )
            .bind(&account.id)
            .bind(owner)
            .bind(tag)
            .fetch_one(&mut *tx)
            .await?;
            if !current {
                return Ok(false);
            }
            (owner.as_str(), tag.as_slice())
        } else {
            (account.id.as_str(), account.credential_tag.as_slice())
        };
    temp_rules::apply_on(&mut tx, store, affected_id, affected_tag, change, now).await?;
    tx.commit().await?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::OAuthRateLimits;
    use std::time::{Duration, Instant};

    #[test]
    fn oauth_429_window_stops_at_twenty_and_expires_from_first_observation() {
        let start = Instant::now();
        let limits = OAuthRateLimits::default();
        limits.record(start);
        let late = start + Duration::from_secs(9);
        for _ in 1..19 {
            limits.record(late);
        }
        assert!(!limits.concentrated(late));
        limits.record(late);
        assert!(limits.concentrated(late));
        let end = start + Duration::from_secs(10);
        assert!(!limits.concentrated(end));
        limits.record(end);
        assert!(!limits.concentrated(end));
    }
}
