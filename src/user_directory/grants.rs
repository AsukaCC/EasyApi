use super::{Error, Result};
use serde_json::json;
use sqlx::SqliteConnection;
use std::collections::BTreeSet;

pub(super) async fn replace(
    db: &mut SqliteConnection,
    id: &str,
    raw: Vec<Option<String>>,
) -> Result<Vec<String>> {
    // The Go DTO echoes its submitted slice, while the join table stores a set of UUIDs.
    let submitted: Vec<String> = raw.into_iter().map(Option::unwrap_or_default).collect();
    let ids = submitted
        .iter()
        .filter(|s| !s.is_empty())
        .map(|s| uuid::Uuid::parse_str(s).map_err(|_| Error::InvalidGroupReference))
        .collect::<Result<BTreeSet<_>>>()?;
    let ids = json!(ids.into_iter().map(|u| u.to_string()).collect::<Vec<_>>()).to_string();
    let unknown: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM json_each(?) j LEFT JOIN managed_groups g ON g.id=j.value WHERE g.id IS NULL)").bind(&ids).fetch_one(&mut *db).await?;
    if unknown {
        return Err(Error::InvalidGroupReference);
    }
    sqlx::query("DELETE FROM user_allowed_groups WHERE user_id=? AND group_id NOT IN (SELECT value FROM json_each(?))")
        .bind(id).bind(&ids).execute(&mut *db).await?;
    sqlx::query("INSERT INTO user_allowed_groups(user_id,group_id) SELECT ?,value FROM json_each(?) WHERE true ON CONFLICT(user_id,group_id) DO NOTHING")
        .bind(id).bind(&ids).execute(&mut *db).await?;
    Ok(submitted)
}
