//! SQLite maintains the gateway candidate indexes in the same transaction as the
//! account, group and binding writes. No separate Redis snapshot needs rebuilding.
use crate::Store;
use std::time::Duration;
use tokio::time::MissedTickBehavior;

async fn consume(store: &Store) -> Result<(), sqlx::Error> {
    let due: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM account_scheduler_events WHERE consumed=0)
             OR EXISTS(SELECT 1 FROM group_scheduler_events WHERE consumed=0)
             OR EXISTS(SELECT 1 FROM account_scheduler_events WHERE consumed=1 AND created_at<unixepoch()-10)
             OR EXISTS(SELECT 1 FROM group_scheduler_events WHERE consumed=1 AND created_at<unixepoch()-10)",
    )
    .fetch_one(&store.0)
    .await?;
    if !due {
        return Ok(());
    }
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    sqlx::query(
        "UPDATE account_scheduler_events SET dedup_key=NULL,consumed=1
         WHERE id IN (SELECT id FROM account_scheduler_events WHERE consumed=0 ORDER BY id LIMIT 200)",
    ).execute(&mut *tx).await?;
    sqlx::query(
        "UPDATE group_scheduler_events SET consumed=1,dedup_key=NULL
         WHERE id IN (SELECT id FROM group_scheduler_events WHERE consumed=0 ORDER BY id LIMIT 200)",
    ).execute(&mut *tx).await?;
    sqlx::query(
        "DELETE FROM account_scheduler_events WHERE id IN (
         SELECT id FROM account_scheduler_events WHERE consumed=1 AND created_at<unixepoch()-10 ORDER BY created_at,id LIMIT 5000)",
    ).execute(&mut *tx).await?;
    sqlx::query(
        "DELETE FROM group_scheduler_events WHERE id IN (
         SELECT id FROM group_scheduler_events WHERE consumed=1 AND created_at<unixepoch()-10 ORDER BY created_at,id LIMIT 5000)",
    ).execute(&mut *tx).await?;
    tx.commit().await
}

impl Store {
    pub async fn run_scheduler_outbox(&self) {
        let seconds = self
            .8
            .outbox_poll_interval_seconds
            .map_or(1, |n| u64::from(n.get()));
        let mut poll = tokio::time::interval(Duration::from_secs(seconds));
        poll.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            poll.tick().await;
            if consume(self).await.is_err() {
                self.log_warning(
                    "scheduler.outbox",
                    "Scheduler notification processing deferred",
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn both_queues_resume_without_losing_newer_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("scheduler.sqlite");
        let store = Store::open(&path).await.unwrap();
        let db = &store.0;
        // Older rows without a dedup key and a current, keyed change may coexist.
        sqlx::query("WITH RECURSIVE seq(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM seq WHERE i<199)
            INSERT INTO account_scheduler_events(event_type,payload,created_at) SELECT 'account_bulk_changed','{}',0 FROM seq")
            .execute(db).await.unwrap();
        let mut conn = db.acquire().await.unwrap();
        super::super::record_change(&mut conn, "example")
            .await
            .ok()
            .unwrap();
        super::super::record_change(&mut conn, "waiting")
            .await
            .ok()
            .unwrap();
        drop(conn);
        sqlx::query("INSERT INTO group_scheduler_events(event_type,group_id,created_at) VALUES('group_changed','group',0)")
            .execute(db).await.unwrap();
        sqlx::query("CREATE TRIGGER fail_group BEFORE UPDATE ON group_scheduler_events BEGIN SELECT RAISE(ABORT,'fixture'); END")
            .execute(db).await.unwrap();
        assert!(consume(&store).await.is_err());
        assert_eq!(
            sqlx::query_as::<_, (i64, i64)>(
                "SELECT count(*),count(dedup_key) FROM account_scheduler_events WHERE consumed=0"
            )
            .fetch_one(db)
            .await
            .unwrap(),
            (201, 2)
        );
        sqlx::query("DROP TRIGGER fail_group")
            .execute(db)
            .await
            .unwrap();
        // Keep this synthetic row inside the grace period regardless of test duration.
        sqlx::query("UPDATE account_scheduler_events SET created_at=unixepoch()+60 WHERE account_id='example'")
            .execute(db).await.unwrap();
        consume(&store).await.unwrap();
        assert_eq!(
            sqlx::query_as::<_, (i64, i64, i64)>(
                "SELECT count(*),sum(consumed),count(dedup_key) FROM account_scheduler_events"
            )
            .fetch_one(db)
            .await
            .unwrap(),
            (2, 1, 1)
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM group_scheduler_events")
                .fetch_one(db)
                .await
                .unwrap(),
            0
        );
        let mut conn = db.acquire().await.unwrap();
        super::super::record_change(&mut conn, "example")
            .await
            .ok()
            .unwrap();
        drop(conn);
        db.close().await;
        let restarted = Store::open(&path).await.unwrap();
        sqlx::query("UPDATE account_scheduler_events SET created_at=0")
            .execute(&restarted.0)
            .await
            .unwrap();
        consume(&restarted).await.unwrap();
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM account_scheduler_events")
                .fetch_one(&restarted.0)
                .await
                .unwrap(),
            0
        );
    }
}
