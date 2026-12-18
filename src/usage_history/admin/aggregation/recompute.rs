use super::{Error, Result, Store, Tz, instant, repo, rollup, scope};
use crate::usage_history::midnight;
use sqlx::SqliteConnection;
use std::collections::BTreeSet;

pub(in crate::usage_history::admin) async fn enqueue(
    db: &mut SqliteConnection,
    archive: bool,
    zone: Tz,
    start: i64,
    end_inclusive: i64,
) -> Result<()> {
    if start > end_inclusive {
        return Ok(());
    }
    let (lo, hi) = rollup::bounds(
        start,
        end_inclusive.checked_add(1).ok_or(Error::Storage)?,
        zone,
    )?;
    super::super::group_summary::rollup::Tables::new(archive)
        .invalidate(db, start, zone)
        .await?;
    let scope = scope(db, archive, zone).await?;
    sqlx::query("INSERT INTO dashboard_recomputes(scope,cursor_us,end_us) VALUES(?,?,?)")
        .bind(scope)
        .bind(lo)
        .bind(hi)
        .execute(db)
        .await?;
    Ok(())
}

pub(super) async fn pending(db: &mut SqliteConnection) -> Result<bool> {
    Ok(
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM dashboard_recomputes)")
            .fetch_one(db)
            .await?,
    )
}
pub(super) async fn generation(db: &mut SqliteConnection) -> Result<i64> {
    Ok(
        sqlx::query_scalar("SELECT generation FROM dashboard_recompute_epoch WHERE singleton=1")
            .fetch_one(db)
            .await?,
    )
}
pub(super) async fn step(store: &Store, zone: Tz) -> Result<bool> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let archive = repo::source(&mut tx).await?;
    let scope = scope(&mut tx, archive, zone).await?;
    let Some((id, lo, end)) = sqlx::query_as::<_, (i64, i64, i64)>(
        "SELECT id,cursor_us,end_us FROM dashboard_recomputes WHERE scope=? ORDER BY id LIMIT 1",
    )
    .bind(&scope)
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(false);
    };
    let date = instant(lo)?.with_timezone(&zone).date_naive();
    let day = midnight(date, zone);
    let hi = midnight(date.succ_opt().ok_or(Error::Storage)?, zone).min(end);
    if hi <= lo {
        return Err(Error::Storage);
    }
    let stage = rollup::collect_hours(&mut tx, archive, zone, lo, hi).await?;
    sqlx::query("DELETE FROM dashboard_rollups WHERE scope=? AND period='hour' AND bucket_us>=? AND bucket_us<?")
        .bind(&scope).bind(lo).bind(hi).execute(&mut *tx).await?;
    sqlx::query("DELETE FROM dashboard_hour_users WHERE scope=? AND bucket_us>=? AND bucket_us<?")
        .bind(&scope)
        .bind(lo)
        .bind(hi)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM dashboard_rollups WHERE scope=? AND period='day' AND day_us=?")
        .bind(&scope)
        .bind(day)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM dashboard_day_users WHERE scope=? AND day_us=?")
        .bind(&scope)
        .bind(day)
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT OR IGNORE INTO dashboard_day_users SELECT scope,day_us,user_id FROM dashboard_hour_users WHERE scope=? AND day_us=?")
        .bind(&scope).bind(day).execute(&mut *tx).await?;
    stage
        .publish_days(&mut tx, &scope, zone, BTreeSet::from([day]))
        .await?;
    sqlx::query("UPDATE dashboard_recompute_epoch SET generation=generation+1 WHERE singleton=1")
        .execute(&mut *tx)
        .await?;
    if hi == end {
        sqlx::query("DELETE FROM dashboard_recomputes WHERE id=?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    } else {
        sqlx::query("UPDATE dashboard_recomputes SET cursor_us=? WHERE id=?")
            .bind(hi)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(true)
}
