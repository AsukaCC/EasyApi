use super::*;
use sqlx::{Connection, Row, sqlite::SqliteRow};

mod reminders;
pub use reminders::delivery::run_expiry_reminders;

fn now_us() -> i64 {
    DateTime::<Utc>::from(std::time::SystemTime::now()).timestamp_micros()
}

async fn apply(db: &mut SqliteConnection, p: &SqliteRow, us: i64, zone: Tz) -> Result<()> {
    let id: &str = p.try_get("id")?;
    let uid: &str = p.try_get("user_id")?;
    let live: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE id=? AND deleted_at IS NULL)")
            .bind(uid)
            .fetch_one(&mut *db)
            .await?;
    if !live {
        return Err(Error::Storage);
    }
    if !activate::target_ready(db, id, p.try_get("group_id")?, us).await? {
        return Ok(());
    }
    if let Some((block, end)) =
        crate::subscription_defaults::blocker(db, uid, p.try_get("platform")?, us).await?
    {
        sqlx::query("UPDATE pending_subscriptions SET last_error='',blocked_by=?,expected_activation_us=?,updated_at_us=? WHERE id=?").bind(block).bind(end).bind(us).bind(id).execute(db).await?;
    } else {
        activate::fulfill(db, p, "scheduled", &[], us, zone).await?;
    }
    Ok(())
}

async fn one(store: &Store, id: &str, zone: Tz) -> std::result::Result<(), sqlx::Error> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let us = now_us();
    // Re-read both source evidence and due state under the same lock as manual activation.
    let p=sqlx::query("SELECT * FROM subscription_expiry_queue WHERE id=? AND (expected_activation_us IS NULL OR expected_activation_us<=?)").bind(id).bind(us).fetch_optional(&mut *tx).await?;
    if let Some(p) = p {
        let mut grant = tx.begin().await?;
        if apply(&mut grant, &p, us, zone).await.is_ok() {
            grant.commit().await?;
        } else {
            grant.rollback().await?;
            // Record only a safe retry hint. No interval where a second writer can claim a failed grant.
            sqlx::query("UPDATE pending_subscriptions SET last_error='activation deferred',updated_at_us=?1,expected_activation_us=?1+60000000 WHERE id=?2 AND status='PENDING'").bind(us).bind(id).execute(&mut *tx).await?;
        }
    }
    tx.commit().await
}

async fn mark_expired(store: &Store, now: i64) -> std::result::Result<(), sqlx::Error> {
    sqlx::query("UPDATE user_subscriptions SET status='expired',updated_at_us=?1 WHERE deleted_at IS NULL AND status='active' AND expires_at_us<=?1 AND EXISTS(SELECT 1 FROM subscription_expiry_verified)").bind(now).execute(&store.0).await?;
    Ok(())
}

/// One expiry cycle: persist expired active terms before examining up to 100 due entitlements.
pub async fn expire_and_activate(store: &Store, zone: Tz) -> std::result::Result<(), sqlx::Error> {
    let now = now_us();
    mark_expired(store, now).await?;
    let due:Vec<String>=sqlx::query_scalar("SELECT id FROM subscription_expiry_queue WHERE expected_activation_us IS NULL OR expected_activation_us<=? ORDER BY expected_activation_us NULLS LAST,id LIMIT 100").bind(now).fetch_all(&store.0).await?;
    let mut first_error = None;
    for id in due {
        if let Err(e) = one(store, &id, zone).await {
            first_error.get_or_insert(e);
        }
    }
    reminders::enqueue(store, now_us()).await?;
    first_error.map_or(Ok(()), Err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn expiry_includes_the_exact_microsecond_without_moving_the_term() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("db")).await.unwrap();
        sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1); INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user'); INSERT INTO groups(id,name) VALUES('a','A'),('b','B'); INSERT INTO user_subscriptions(id,user_id,group_id,starts_at_us,expires_at_us,updated_at_us) VALUES('a','u','a',1,10,3),('b','u','b',1,11,3);").execute(&store.0).await.unwrap();
        mark_expired(&store, 10).await.unwrap();
        let v: Vec<(String, i64, i64)> = sqlx::query_as(
            "SELECT status,expires_at_us,updated_at_us FROM user_subscriptions ORDER BY id",
        )
        .fetch_all(&store.0)
        .await
        .unwrap();
        assert_eq!(v, [("expired".into(), 10, 10), ("active".into(), 11, 3)]);
    }
}
