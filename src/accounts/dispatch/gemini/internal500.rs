//! Scheduling penalties after three matching INTERNAL responses on the same account.
use crate::{
    Store,
    accounts::{Result, temp_rules},
};
use serde_json::Value;
use sqlx::SqliteConnection;

pub(in crate::accounts) fn matches(status: u16, bytes: &[u8]) -> bool {
    if status != 500 {
        return false;
    }
    let Ok(body) = serde_json::from_slice::<Value>(bytes) else {
        return false;
    };
    let error = &body["error"];
    (error["code"] == 500 || error["code"] == "500")
        && error["status"] == "INTERNAL"
        && error["message"] == "Internal error encountered."
}

fn seconds(variable: &str, fallback: i64) -> i64 {
    std::env::var(variable)
        .ok()
        .and_then(|s| s.trim().parse::<i64>().ok())
        // Keep the override inside an upstream time.Duration.
        .filter(|s| (1..=i64::MAX / 1_000_000_000).contains(s))
        .unwrap_or(fallback)
}

fn duration_text(seconds: i64) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 {
        format!("{h}h{m}m{s}s")
    } else if m > 0 {
        format!("{m}m{s}s")
    } else {
        format!("{s}s")
    }
}

/// Caller owns the write transaction and has checked account/credential/proxy identity.
pub(in crate::accounts) async fn apply(
    db: &mut SqliteConnection,
    store: &Store,
    id: &str,
    tag: &[u8],
    model: &str,
    now_ms: i64,
) -> Result<()> {
    let now = now_ms / 1000;
    let name = super::quota_limits::normalized(model);
    let change = if name.starts_with("gemini-") && name.contains("-image") {
        let delay = seconds(
            "GATEWAY_ANTIGRAVITY_INTERNAL500_IMAGE_COOLDOWN_SECONDS",
            120,
        );
        temp_rules::Change::ProviderModelLimits {
            model: name,
            family: None,
            until: now + delay,
        }
    } else {
        let rounds: i64 = sqlx::query_scalar(
            "INSERT INTO antigravity_internal_errors(account_id,rounds,expires_ms) VALUES(?1,1,?2+86400000)
             ON CONFLICT(account_id) DO UPDATE SET
               rounds=CASE WHEN expires_ms<=?2 THEN 1 ELSE rounds+1 END,
               expires_ms=CASE WHEN expires_ms<=?2 THEN excluded.expires_ms ELSE expires_ms END
             RETURNING rounds"
        ).bind(id).bind(now_ms).fetch_one(&mut *db).await?;
        let disable = !matches!(
            std::env::var("GATEWAY_ANTIGRAVITY_INTERNAL500_DISABLE_ACCOUNT")
                .unwrap_or_default()
                .trim(),
            "0" | "f" | "F" | "False" | "FALSE" | "false"
        );
        if rounds >= 3 && disable {
            temp_rules::Change::AuthError(format!(
                "INTERNAL 500 consecutive failures: {rounds} rounds"
            ))
        } else {
            let tier = rounds.min(2);
            let delay = if tier == 1 {
                seconds("GATEWAY_ANTIGRAVITY_INTERNAL500_TIER1_SECONDS", 1800)
            } else {
                seconds("GATEWAY_ANTIGRAVITY_INTERNAL500_TIER2_SECONDS", 7200)
            };
            temp_rules::Change::Account {
                until: now + delay,
                reason: format!(
                    "INTERNAL 500 x{tier} (temp unsched {})",
                    duration_text(delay)
                ),
            }
        }
    };
    temp_rules::apply_on(db, store, id, tag, change, now).await
}

pub(in crate::accounts) async fn reset(db: &mut SqliteConnection, id: &str) -> Result<()> {
    sqlx::query("DELETE FROM antigravity_internal_errors WHERE account_id=?")
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

impl super::Account {
    pub(super) async fn record_internal_round(&self, store: &Store) -> Result<()> {
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        let current: bool = sqlx::query_scalar(
            "SELECT EXISTS(
            SELECT 1 FROM managed_upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id
            WHERE a.id=? AND a.deleted_at IS NULL AND a.proxy_id IS ? AND d.credential_tag=?)",
        )
        .bind(&self.id)
        .bind(self.proxy.as_ref().map(|p| &p.id))
        .bind(&self.credential_tag)
        .fetch_one(&mut *tx)
        .await?;
        if current {
            let now_ms: i64 =
                sqlx::query_scalar("SELECT CAST(round(unixepoch('subsec')*1000) AS INTEGER)")
                    .fetch_one(&mut *tx)
                    .await?;
            apply(
                &mut tx,
                store,
                &self.id,
                &self.credential_tag,
                &self.model,
                now_ms,
            )
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    pub(super) async fn reset_internal_rounds(&self, store: &Store) -> Result<()> {
        sqlx::query(
            "DELETE FROM antigravity_internal_errors WHERE account_id=?1 AND EXISTS(
            SELECT 1 FROM managed_upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id
            WHERE a.id=?1 AND a.deleted_at IS NULL AND a.proxy_id IS ?2 AND d.credential_tag=?3)",
        )
        .bind(&self.id)
        .bind(self.proxy.as_ref().map(|p| &p.id))
        .bind(&self.credential_tag)
        .execute(&store.0)
        .await?;
        Ok(())
    }
}
