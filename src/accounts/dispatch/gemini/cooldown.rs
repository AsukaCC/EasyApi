use super::Account;
use crate::{
    Store,
    accounts::{Result, gemini_oauth, record_change, temp_rules},
    gemini_config::positive_duration,
};
use chrono::{DateTime, Utc};
use chrono_tz::America::Los_Angeles;
use regex::Regex;
use serde_json::Value;
use std::{sync::LazyLock, time::SystemTime};

fn midnight(now: DateTime<Utc>) -> i64 {
    let today = now.with_timezone(&Los_Angeles).date_naive();
    let next = crate::usage_history::midnight(today, Los_Angeles) / 1_000_000 + 86_400;
    if next <= now.timestamp() {
        next + 86_400
    } else {
        next
    }
}

fn delay(raw: &str) -> Option<i64> {
    if raw.trim() == "0" {
        return Some(0);
    }
    let (sign, raw) = raw.strip_prefix('-').map_or((1, raw), |s| (-1, s));
    let d = positive_duration(raw).ok()?;
    Some(sign * i64::try_from(d.as_secs()).ok()? + i64::from(sign > 0 && d.subsec_nanos() > 0))
}

pub(super) fn provider_reset(now: DateTime<Utc>, body: &[u8]) -> Option<i64> {
    let doc = serde_json::from_slice::<Value>(body).unwrap_or_default();
    let error = &doc["error"];
    if error["message"]
        .as_str()
        .is_some_and(|v| v.to_ascii_lowercase().contains("per day"))
    {
        return Some(midnight(now));
    }
    for detail in error["details"].as_array().into_iter().flatten() {
        if let Some(raw) = detail
            .pointer("/metadata/quotaResetDelay")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            if let Some(seconds) = delay(raw) {
                return now.timestamp().checked_add(seconds);
            }
            continue;
        }
        if detail["@type"] == "type.googleapis.com/google.rpc.RetryInfo"
            && let Some(seconds) = detail["retryDelay"]
                .as_str()
                .and_then(delay)
                .filter(|v| *v > 0)
        {
            return now.timestamp().checked_add(seconds.min(900));
        }
    }
    static RETRY_IN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"Please retry in ([0-9.]+)s").unwrap());
    let text = String::from_utf8_lossy(body);
    let value = RETRY_IN.captures(&text)?.get(1)?.as_str();
    now.timestamp().checked_add(delay(&format!("{value}s"))?)
}

fn tier_minutes(tier: &str, policies: [&str; 3]) -> i64 {
    let mut minutes = if matches!(tier, "google_one_free" | "aistudio_free") {
        30
    } else {
        5
    };
    for raw in policies {
        let Ok(doc) = serde_json::from_str::<Value>(raw) else {
            continue;
        };
        if doc["quota_rules"]
            .as_object()
            .is_some_and(|rules| !rules.is_empty())
        {
            continue; // V2 rules override quota only.
        }
        if let Some(tiers) = doc["tiers"].as_object()
            && let Some(n) = tiers.iter().find_map(|(k, v)| {
                (gemini_oauth::canonical_quota_tier(k) == Some(tier))
                    .then(|| v["cooldown_minutes"].as_i64())
                    .flatten()
            })
        {
            minutes = if n > 0 { n } else { 5 };
        }
    }
    minutes
}

impl Account {
    pub(super) async fn observe_final_status(&self, store: &Store, status: u16) -> Result<()> {
        let now = DateTime::<Utc>::from(SystemTime::now()).timestamp();
        let change = match status {
            401 if self.kind == "oauth" => {
                if self
                    .fields
                    .credentials
                    .get("refresh_token")
                    .and_then(Value::as_str)
                    .is_some_and(|token| !token.trim().is_empty())
                {
                    temp_rules::Change::Account {
                        until: now.saturating_add(store.8.oauth_401_minutes().saturating_mul(60)),
                        reason: "Authentication failed (401): invalid or expired credentials"
                            .into(),
                    }
                } else {
                    temp_rules::Change::AuthError(
                        "Authentication failed (401): refresh_token missing, cannot recover".into(),
                    )
                }
            }
            401 => temp_rules::Change::AuthError(
                "Authentication failed (401): invalid or expired credentials".into(),
            ),
            402 => temp_rules::Change::AuthError(
                "Payment required (402): insufficient balance or billing issue".into(),
            ),
            403 => temp_rules::Change::AuthError(
                "Access forbidden (403): account may be suspended or lack permissions".into(),
            ),
            529 => {
                return crate::accounts::cooldown::overload(
                    store,
                    &self.id,
                    &self.credential_tag,
                    now,
                )
                .await;
            }
            _ => return Ok(()),
        };
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        temp_rules::apply_on(&mut tx, store, &self.id, &self.credential_tag, change, now).await?;
        tx.commit().await?;
        Ok(())
    }

    pub(super) async fn observe_rate_limit(&self, store: &Store, body: &[u8]) -> Result<()> {
        let now = DateTime::<Utc>::from(SystemTime::now());
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        let until = if let Some(t) = provider_reset(now, body) {
            t
        } else if self.kind == "service_account" {
            now.timestamp() + 60
        } else if self.oauth_mode().eq_ignore_ascii_case("code_assist")
            || self.oauth_mode().eq_ignore_ascii_case("google_one")
        {
            let tier = gemini_oauth::quota_tier(store, &self.id, &self.kind, &self.envelope)?;
            let stored: Option<String> = sqlx::query_scalar(
                "SELECT value FROM gemini_quota_settings WHERE name='gemini_quota_policy'",
            )
            .fetch_optional(&mut *tx)
            .await?;
            let minutes = tier_minutes(
                tier,
                [
                    &store.8.tiers,
                    &store.8.policy,
                    stored.as_deref().unwrap_or(""),
                ],
            );
            let seconds = minutes
                .checked_mul(60)
                .and_then(|t| now.timestamp().checked_add(t))
                .filter(|t| DateTime::from_timestamp(*t, 0).is_some())
                .ok_or(crate::accounts::Error::Storage)?;
            seconds
        } else {
            midnight(now)
        };
        let result = sqlx::query("UPDATE upstream_account_data SET rate_limited_at=?, rate_limit_reset_at=?
            WHERE account_id=? AND credential_tag=? AND coalesce(rate_limit_reset_at,0)<?
              AND EXISTS (SELECT 1 FROM managed_upstream_accounts a WHERE a.id=upstream_account_data.account_id AND a.deleted_at IS NULL AND a.proxy_id IS ?)")
            .bind(now.timestamp()).bind(until).bind(&self.id).bind(&self.credential_tag).bind(until)
            .bind(self.proxy.as_ref().map(|p| &p.id)).execute(&mut *tx).await?;
        if result.rows_affected() > 0 {
            record_change(&mut tx, &self.id).await?;
        }
        tx.commit().await?;
        Ok(())
    }
}
