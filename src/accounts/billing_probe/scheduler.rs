use super::*;

pub(super) fn due_time(fields: &PrivateFields) -> Option<i64> {
    let extra = fields.extra.as_ref()?;
    if extra
        .get("upstream_billing_probe_enabled")
        .and_then(Value::as_bool)
        != Some(true)
    {
        return None;
    }
    let next = extra
        .get(SNAPSHOT)
        .filter(|p| matches!(p["status"].as_str(), Some("ok" | "failed" | "unsupported")))
        .and_then(|p| p["next_probe_at"].as_str())
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok());
    Some(next.map_or(i64::MIN, |dt| dt.timestamp_micros()))
}

async fn refresh_index(store: &Store) -> Result<()> {
    let mut cursor = String::new();
    loop {
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        let ids:Vec<String>=sqlx::query_scalar("SELECT account_id FROM upstream_account_data JOIN managed_upstream_accounts a ON a.id=account_id WHERE probe_schedule_dirty=1 AND account_id>? ORDER BY account_id LIMIT 16")
            .bind(&cursor).fetch_all(&mut *tx).await?;
        if ids.is_empty() {
            tx.commit().await?;
            return Ok(());
        }
        for id in ids {
            let envelope: Vec<u8> =
                sqlx::query_scalar("SELECT envelope FROM upstream_account_data WHERE account_id=?")
                    .bind(&id)
                    .fetch_one(&mut *tx)
                    .await?;
            let due = match crypto::open(&store.1, &id, &envelope) {
                Ok(fields) => due_time(&fields),
                Err(_) => {
                    eprintln!("Unreadable account skipped during billing probe indexing");
                    None
                }
            };
            sqlx::query("UPDATE upstream_account_data SET probe_due_us=?,probe_schedule_dirty=0 WHERE account_id=?")
                .bind(due).bind(&id).execute(&mut *tx).await?;
            cursor = id;
        }
        tx.commit().await?;
    }
}

async fn due_accounts(store: &Store, now_us: i64) -> std::result::Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT d.account_id FROM upstream_account_data d
        JOIN managed_upstream_accounts a ON a.id=d.account_id
        LEFT JOIN account_import_origins b ON b.account_id=d.account_id
        WHERE d.fingerprint_cooldown_until_us IS NULL AND d.probe_schedule_dirty=0 AND d.probe_due_us IS NOT NULL AND d.status='active' AND d.probe_due_us<=?
        AND a.deleted_at IS NULL AND a.account_type='apikey' AND a.platform='openai'
        ORDER BY d.probe_due_us,coalesce(b.source_account_id,d.account_id),d.account_id LIMIT 20")
        .bind(now_us).fetch_all(&store.0).await
}

async fn cycle(store: &Store) -> Result<()> {
    let claimed=sqlx::query("UPDATE billing_probe_settings SET last_scan_minute=unixepoch()/60
        WHERE singleton=1 AND enabled AND (last_scan_minute IS NULL OR last_scan_minute<>unixepoch()/60)").execute(&store.0).await?;
    if claimed.rows_affected() == 0 {
        return Ok(());
    }
    refresh_index(store).await?;
    let ids = due_accounts(
        store,
        DateTime::<Utc>::from(SystemTime::now()).timestamp_micros(),
    )
    .await?;
    futures_util::future::join_all(ids.iter().map(|id| async move {
        if shared(store, None, id).await.is_err() {
            eprintln!("Scheduled account billing probe deferred")
        }
    }))
    .await;
    Ok(())
}

pub async fn run_billing_probes(store: &Store) {
    let mut ticks = tokio::time::interval(std::time::Duration::from_secs(60));
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        ticks.tick().await;
        if cycle(store).await.is_err() {
            eprintln!("Billing probe scan deferred")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn due_batch_uses_original_account_order_across_migrated_and_native_accounts() {
        let tmp = tempfile::tempdir().unwrap();
        let store = Store::open(&tmp.path().join("accounts.sqlite"))
            .await
            .unwrap();
        let mut tx = store.0.begin().await.unwrap();
        for n in 0..23 {
            let id = format!("account-{n:02}");
            sqlx::query("INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES(?,?,'openai','apikey')")
                .bind(&id).bind(&id).execute(&mut *tx).await.unwrap();
            sqlx::query("INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,auto_pause,probe_schedule_dirty,probe_due_us)
                VALUES(?,zeroblob(64),zeroblob(32),'import',?,1,0,10000,1,0,?)")
                .bind(&id).bind(n).bind(match n { 0 => 101, 1 => i64::MIN, _ => 100 })
                .execute(&mut *tx).await.unwrap();
            if n > 1 && n != 12 {
                sqlx::query(
                    "INSERT INTO account_import_origins VALUES('source',?,?,zeroblob(32),'{}')",
                )
                .bind(format!("account-{:02}", 24 - n))
                .bind(&id)
                .execute(&mut *tx)
                .await
                .unwrap();
            }
        }
        tx.commit().await.unwrap();
        let expected = std::iter::once(1)
            .chain((4..=22).rev())
            .map(|n| format!("account-{n:02}"))
            .collect::<Vec<_>>();
        assert_eq!(due_accounts(&store, 100).await.unwrap(), expected);
    }

    #[test]
    fn only_enabled_accounts_are_due_and_missing_snapshots_rank_first() {
        let mut fields = PrivateFields {
            credentials: Map::new(),
            extra: None,
            notes: None,
            error_message: String::new(),
            temp_unschedulable_reason: String::new(),
        };
        assert_eq!(due_time(&fields), None);
        fields.extra = Some(
            json!({"upstream_billing_probe_enabled":true})
                .as_object()
                .unwrap()
                .clone(),
        );
        assert_eq!(due_time(&fields), Some(i64::MIN));
        let now = DateTime::parse_from_rfc3339("2026-01-02T00:00:00Z").unwrap();
        fields
            .extra
            .as_mut()
            .unwrap()
            .insert(SNAPSHOT.into(), json!({"status":"ok","next_probe_at":now}));
        assert_eq!(due_time(&fields), Some(now.timestamp_micros()));
    }
}
