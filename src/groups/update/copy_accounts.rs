use super::{Error, Result};
use sqlx::SqliteConnection;
use std::collections::HashSet;

pub(super) fn compatible(target: &str, source: &str) -> bool {
    target == "openai" && source == "openai"
}

pub(super) async fn validate(
    db: &mut SqliteConnection,
    id: &str,
    platform: &str,
    sources: Vec<Option<String>>,
) -> Result<String> {
    // Preserve source order for error reporting. Resolve UUID aliases before checking self.
    let mut seen = HashSet::new();
    let sources: Vec<_> = sources
        .into_iter()
        .map(|s| s.and_then(|s| super::super::storage_uuid(&s)))
        .filter(|s| seen.insert(s.clone()))
        .collect();
    if sources.iter().any(|s| s.as_deref() == Some(id)) {
        return Err(Error::UpdateService);
    }
    let batch = serde_json::to_string(&sources)?;
    let platforms:Vec<Option<String>> = sqlx::query_scalar("SELECT g.platform FROM json_each(?) j LEFT JOIN managed_groups g ON g.id=j.value AND g.deleted_at IS NULL ORDER BY j.key")
        .bind(&batch).fetch_all(&mut *db).await.map_err(|_| Error::UpdateService)?;
    for (source, p) in sources.iter().zip(platforms) {
        if source.is_none() {
            return Err(Error::UpdateService);
        }
        if !compatible(platform, &p.ok_or(Error::GroupNotFound)?) {
            return Err(Error::UpdateService);
        }
    }
    Ok(batch)
}

pub(super) async fn replace(
    db: &mut SqliteConnection,
    id: &str,
    platform: &str,
    oauth_only: bool,
    batch: String,
) -> Result<u64> {
    sqlx::query("DELETE FROM upstream_account_groups WHERE group_id=?")
        .bind(id)
        .execute(&mut *db)
        .await
        .map_err(|_| Error::UpdateService)?;
    // Unfiltered Go path reads the link table directly, including archived links. Only the
    // OAuth filter loads live account records; neither path filters by scheduling status.
    let filter = oauth_only && matches!(platform, "openai");
    let result=sqlx::query("INSERT INTO upstream_account_groups(account_id,group_id)
        SELECT DISTINCT b.account_id,?1 FROM upstream_account_groups b
        WHERE b.group_id IN (SELECT value FROM json_each(?2)) AND (NOT ?3 OR EXISTS
          (SELECT 1 FROM upstream_accounts a WHERE a.id=b.account_id AND a.deleted_at IS NULL AND a.account_type!='apikey'))")
        .bind(id).bind(batch).bind(filter).execute(db).await.map_err(|_| Error::UpdateService)?;
    Ok(result.rows_affected())
}
