use super::{Error, Result};
use sqlx::SqliteConnection;

pub(super) async fn require_route_inventory(db: &mut SqliteConnection) -> Result<()> {
    let incomplete:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM installation WHERE native_dispatch=0 AND NOT EXISTS(SELECT 1 FROM legacy_composite_route_manifest r JOIN legacy_usage_manifest h USING(source_id) WHERE r.singleton=1 AND h.singleton=1))").fetch_one(&mut *db).await?;
    if incomplete {
        return Err(Error::RoutesIncomplete);
    }
    Ok(())
}

pub(super) async fn archive(db: &mut SqliteConnection, id: &str) -> Result<()> {
    let kind: String = sqlx::query_scalar(
        "SELECT subscription_type FROM managed_groups WHERE id=? AND deleted_at IS NULL",
    )
    .bind(id)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(Error::GroupNotFound)?;
    require_route_inventory(db).await?;
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
    let us = now.timestamp_micros();
    if kind == "subscription" {
        sqlx::query(
            "UPDATE user_subscriptions SET deleted_at=? WHERE group_id=? AND deleted_at IS NULL",
        )
        .bind(us)
        .bind(id)
        .execute(&mut *db)
        .await?;
    }
    sqlx::query("DELETE FROM user_allowed_groups WHERE group_id=?")
        .bind(id)
        .execute(&mut *db)
        .await?;
    sqlx::query("DELETE FROM upstream_account_groups WHERE group_id=?")
        .bind(id)
        .execute(&mut *db)
        .await?;
    // Do not clear personal_keys.group_id: the gateway must refuse the deleted group.
    sqlx::query("UPDATE groups SET deleted_at=?,updated_at=? WHERE id=?")
        .bind(us)
        .bind(now.to_rfc3339_opts(chrono::SecondsFormat::Micros, true))
        .bind(id)
        .execute(&mut *db)
        .await?;
    super::repo::record_change(db, id).await?;
    Ok(())
}
