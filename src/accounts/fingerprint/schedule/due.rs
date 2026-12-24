//! A due row is a proposal. Recheck its encrypted options, owner and slot on admission.
use super::*;

#[derive(sqlx::FromRow)]
pub(in crate::accounts) struct Due {
    id: String,
    account_id: String,
    user_id: String,
    options: Vec<u8>,
    next_run_us: i64,
}
impl Due {
    pub(in crate::accounts) async fn owner(
        &self,
        db: &mut SqliteConnection,
        id: &str,
        at: DateTime<Utc>,
    ) -> Result<String> {
        if id != self.account_id {
            return Err(Error::Denied.into());
        }
        let eligible:bool=sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM model_fingerprint_schedules s
             JOIN users u ON u.id=s.user_id JOIN managed_upstream_accounts a ON a.id=s.account_id
             JOIN upstream_account_data d ON d.account_id=a.id
             WHERE s.account_id=? AND s.id=? AND s.enabled AND s.options=? AND s.user_id=?
               AND s.next_run_us=? AND s.next_run_us<=?
               AND u.role='admin' AND u.status='active' AND u.deleted_at IS NULL
               AND a.deleted_at IS NULL AND d.status='active' AND d.fingerprint_cooldown_until_us IS NULL
               AND (d.expires_at IS NULL OR d.expires_at>?))"
        ).bind(id).bind(&self.id).bind(&self.options).bind(&self.user_id).bind(self.next_run_us)
            .bind(at.timestamp_micros()).bind(at.timestamp()).fetch_one(db).await.map_err(Error::from)?;
        if !eligible {
            return Err(Error::Denied.into());
        }
        Ok(self.user_id.clone())
    }
    fn stored(&self, store: &Store) -> crate::accounts::Result<Stored> {
        crypto::open_json(&store.1, &context(&self.id), &self.options)
    }
    fn next(
        &self,
        stored: &Stored,
        at: DateTime<Utc>,
    ) -> crate::accounts::Result<Option<DateTime<Utc>>> {
        let utc = Window::full_day(chrono_tz::UTC);
        let window = stored.time_window.as_ref().unwrap_or(&utc);
        if !window.contains(at, window.zone()?) {
            return Ok(None);
        }
        let before = DateTime::from_timestamp_micros(self.next_run_us)
            .and_then(|due| due.checked_sub_signed(Duration::nanoseconds(1)))
            .ok_or(Error::Storage)?;
        if window.next(before, stored.tests_per_day)? > at {
            return Ok(None);
        }
        window.next(at, stored.tests_per_day).map(Some)
    }
    pub(in crate::accounts) async fn advance(
        &self,
        db: &mut SqliteConnection,
        store: &Store,
        at: DateTime<Utc>,
        snapshot: &serde_json::Value,
    ) -> crate::accounts::Result<()> {
        let stored = self.stored(store)?;
        // The pinned claim also compares the effective request with the saved
        // options. Legacy options may differ after trimming or protocol selection.
        if snapshot["model"].as_str() != Some(&stored.options.model_id)
            || snapshot["protocol"].as_str() != Some(&stored.options.protocol)
            || snapshot["reasoning_effort"].as_str().unwrap_or_default()
                != stored.options.reasoning_effort
        {
            return Err(Error::Denied);
        }
        let next = self.next(&stored, at)?.ok_or(Error::Denied)?;
        let updated=sqlx::query("UPDATE model_fingerprint_schedules SET next_run_us=? WHERE id=? AND next_run_us=? AND enabled")
            .bind(next.timestamp_micros()).bind(&self.id).bind(self.next_run_us).execute(db).await?;
        if updated.rows_affected() != 1 {
            return Err(Error::Denied);
        }
        Ok(())
    }
}

pub(in crate::accounts) async fn scan(store: &Store) -> crate::accounts::Result<()> {
    let at = crate::accounts::fingerprint::now();
    let mut cursor = (i64::MIN, String::new());
    let mut ready = Vec::new();
    // Closed local windows cannot consume the 100 due-plan places.
    while ready.len() < 100 {
        let page:Vec<Due>=sqlx::query_as(
            "SELECT s.id,s.account_id,s.user_id,s.options,s.next_run_us FROM model_fingerprint_schedules s
             JOIN managed_upstream_accounts a ON a.id=s.account_id JOIN upstream_account_data d ON d.account_id=a.id
             JOIN users u ON u.id=s.user_id WHERE s.enabled=1 AND s.next_run_us<=?
               AND (s.next_run_us,s.account_id)>(?,?) AND a.deleted_at IS NULL AND d.status='active'
               AND d.fingerprint_cooldown_until_us IS NULL
               AND (d.expires_at IS NULL OR d.expires_at>?) AND u.role='admin' AND u.status='active' AND u.deleted_at IS NULL
             ORDER BY s.next_run_us,s.account_id LIMIT 100"
        ).bind(at.timestamp_micros()).bind(cursor.0).bind(&cursor.1).bind(at.timestamp()).fetch_all(&store.0).await?;
        let last_page = page.len() < 100;
        for plan in page {
            cursor = (plan.next_run_us, plan.account_id.clone());
            match plan
                .stored(store)
                .and_then(|stored| Ok(plan.next(&stored, at)?.map(|_| stored.options)))
            {
                Ok(Some(options)) => ready.push((plan, options)),
                Ok(None) => (),
                Err(_) => store.log_warning(
                    "account.model_fingerprint",
                    "Could not read fingerprint schedule",
                ),
            }
            if ready.len() == 100 {
                break;
            }
        }
        if last_page {
            break;
        }
    }
    for (plan, options) in ready {
        if super::super::jobs::submit(
            store,
            crate::accounts::fingerprint::Actor::Scheduled(&plan),
            &plan.account_id,
            options,
        )
        .await
        .is_err()
        {
            store.log_warning(
                "account.model_fingerprint",
                "Scheduled fingerprint admission deferred",
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn two_scans_ignore_an_obsolete_key_and_skip_an_invalid_target_once() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("app.sqlite")).await.unwrap();
        let id = uuid::Uuid::now_v7().to_string();
        let fields: crate::accounts::dto::PrivateFields =
            serde_json::from_value(json!({"credentials":{}})).unwrap();
        let envelope = crypto::seal(&store.1, &id, &fields).ok().unwrap();
        sqlx::query("INSERT INTO users(id,email,password_hash,role) VALUES('owner','schedule@example.test','','admin')").execute(&store.0).await.unwrap();
        sqlx::query("INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES(?,'fixture','openai','apikey')").bind(&id).execute(&store.0).await.unwrap();
        sqlx::query("INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,auto_pause,status,schedulable)
             VALUES(?,?,randomblob(32),'fixture',0,1,1,10000,1,'active',1)").bind(&id).bind(envelope).execute(&store.0).await.unwrap();
        let blob = crypto::seal_bytes(
            &store.1,
            &context("plan"),
            br#"{"model_id":"fixture","api_key_id":"missing","protocol":"chat"}"#,
        )
        .ok()
        .unwrap();
        sqlx::query("INSERT INTO model_fingerprint_schedules(id,account_id,user_id,enabled,options,next_run_us) VALUES('plan',?,'owner',1,?,0)")
            .bind(&id).bind(blob).execute(&store.0).await.unwrap();
        let start = crate::accounts::fingerprint::now();
        let (one, two) = tokio::join!(scan(&store), scan(&store));
        assert!(one.is_ok() && two.is_ok());
        let mut db = store.0.acquire().await.unwrap();
        let (count, runs) =
            crate::accounts::fingerprint::repo::history(&mut db, &store, &id, 1, 10, start)
                .await
                .ok()
                .unwrap();
        assert_eq!(count, 1);
        let saved = json!(runs);
        assert_eq!(saved[0]["source"], "scheduled");
        assert_eq!(saved[0]["status"], "failed");
        assert_eq!(saved[0]["error"], "preparation_failed");
        assert!(saved[0].get("api_key_id").is_none());
        let next: i64 = sqlx::query_scalar(
            "SELECT next_run_us FROM model_fingerprint_schedules WHERE id='plan'",
        )
        .fetch_one(&mut *db)
        .await
        .unwrap();
        assert!(next > start.timestamp_micros());
        assert_eq!(next % 3_600_000_000, 0);
        sqlx::query("UPDATE users SET role='user' WHERE id='owner'")
            .execute(&mut *db)
            .await
            .unwrap();
        sqlx::query("UPDATE model_fingerprint_schedules SET next_run_us=0")
            .execute(&mut *db)
            .await
            .unwrap();
        drop(db);
        assert!(scan(&store).await.is_ok());
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT next_run_us FROM model_fingerprint_schedules WHERE id='plan'"
            )
            .fetch_one(&store.0)
            .await
            .unwrap(),
            0
        );
    }
}
