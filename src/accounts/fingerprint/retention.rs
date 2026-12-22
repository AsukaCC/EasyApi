//! Retention of the latest fingerprint inside encrypted account export data.
use super::snapshot::RETENTION;
use crate::{
    Store,
    accounts::{Error, Result, crypto, record_change},
};
use chrono::{DateTime, Duration, Utc};
use serde_json::Value;

/// Matches the repository cleanup order in the pinned PostgreSQL implementation.
/// Missing timestamps compare as minus infinity. Invalid timestamps preserve the row for retry.
fn deadline(raw: &Value) -> Result<i64> {
    let independent = raw["sampling_mode"] == "independent";
    let fields = if independent {
        &["started_at", "finished_at", "expires_at"][..]
    } else {
        &["finished_at", "expires_at", "started_at"][..]
    };
    for key in fields {
        let stamp = &raw[*key];
        if stamp.is_null() || stamp == "" {
            continue;
        }
        let at = stamp
            .as_str()
            .and_then(|s| s.parse::<DateTime<Utc>>().ok())
            .ok_or(Error::Storage)?;
        // Round up: an imported nanosecond stamp may fall between SQLite clock ticks.
        return Ok(at
            .timestamp_micros()
            .saturating_add(RETENTION.num_microseconds().unwrap())
            .saturating_add(i64::from(!at.timestamp_subsec_nanos().is_multiple_of(1000))));
    }
    Ok(i64::MIN)
}

enum Check {
    Schedule {
        deadline: Option<i64>,
        queued: Option<i64>,
    },
    Remove(Vec<u8>),
}

fn check_envelope(store: &Store, id: &str, blob: &[u8], now: DateTime<Utc>) -> Result<Check> {
    let mut fields: Value = crypto::open_json(&store.1, id, blob)?;
    let Some(extra) = fields.get_mut("extra").and_then(Value::as_object_mut) else {
        return Ok(Check::Schedule {
            deadline: None,
            queued: None,
        });
    };
    let Some(snapshot) = extra.get("model_fingerprint") else {
        return Ok(Check::Schedule {
            deadline: None,
            queued: None,
        });
    };
    let due = deadline(snapshot)?;
    if due > now.timestamp_micros() {
        return Ok(Check::Schedule {
            deadline: Some(due),
            queued: super::jobs::queue::queued_at(snapshot),
        });
    }
    extra.remove("model_fingerprint");
    let bytes = zeroize::Zeroizing::new(serde_json::to_vec(&fields).map_err(|_| Error::Storage)?);
    Ok(Check::Remove(crypto::seal_bytes(&store.1, id, &bytes)?))
}

async fn inspect(store: &Store, id: &str, now: DateTime<Utc>) -> Result<()> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let blob: Option<Vec<u8>> = sqlx::query_scalar(
        "SELECT envelope FROM upstream_account_data WHERE account_id=? AND fingerprint_check_us<=?
         AND EXISTS (SELECT 1 FROM upstream_accounts a WHERE a.id=account_id AND a.deleted_at IS NULL)",
    )
    .bind(id)
    .bind(now.timestamp_micros())
    .fetch_optional(&mut *tx)
    .await?;
    let Some(blob) = blob else { return Ok(()) };
    let check = check_envelope(store, id, &blob, now);
    let (next, queued) = match &check {
        Ok(Check::Remove(envelope)) => {
            sqlx::query("UPDATE upstream_account_data SET envelope=?,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE account_id=?")
                .bind(envelope).bind(id).execute(&mut *tx).await?;
            record_change(&mut tx, id).await?;
            (None, None)
        }
        Ok(Check::Schedule { deadline, queued }) => (*deadline, *queued),
        Err(_) => (Some((now + Duration::hours(1)).timestamp_micros()), None),
    };
    sqlx::query("UPDATE upstream_account_data SET fingerprint_check_us=?,fingerprint_queued_us=? WHERE account_id=?")
        .bind(next)
        .bind(queued)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    check.map(|_| ())
}

pub(super) async fn prune(store: &Store, now: DateTime<Utc>) -> Result<()> {
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT account_id FROM upstream_account_data WHERE fingerprint_check_us<=?
         AND EXISTS (SELECT 1 FROM upstream_accounts a WHERE a.id=account_id AND a.deleted_at IS NULL)
         ORDER BY fingerprint_check_us,account_id LIMIT 256",
    )
    .bind(now.timestamp_micros())
    .fetch_all(&store.0)
    .await?;
    let mut deferred = false;
    for id in ids {
        if inspect(store, &id, now).await.is_err() {
            deferred = true;
        }
    }
    if deferred {
        return Err(Error::Storage);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn retention_timestamp_precedence_and_precision() {
        let end = "2026-01-03T00:00:00Z";
        let mut snapshot = json!({"sampling_mode":"independent","started_at":"2026-01-01T00:00:00.000000001Z","finished_at":end});
        let at = |s: &str| (s.parse::<DateTime<Utc>>().unwrap() + RETENTION).timestamp_micros();
        assert_eq!(
            deadline(&snapshot).ok().unwrap(),
            at("2026-01-01T00:00:00Z") + 1
        );
        snapshot["started_at"] = json!("");
        assert_eq!(deadline(&snapshot).ok().unwrap(), at(end));
        snapshot["sampling_mode"] = json!("legacy");
        snapshot["started_at"] = json!("invalid");
        assert_eq!(deadline(&snapshot).ok().unwrap(), at(end));
        snapshot["finished_at"] = Value::Null;
        assert!(deadline(&snapshot).is_err());
        assert_eq!(deadline(&json!({})).ok().unwrap(), i64::MIN);
    }

    #[tokio::test]
    async fn cleanup_rechecks_replaced_envelope_and_preserves_export_fields() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("app.sqlite")).await.unwrap();
        let id = uuid::Uuid::now_v7().to_string();
        let now = super::super::now();
        let mut data = json!({
            "extra":{"model_fingerprint":{"finished_at":now},"unrelated":[1,2]},
            "credentials":{}, "future_export_field":true
        });
        let seal = |data: &Value| {
            crypto::seal_bytes(&store.1, &id, &serde_json::to_vec(data).unwrap())
                .ok()
                .unwrap()
        };
        sqlx::query("INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES(?,'fixture','openai','apikey')")
            .bind(&id).execute(&store.0).await.unwrap();
        sqlx::query("INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,auto_pause)
            VALUES(?,?,randomblob(32),'retention',0,1,1,10000,1)")
            .bind(&id).bind(seal(&data)).execute(&store.0).await.unwrap();
        let read = async || {
            sqlx::query_as::<_, (Option<i64>,Vec<u8>)>("SELECT fingerprint_check_us,envelope FROM upstream_account_data WHERE account_id=?")
                .bind(&id).fetch_one(&store.0).await.unwrap()
        };
        prune(&store, now).await.ok().unwrap();
        let (scheduled, original) = read().await;
        assert!(scheduled.unwrap() > now.timestamp_micros());
        let tick = now + Duration::minutes(1);
        data["extra"]["model_fingerprint"]["finished_at"] = json!(now - Duration::days(8));
        sqlx::query("UPDATE upstream_account_data SET envelope=? WHERE account_id=?")
            .bind(seal(&data))
            .bind(&id)
            .execute(&store.0)
            .await
            .unwrap();
        let (a, b) = tokio::join!(prune(&store, tick), prune(&store, tick));
        assert!(a.is_ok() && b.is_ok());
        let (scheduled, after) = read().await;
        assert_eq!(scheduled, None);
        assert_ne!(original, after);
        data["extra"]
            .as_object_mut()
            .unwrap()
            .remove("model_fingerprint");
        let decoded: Value = crypto::open_json(&store.1, &id, &after).ok().unwrap();
        assert_eq!(decoded, data);
        prune(&store, tick).await.ok().unwrap();
        assert_eq!(read().await.1, after);
    }
}
