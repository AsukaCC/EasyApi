use super::{Error, Result, crypto, weekly};
use crate::auth::keys::Keys;
use serde_json::Value;
use sqlx::SqliteConnection;

// The caller holds the proxy write transaction. Read one authenticated envelope at a
// time: the stored account document may be almost as large as the import body limit.
pub(crate) async fn invalidate_proxy_probes(
    db: &mut SqliteConnection,
    keys: &Keys,
    proxy: &str,
) -> Result<()> {
    invalidate(db, keys, proxy, true).await
}

pub(super) async fn invalidate_expired_proxy_probes(
    db: &mut SqliteConnection,
    keys: &Keys,
    proxy: &str,
) -> Result<()> {
    invalidate(db, keys, proxy, false).await
}

async fn invalidate(
    db: &mut SqliteConnection,
    keys: &Keys,
    proxy: &str,
    require_envelope: bool,
) -> Result<()> {
    let mut cursor = String::new();
    let mut changed = Vec::new();
    while let Some((id, envelope)) = sqlx::query_as::<_, (String, Option<Vec<u8>>)>(
        "SELECT a.id,d.envelope FROM managed_upstream_accounts a
         LEFT JOIN upstream_account_data d ON d.account_id=a.id
         WHERE a.proxy_id=? AND a.account_type='apikey' AND a.deleted_at IS NULL AND a.id>?
         AND (? OR d.account_id IS NOT NULL) ORDER BY a.id LIMIT 1",
    )
    .bind(proxy)
    .bind(&cursor)
    .bind(require_envelope)
    .fetch_optional(&mut *db)
    .await?
    {
        cursor.clone_from(&id);
        let envelope = envelope.ok_or(Error::Storage)?;
        let mut fields = crypto::open(keys, &id, &envelope)?;
        let Some(extra) = fields.extra.as_mut() else {
            continue;
        };
        if extra
            .get("upstream_billing_probe")
            .is_none_or(Value::is_null)
        {
            continue;
        }
        extra.remove("upstream_billing_probe");
        let sealed = crypto::seal(keys, &id, &fields)?;
        let updated: String = sqlx::query_scalar(
            "UPDATE upstream_account_data SET envelope=?,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
             WHERE account_id=? RETURNING updated_at",
        )
        .bind(sealed)
        .bind(&id)
        .fetch_one(&mut *db)
        .await?;
        weekly::save(db, &id, fields.extra.as_ref(), &updated).await?;
        changed.push(id);
        if changed.len() == 500 {
            super::notify_bulk_change(db, &changed).await?;
            changed.clear();
        }
    }
    if !changed.is_empty() {
        super::notify_bulk_change(db, &changed).await?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Store, accounts::dto::PrivateFields};
    use serde_json::json;

    #[tokio::test]
    async fn invalidation_is_scoped_to_populated_snapshots_and_queues_sorted_chunks_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("db")).await.unwrap();
        let mut db = store.0.begin().await.unwrap();
        sqlx::query("INSERT INTO upstream_proxies(id,identity_tag,name,protocol,host,port,auth_sealed,status,fallback_mode,expiry_warn_days) VALUES('p',randomblob(32),'primary','http','test.invalid',80,randomblob(64),'active','none',7)").execute(&mut *db).await.unwrap();
        let sample = json!({"data":{"seven_day":{"used_percent":78}},"fetched_at":1900000000});
        let credential = uuid::Uuid::now_v7().to_string();
        for i in 0..506 {
            let id = format!("a{i:03}");
            let platform = if i == 502 { "typesafe" } else { "openai" };
            let kind = if i == 503 { "oauth" } else { "apikey" };
            let billing = if i == 501 {
                Value::Null
            } else {
                json!({"ok":true})
            };
            let extra = json!({"upstream_billing_probe":billing,"ollama_cloud_usage_snapshot":sample,"unrelated":9});
            let fields = PrivateFields {
                error_message: String::new(),
                temp_unschedulable_reason: String::new(),
                credentials: json!({"api_key":credential}).as_object().unwrap().clone(),
                notes: Some("retained".into()),
                extra: extra.as_object().cloned(),
            };
            let sealed = crypto::seal(&store.1, &id, &fields).ok().unwrap();
            sqlx::query("INSERT INTO upstream_accounts(id,name,platform,account_type,proxy_id,deleted_at) VALUES(?,?,?,?,?,?)")
                .bind(&id).bind(&id).bind(platform).bind(kind).bind((i!=504).then_some("p"))
                .bind((i==505).then_some("archived")).execute(&mut *db).await.unwrap();
            sqlx::query("INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,auto_pause,quota_projection) VALUES(?,?,randomblob(32),'test',?,1,1,10000,1,'{}')")
                .bind(&id).bind(sealed).bind(i).execute(&mut *db).await.unwrap();
        }
        db.commit().await.unwrap();
        sqlx::query("CREATE TRIGGER fail_second BEFORE INSERT ON account_scheduler_events WHEN (SELECT count(*) FROM account_scheduler_events)=1 BEGIN SELECT RAISE(ABORT,'test'); END").execute(&store.0).await.unwrap();
        let mut batch = store.0.begin().await.unwrap();
        assert!(
            invalidate_proxy_probes(&mut batch, &store.1, "p")
                .await
                .is_err()
        );
        batch.rollback().await.unwrap();
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM upstream_account_data WHERE quota_projection='{}'"
            )
            .fetch_one(&store.0)
            .await
            .unwrap(),
            506
        );
        sqlx::query("DROP TRIGGER fail_second")
            .execute(&store.0)
            .await
            .unwrap();
        let mut batch = store.0.begin().await.unwrap();
        assert!(
            invalidate_proxy_probes(&mut batch, &store.1, "p")
                .await
                .is_ok()
        );
        // Repeated notifications would also occur if a typed null were misread as populated.
        assert!(
            invalidate_proxy_probes(&mut batch, &store.1, "p")
                .await
                .is_ok()
        );
        batch.commit().await.unwrap();
        let events:Vec<String>=sqlx::query_scalar("SELECT payload FROM account_scheduler_events WHERE event_type='account_bulk_changed' ORDER BY id").fetch_all(&store.0).await.unwrap();
        assert_eq!(events.len(), 2);
        let expected: Vec<_> = (0..501).map(|i| format!("a{i:03}")).collect();
        for (event, ids) in events.iter().zip(expected.chunks(500)) {
            assert_eq!(
                serde_json::from_str::<Value>(event).unwrap(),
                json!({"account_ids":ids})
            );
        }
        let (sealed, projection): (Vec<u8>, String) = sqlx::query_as(
            "SELECT envelope,quota_projection FROM upstream_account_data WHERE account_id='a000'",
        )
        .fetch_one(&store.0)
        .await
        .unwrap();
        let fields = crypto::open(&store.1, "a000", &sealed).ok().unwrap();
        assert!(
            fields.credentials["api_key"] == credential
                && fields.notes.as_deref() == Some("retained")
        );
        assert!(json!(fields.extra) == json!({"unrelated":9,"ollama_cloud_usage_snapshot":sample}));
        assert_eq!(
            serde_json::from_str::<Value>(&projection).unwrap()["samples"][0]["pct"],
            json!(78.0)
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM upstream_account_data WHERE quota_projection='{}'"
            )
            .fetch_one(&store.0)
            .await
            .unwrap(),
            5
        );
    }
}
