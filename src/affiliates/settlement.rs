use super::{rebate, transfer};
use crate::{Store, auth::Error};
use sqlx::SqlitePool;
use tokio::time::{Duration, MissedTickBehavior};

#[cfg(test)]
mod tests;

const PAGE_SIZE: i64 = 64;

impl Store {
    pub async fn run_affiliate_settlement(&self) {
        // The first tick is immediate, including after a restart or downtime.
        let mut clock = tokio::time::interval(Duration::from_secs(60));
        clock.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            clock.tick().await;
            let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
            if sweep(&self.0, now.timestamp_micros()).await.is_err() {
                self.log_warning(
                    "affiliate.settlement",
                    "Rebate settlement deferred for retry",
                );
            }
        }
    }
}

async fn sweep(pool: &SqlitePool, now: i64) -> Result<(), Error> {
    if !rebate::source_ready(&mut *pool.acquire().await?).await? {
        return Ok(());
    }
    let mut cursor = String::new();
    let mut failed = false;
    loop {
        // Old clients may already have thawed points. Do not depend on current
        // reward settings, an active session or the original invitation link.
        let users = sqlx::query_scalar::<_, String>(
            "SELECT a.user_id FROM user_affiliates a
             JOIN users u ON u.id=a.user_id AND u.deleted_at IS NULL
             WHERE a.user_id>?1 AND (a.aff_quota<>'0.00000000' OR EXISTS (
                 SELECT 1 FROM user_affiliate_ledger l
                 WHERE l.user_id=a.user_id AND l.action='accrue' AND l.frozen_until_us<=?2
             )) ORDER BY a.user_id LIMIT ?3",
        )
        .bind(&cursor)
        .bind(now)
        .bind(PAGE_SIZE)
        .fetch_all(pool)
        .await?;
        let more = users.len() == PAGE_SIZE as usize;
        for user in users {
            // One short transaction per owner. An outstanding refund or a
            // broken receipt must not block other owners on this or later pages.
            if settle_one(pool, &user, now).await.is_err() {
                failed = true;
            }
            cursor = user;
        }
        if !more {
            break;
        }
    }
    if failed {
        return Err(Error::Unavailable);
    }
    Ok(())
}

async fn settle_one(pool: &SqlitePool, user: &str, now: i64) -> Result<(), Error> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let eligible: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM user_affiliates a JOIN users u ON u.id=a.user_id
         WHERE a.user_id=? AND u.deleted_at IS NULL)",
    )
    .bind(user)
    .fetch_one(&mut *tx)
    .await?;
    if eligible {
        transfer::transfer(&mut tx, user, now).await?;
    }
    tx.commit().await?;
    Ok(())
}
