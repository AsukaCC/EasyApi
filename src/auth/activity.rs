use super::{Claims, Error};
use crate::Store;
use chrono::{DateTime, TimeDelta, Utc};
use hashlink::LinkedHashMap;
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};

const TOUCH_INTERVAL: Duration = Duration::from_secs(600);
const FAILURE_BACKOFF: Duration = Duration::from_secs(30);
const MAX_USERS: usize = 8192;

type Deadline = Arc<tokio::sync::Mutex<Instant>>;

#[derive(Default)]
pub(crate) struct Touches(Mutex<LinkedHashMap<String, Deadline>>);

impl Touches {
    fn for_user(&self, id: &str) -> Deadline {
        let mut entries = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(slot) = entries.to_back(id) {
            return slot.clone();
        }
        if entries.len() == MAX_USERS {
            entries.pop_front();
        }
        let slot = Arc::new(tokio::sync::Mutex::new(Instant::now()));
        entries.insert(id.to_owned(), slot.clone());
        slot
    }
}

impl Store {
    pub(super) async fn touch_panel_activity(&self, claims: &Claims) {
        let slot = self.2.last_active.for_user(&claims.user_id);
        let Ok(mut deadline) = slot.try_lock() else {
            return;
        };
        if Instant::now() < *deadline {
            return;
        }
        match self.touch_due_session(claims).await {
            Ok(delay) => *deadline = Instant::now() + delay,
            Err(Error::AccessRevoked | Error::Inactive) => (),
            Err(_) => *deadline = Instant::now() + FAILURE_BACKOFF,
        }
    }

    async fn touch_due_session(&self, claims: &Claims) -> Result<Duration, Error> {
        let previous: Option<Option<String>> = sqlx::query_scalar(
            "SELECT last_active_at FROM user_directory_profiles WHERE user_id=?",
        )
        .bind(&claims.user_id)
        .fetch_optional(&self.0)
        .await?;
        let Some(previous) = previous else {
            return Ok(FAILURE_BACKOFF);
        };
        if let Some(last) = previous.and_then(|s| DateTime::parse_from_rfc3339(&s).ok()) {
            let elapsed = (DateTime::<Utc>::from(SystemTime::now()) - last.to_utc())
                .to_std()
                .unwrap_or_default();
            if elapsed < TOUCH_INTERVAL {
                return Ok(TOUCH_INTERVAL - elapsed);
            }
        }

        // Serialize session revocation, concurrent touches and login with this update.
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        Self::access_on(&mut tx, claims).await?;
        let now = DateTime::<Utc>::from(SystemTime::now());
        let cutoff = now - TimeDelta::seconds(TOUCH_INTERVAL.as_secs() as i64);
        sqlx::query(
            "UPDATE user_directory_profiles SET last_active_at=? WHERE user_id=?
             AND (last_active_at IS NULL OR last_active_at COLLATE directory_time <= ?)",
        )
        .bind(now.to_rfc3339())
        .bind(&claims.user_id)
        .bind(cutoff.to_rfc3339())
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(TOUCH_INTERVAL)
    }
}
