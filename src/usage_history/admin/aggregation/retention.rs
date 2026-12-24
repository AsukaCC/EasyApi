//! Detail retention has a different cutoff from the published dashboard totals.
use super::{Result, Store, Tz, repo, scope};
use crate::usage_history::admin::cleanup;
use sqlx::{QueryBuilder, SqliteConnection};

const BATCH_SIZE: i64 = 10_000;

pub(super) async fn enqueue(
    db: &mut SqliteConnection,
    scope: &str,
    cutoff: i64,
    billing_cutoff: i64,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO dashboard_usage_retention(scope,cutoff_us) VALUES(?,?)
        ON CONFLICT(scope) DO UPDATE SET cutoff_us=max(cutoff_us,excluded.cutoff_us)",
    )
    .bind(scope)
    .bind(cutoff)
    .execute(&mut *db)
    .await?;
    sqlx::query("INSERT INTO dashboard_billing_retention(scope,cutoff_us) VALUES(?,?) ON CONFLICT(scope) DO UPDATE SET cutoff_us=max(cutoff_us,excluded.cutoff_us)")
        .bind(scope).bind(billing_cutoff).execute(db).await?;
    Ok(())
}

pub(super) async fn step(store: &Store, zone: Tz) -> Result<bool> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let archive = repo::source(&mut tx).await?;
    let scope = scope(&mut tx, archive, zone).await?;
    let Some((cutoff, cursor, id)) = sqlx::query_as::<_, (i64, Option<i64>, Option<String>)>(
        "SELECT cutoff_us,cursor_us,receipt_id FROM dashboard_usage_retention WHERE scope=?",
    )
    .bind(&scope)
    .fetch_optional(&mut *tx)
    .await?
    else {
        let worked = archive_billing(&mut tx, &scope, archive).await?;
        tx.commit().await?;
        return Ok(worked);
    };
    cleanup::prepare_targets(&mut tx).await?;
    let mut victims = QueryBuilder::new(
        "INSERT INTO temp.usage_cleanup_targets SELECT id,measured_us,CASE WHEN system_test THEN 2 ELSE archived END FROM admin_request_rows WHERE archived<=",
    );
    victims
        .push_bind(archive)
        .push(" AND measured_us<")
        .push_bind(cutoff);
    if let (Some(us), Some(id)) = (cursor, id) {
        victims
            .push(" AND (measured_us,id)>(")
            .push_bind(us)
            .push(",")
            .push_bind(id)
            .push(")");
    }
    victims
        .push(" ORDER BY measured_us,id LIMIT ")
        .push_bind(BATCH_SIZE);
    let count = victims.build().execute(&mut *tx).await?.rows_affected();
    if count > 0 {
        cleanup::remove_targets(&mut tx, archive, zone).await?;
    }
    if count == BATCH_SIZE as u64 {
        sqlx::query("UPDATE dashboard_usage_retention SET (cursor_us,receipt_id)=(
            SELECT measured_us,id FROM temp.usage_cleanup_targets ORDER BY measured_us DESC,id DESC LIMIT 1)
            WHERE scope=?").bind(&scope).execute(&mut *tx).await?;
    } else if cursor.is_some() {
        // Include old requests settled behind the cursor during a preceding batch.
        sqlx::query(
            "UPDATE dashboard_usage_retention SET cursor_us=NULL,receipt_id=NULL WHERE scope=?",
        )
        .bind(&scope)
        .execute(&mut *tx)
        .await?;
    } else {
        sqlx::query("DELETE FROM dashboard_usage_retention WHERE scope=?")
            .bind(&scope)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query("DELETE FROM temp.usage_cleanup_targets")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    if count > 0 {
        store.8.group_usage_wake.notify_one();
    }
    Ok(true)
}

async fn archive_billing(db: &mut SqliteConnection, scope: &str, archive: bool) -> Result<bool> {
    let cutoff: Option<i64> =
        sqlx::query_scalar("SELECT cutoff_us FROM dashboard_billing_retention WHERE scope=?")
            .bind(scope)
            .fetch_optional(&mut *db)
            .await?;
    let Some(cutoff) = cutoff else {
        return Ok(false);
    };
    let source = if archive {
        sqlx::query_scalar::<_, String>(
            "SELECT source_id FROM legacy_usage_manifest WHERE singleton=1",
        )
        .fetch_one(&mut *db)
        .await?
    } else {
        String::new()
    };
    let count=sqlx::query("UPDATE usage_billing_keys SET archive_created_us=coalesce(archive_created_us,live_us),
        archived_us=coalesce(archived_us,?),live_us=NULL WHERE (key_id,request_tag) IN (
        SELECT key_id,request_tag FROM usage_billing_keys WHERE source IN ('',?) AND live_us<? ORDER BY live_us,key_id,request_tag LIMIT ?)")
        .bind(super::now_us()).bind(source).bind(cutoff).bind(BATCH_SIZE).execute(&mut *db).await?.rows_affected();
    if count < BATCH_SIZE as u64 {
        sqlx::query("DELETE FROM dashboard_billing_retention WHERE scope=?")
            .bind(scope)
            .execute(db)
            .await?;
    }
    Ok(true)
}
