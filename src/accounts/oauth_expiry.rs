//! Expire persisted administrator PKCE sessions even when no new flow starts.
use crate::Store;
use std::time::{Duration, SystemTime};
use tokio::time::MissedTickBehavior;

const BATCH: i64 = 256;
const TABLES: &[(&str, &str)] = &[
    ("grok_oauth_sessions", "expires_at<=?1"),
    (
        "gemini_oauth_sessions",
        "expires_at<=?1 AND retry_after<=?1",
    ),
    (
        "antigravity_oauth_sessions",
        "expires_at<=?1 AND retry_after<=?1",
    ),
];

async fn purge(
    pool: &sqlx::SqlitePool,
    table: &str,
    due: &str,
    cutoff: i64,
) -> Result<(), sqlx::Error> {
    // Both SQL fragments come from TABLES. Freeze the scan cutoff while
    // releasing SQLite's writer between batches.
    let candidates = format!("SELECT session_id FROM {table} WHERE {due}");
    let pending: bool = sqlx::query_scalar(&format!("SELECT EXISTS({candidates})"))
        .bind(cutoff)
        .fetch_one(pool)
        .await?;
    if !pending {
        return Ok(());
    }
    let delete = format!(
        "DELETE FROM {table} WHERE session_id IN ({candidates} ORDER BY expires_at LIMIT ?2)"
    );
    loop {
        let removed = sqlx::query(&delete)
            .bind(cutoff)
            .bind(BATCH)
            .execute(pool)
            .await?;
        if removed.rows_affected() < BATCH as u64 {
            return Ok(());
        }
    }
}

impl Store {
    pub async fn run_account_oauth_expiry(&self) {
        let mut poll = tokio::time::interval(Duration::from_secs(300));
        poll.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            poll.tick().await;
            let cutoff = chrono::DateTime::<chrono::Utc>::from(SystemTime::now()).timestamp();
            for &(table, due) in TABLES {
                if purge(&self.0, table, due, cutoff).await.is_err() {
                    self.log_warning("accounts.oauth", "Expired OAuth session cleanup deferred");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn expiry_drains_abandoned_sessions_and_preserves_in_flight_exchanges()
    -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(&dir.path().join("oauth.sqlite")).await?;
        let db = &store.0;
        sqlx::query("INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','admin')")
            .execute(db).await?;
        sqlx::query(
            "WITH RECURSIVE seq(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM seq WHERE i<=?)
            INSERT INTO grok_oauth_sessions(session_id,owner_id,envelope,expires_at)
            SELECT 'expired-'||i,'u',zeroblob(1),100 FROM seq",
        )
        .bind(BATCH)
        .execute(db)
        .await?;
        sqlx::query("INSERT INTO grok_oauth_sessions VALUES
            ('expired-consumed','u',NULL,100),('open','u',zeroblob(1),101),('consumed','u',NULL,101)")
            .execute(db).await?;
        for table in ["gemini_oauth_sessions", "antigravity_oauth_sessions"] {
            sqlx::query(&format!(
                "INSERT INTO {table}(session_id,envelope,expires_at,attempt_id,retry_after) VALUES
                ('abandoned',zeroblob(1),100,NULL,0),('open',zeroblob(1),101,NULL,0),
                ('inflight',zeroblob(1),99,'a',101),('stale',zeroblob(1),99,'b',100)"
            ))
            .execute(db)
            .await?;
        }

        for &(table, due) in TABLES {
            purge(db, table, due, 100).await?;
            let list = format!("SELECT session_id FROM {table} ORDER BY session_id");
            let ids: Vec<String> = sqlx::query_scalar(&list).fetch_all(db).await?;
            if table == "grok_oauth_sessions" {
                assert_eq!(ids, ["consumed", "open"]);
            } else {
                assert_eq!(ids, ["inflight", "open"]);
            }
            purge(db, table, due, 101).await?;
            purge(db, table, due, 101).await?;
            assert!(sqlx::query(&list).fetch_optional(db).await?.is_none());
        }
        Ok(())
    }
}
