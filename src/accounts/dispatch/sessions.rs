//! Account-local active sessions, independent of group-scoped sticky bindings.
use sqlx::SqliteConnection;
use std::collections::HashMap;

pub(in crate::accounts) fn idle_seconds(minutes: i64) -> i64 {
    // Leave room for the database timestamp and the legacy cache expiry grace.
    let minutes = if minutes > 0 { minutes } else { 5 };
    minutes.saturating_mul(60).min(i64::MAX / 2)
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
