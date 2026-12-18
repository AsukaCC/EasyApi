use super::{Error, Result};
use serde::Serialize;
use sqlx::SqliteConnection;

#[derive(sqlx::FromRow, Serialize)]
pub(super) struct MembershipAudit {
    source: i64,
    destination: i64,
    missing: i64,
    additional: i64,
    priority_changed: i64,
    created_at_changed: i64,
    group_state_changed: i64,
}

pub(super) async fn audit(
    db: &mut SqliteConnection,
    source_account: &str,
    account: &str,
) -> Result<MembershipAudit> {
    Ok(sqlx::query_as(
        "WITH source AS (
            SELECT group_id,priority,created_us,source_group_deleted FROM legacy_account_group_memberships WHERE account_id=?1
         ), destination AS (
            SELECT group_id,priority,created_us FROM upstream_account_groups WHERE account_id=?2
         )
         SELECT count(*) AS source, (SELECT count(*) FROM destination) AS destination,
                count(*) FILTER (WHERE d.group_id IS NULL) AS missing,
                (SELECT count(*) FROM destination) - count(d.group_id) AS additional,
                count(*) FILTER (WHERE s.priority <> d.priority) AS priority_changed,
                count(*) FILTER (WHERE d.group_id IS NOT NULL AND d.created_us IS NOT s.created_us) AS created_at_changed,
                count(*) FILTER (WHERE g.id IS NULL OR (g.deleted_at IS NOT NULL) <> s.source_group_deleted) AS group_state_changed
         FROM source s LEFT JOIN destination d USING(group_id) LEFT JOIN groups g ON g.id=s.group_id"
    ).bind(source_account).bind(account).fetch_one(db).await?)
}

pub(super) async fn restore(
    db: &mut SqliteConnection,
    source_account: uuid::Uuid,
    account: &str,
) -> Result<()> {
    let old = source_account.to_string();
    let invalid: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM legacy_account_group_memberships m
            LEFT JOIN groups g ON g.id=m.group_id WHERE m.account_id=? AND
            (g.id IS NULL OR (g.deleted_at IS NOT NULL)<>m.source_group_deleted))",
    )
    .bind(&old)
    .fetch_one(&mut *db)
    .await?;
    if invalid {
        return Err(Error::ProxyFailure(
            axum::http::StatusCode::CONFLICT,
            "MIGRATION_GROUP_MISMATCH",
            "A group from the source snapshot is missing or its deletion status changed",
        ));
    }
    sqlx::query(
        "INSERT INTO upstream_account_groups(account_id,group_id,priority,created_us)
            SELECT ?,group_id,priority,created_us FROM legacy_account_group_memberships WHERE account_id=?",
    )
    .bind(account)
    .bind(&old)
    .execute(&mut *db)
    .await?;
    let groups = sqlx::query_scalar("SELECT group_id FROM upstream_account_groups WHERE account_id=? ORDER BY priority,group_id")
        .bind(account).fetch_all(&mut *db).await?;
    super::super::bulk_groups::notify_groups(db, account, &groups).await?;
    let saved = audit(db, &old, account).await?;
    if saved.missing != 0
        || saved.additional != 0
        || saved.priority_changed != 0
        || saved.created_at_changed != 0
        || saved.group_state_changed != 0
    {
        return Err(Error::ProxyFailure(
            axum::http::StatusCode::CONFLICT,
            "MIGRATION_GROUP_MISMATCH",
            "Restored group memberships differ from the source snapshot",
        ));
    }
    Ok(())
}
