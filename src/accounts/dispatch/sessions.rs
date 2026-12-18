//! Account-local active sessions, independent of group-scoped sticky bindings.
use super::super::{capacity::limit, dto::Object};
use sqlx::SqliteConnection;
use std::collections::HashMap;

pub(crate) struct SessionLimit {
    maximum: i64,
    idle_seconds: i64,
}

pub(in crate::accounts) fn idle_seconds(minutes: i64) -> i64 {
    // Leave room for the database timestamp and the legacy cache expiry grace.
    let minutes = if minutes > 0 { minutes } else { 5 };
    minutes.saturating_mul(60).min(i64::MAX / 2)
}

impl SessionLimit {
    pub(super) fn read(extra: Option<&Object>) -> Option<Self> {
        let get = |key: &str| limit(extra.and_then(|m| m.get(key)));
        let maximum = get("max_sessions");
        (maximum > 0).then(|| Self {
            maximum,
            idle_seconds: idle_seconds(get("session_idle_timeout_minutes")),
        })
    }

    pub(super) async fn allows(
        &self,
        db: &mut SqliteConnection,
        account: &str,
        tag: &[u8],
    ) -> Result<bool, sqlx::Error> {
        sqlx::query_scalar(
            "SELECT count(DISTINCT session_tag) < ? OR coalesce(max(session_tag=?),0)
            FROM active_anthropic_session_activity WHERE account_id=? AND last_seen>unixepoch()-?",
        )
        .bind(self.maximum)
        .bind(tag)
        .bind(account)
        .bind(self.idle_seconds)
        .fetch_one(db)
        .await
    }

    pub(super) async fn register(
        &self,
        db: &mut SqliteConnection,
        account: &str,
        tag: &[u8],
        receipt: &str,
    ) -> Result<(), sqlx::Error> {
        // Selection and registration share the admission writer transaction.
        sqlx::query("DELETE FROM anthropic_session_buckets WHERE account_id IN
            (SELECT account_id FROM anthropic_session_buckets WHERE expires_at<=unixepoch() ORDER BY expires_at LIMIT 64)
            OR (account_id=? AND (expires_at<=unixepoch() OR imported_expires_ms<=CAST(round(unixepoch('subsec')*1000) AS INTEGER)))").bind(account).execute(&mut *db).await?;
        sqlx::query("INSERT INTO anthropic_session_buckets(account_id,expires_at) VALUES(?,unixepoch()+?+60)
            ON CONFLICT(account_id) DO UPDATE SET expires_at=excluded.expires_at,imported_expires_ms=NULL")
            .bind(account).bind(self.idle_seconds).execute(&mut *db).await?;
        // A subsequent rejected or cancelled turn must preserve the last served turn.
        sqlx::query(
            "DELETE FROM anthropic_account_sessions WHERE account_id=? AND last_seen<=unixepoch()-?",
        )
        .bind(account)
        .bind(self.idle_seconds)
        .execute(&mut *db)
        .await?;
        sqlx::query(
            "INSERT INTO anthropic_account_sessions(account_id,session_tag,receipt_id,last_seen)
            VALUES(?,?,?,unixepoch())",
        )
        .bind(account)
        .bind(tag)
        .bind(receipt)
        .execute(db)
        .await?;
        Ok(())
    }
}

pub(in crate::accounts) async fn counts(
    db: &mut SqliteConnection,
    idle: &HashMap<String, i64>,
) -> Result<HashMap<String, i64>, sqlx::Error> {
    if idle.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = sqlx::query_as::<_, (String, i64)>(
        "SELECT i.key,count(DISTINCT s.session_tag)
        FROM json_each(?) i JOIN active_anthropic_session_activity s ON s.account_id=i.key
        AND s.last_seen>unixepoch()-i.value GROUP BY i.key",
    )
    .bind(serde_json::json!(idle).to_string())
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().collect())
}
