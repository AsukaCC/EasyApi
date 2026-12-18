use super::*;
use crate::accounts::dto::PrivateFields;
use serde_json::{Value, json};

async fn proxy(
    store: &Store,
    id: &str,
    status: &str,
    expiry: Option<i64>,
    mode: &str,
    backup: Option<&str>,
) {
    sqlx::query("INSERT INTO upstream_proxies(id,identity_tag,name,protocol,host,port,auth_sealed,status,expires_at,fallback_mode,backup_proxy_id,expiry_warn_days)
        VALUES(?,randomblob(32),?,'http','local.invalid',80,randomblob(64),?,?,?,?,7)")
        .bind(id).bind(id).bind(status).bind(expiry).bind(mode).bind(backup).execute(&store.0).await.unwrap();
}

async fn account(store: &Store, id: &str, proxy: &str, kind: &str, extra: Option<Value>) {
    sqlx::query("INSERT INTO upstream_accounts(id,name,platform,account_type,proxy_id) VALUES(?,?,'openai',?,?)")
        .bind(id).bind(id).bind(kind).bind(proxy).execute(&store.0).await.unwrap();
    if let Some(extra) = extra {
        let fields = PrivateFields {
            error_message: String::new(),
            temp_unschedulable_reason: String::new(),
            credentials: json!({"api_key":uuid::Uuid::now_v7()})
                .as_object()
                .unwrap()
                .clone(),
            extra: extra.as_object().cloned(),
            notes: Some("retained".into()),
        };
        let sealed = crypto::seal(&store.1, id, &fields).ok().unwrap();
        sqlx::query("INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,auto_pause) VALUES(?,?,randomblob(32),?,0,1,1,3000,1)")
            .bind(id).bind(sealed).bind(id).execute(&store.0).await.unwrap();
    }
}

async fn fields(store: &Store, id: &str) -> PrivateFields {
    let sealed: Vec<u8> =
        sqlx::query_scalar("SELECT envelope FROM upstream_account_data WHERE account_id=?")
            .bind(id)
            .fetch_one(&store.0)
            .await
            .unwrap();
    crypto::open(&store.1, id, &sealed).ok().unwrap()
}

async fn binding(store: &Store, id: &str) -> (Option<String>, Option<String>) {
    sqlx::query_as("SELECT proxy_id,proxy_fallback_origin_id FROM upstream_accounts WHERE id=?")
        .bind(id)
        .fetch_one(&store.0)
        .await
        .unwrap()
}

#[tokio::test]
async fn resolves_chains_at_the_deadline_and_rechecks_snapshots_and_live_targets() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("state")).await.unwrap();
    proxy(&store, "last", "active", Some(101), "none", None).await;
    proxy(&store, "middle", "inactive", None, "proxy", Some("last")).await;
    proxy(
        &store,
        "start",
        "active",
        Some(100),
        "proxy",
        Some("middle"),
    )
    .await;
    account(&store, "a", "start", "apikey", None).await;
    let before = Candidate {
        id: "start".into(),
        expires_at: 100,
        fallback_mode: "proxy".into(),
        backup_proxy_id: Some("middle".into()),
    };
    for edit in [
        "expires_at=101",
        "fallback_mode='direct'",
        "status='inactive'",
        "backup_proxy_id='last'",
        "deleted_at='archived'",
    ] {
        sqlx::query(&format!(
            "UPDATE upstream_proxies SET {edit} WHERE id='start'"
        ))
        .execute(&store.0)
        .await
        .unwrap();
        assert!(sweep_one(&store, &before, 100).await.is_ok());
        assert_eq!(binding(&store, "a").await, (Some("start".into()), None));
        sqlx::query("UPDATE upstream_proxies SET expires_at=100,fallback_mode='proxy',status='active',backup_proxy_id='middle',deleted_at=NULL WHERE id='start'")
            .execute(&store.0).await.unwrap();
    }
    for (edit, expected) in [
        (
            "expires_at=100,fallback_mode='proxy',backup_proxy_id='start'",
            None,
        ),
        ("deleted_at='gone'", None),
        ("deleted_at=NULL,fallback_mode='direct'", Some(None)),
        ("status='active',expires_at=101", Some(Some("last"))),
    ] {
        sqlx::query(&format!(
            "UPDATE upstream_proxies SET {edit} WHERE id='last'"
        ))
        .execute(&store.0)
        .await
        .unwrap();
        let mut db = store.0.acquire().await.unwrap();
        let target = resolve(&mut db, &before, 100).await.ok().unwrap();
        let actual = match target {
            Target::Keep => None,
            Target::Reassign(id) => Some(id),
        };
        assert_eq!(actual.as_ref().map(|id| id.as_deref()), expected);
    }
    assert!(sweep_one(&store, &before, 100).await.is_ok());
    assert_eq!(
        binding(&store, "a").await,
        (Some("last".into()), Some("start".into()))
    );
}

#[tokio::test]
async fn moves_only_live_accounts_and_invalidates_the_correct_encrypted_fields() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("state")).await.unwrap();
    proxy(&store, "direct", "active", Some(1), "direct", None).await;
    proxy(&store, "kept", "active", Some(1), "unknown", None).await;
    let ollama = json!({"data":{"seven_day":{"used_percent":47}},"fetched_at":1900000000});
    let extra =
        json!({"upstream_billing_probe":null,"ollama_cloud_usage_snapshot":ollama,"other":7});
    for (id, source, kind) in [
        ("a", "direct", "apikey"),
        ("b", "direct", "oauth"),
        ("c", "kept", "apikey"),
        ("d", "direct", "apikey"),
        ("e", "kept", "apikey"),
    ] {
        let mut saved = extra.clone();
        if id == "c" {
            saved["upstream_billing_probe"] = json!({"ok":true});
        }
        account(&store, id, source, kind, Some(saved)).await;
    }
    account(&store, "placeholder", "kept", "apikey", None).await;
    sqlx::query("UPDATE upstream_accounts SET deleted_at='archived' WHERE id='d'")
        .execute(&store.0)
        .await
        .unwrap();
    let before = fields(&store, "a").await;
    let (first, second) = tokio::join!(expire_proxies(&store), expire_proxies(&store));
    assert!(first.is_ok() && second.is_ok());
    let after = fields(&store, "a").await;
    assert!(after.credentials == before.credentials && after.notes == before.notes);
    assert_eq!(
        json!(after.extra),
        json!({"ollama_cloud_usage_snapshot":ollama,"other":7})
    );
    assert_eq!(json!(fields(&store, "b").await.extra), extra);
    assert_eq!(
        json!(fields(&store, "c").await.extra),
        json!({"ollama_cloud_usage_snapshot":ollama,"other":7})
    );
    // Archived usage alone must neither invalidate a probe nor enqueue a change.
    assert_eq!(json!(fields(&store, "e").await.extra), extra);
    assert_eq!(json!(fields(&store, "d").await.extra), extra);
    assert_eq!(binding(&store, "d").await, (Some("direct".into()), None));
    let events: Vec<String> =
        sqlx::query_scalar("SELECT payload FROM account_scheduler_events ORDER BY payload")
            .fetch_all(&store.0)
            .await
            .unwrap();
    assert_eq!(
        events,
        vec![r#"{"account_ids":["a","b"]}"#, r#"{"account_ids":["c"]}"#]
    );
    let sample:f64=sqlx::query_scalar("SELECT json_extract(quota_projection,'$.samples[0].pct') FROM upstream_account_data WHERE account_id='a'").fetch_one(&store.0).await.unwrap();
    assert_eq!(sample, 47.0);
    let explain = format!("EXPLAIN QUERY PLAN {DUE_PROXIES}");
    let plan: Vec<(i64, i64, i64, String)> = sqlx::query_as(&explain)
        .bind(1)
        .fetch_all(&store.0)
        .await
        .unwrap();
    assert!(
        plan.iter()
            .any(|row| row.3.contains("active_proxy_expiry") && row.3.contains("expires_at"))
    );
    assert!(!plan.iter().any(|row| row.3.contains("TEMP B-TREE")));
    let lock = store.0.begin_with("BEGIN IMMEDIATE").await.unwrap();
    // An idle sweep never waits on an unrelated writer.
    assert!(
        tokio::time::timeout(
            std::time::Duration::from_millis(500),
            expire_proxies(&store)
        )
        .await
        .unwrap()
        .is_ok()
    );
    lock.rollback().await.unwrap();
}

#[tokio::test]
async fn corrupt_envelope_rolls_back_one_proxy_and_recovery_publishes_committed_ids() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("state")).await.unwrap();
    proxy(&store, "p", "active", Some(1), "direct", None).await;
    proxy(&store, "q", "active", Some(2), "direct", None).await;
    account(&store, "a", "p", "apikey", None).await;
    account(&store, "b", "p", "apikey", Some(json!({}))).await;
    account(&store, "c", "q", "oauth", None).await;
    let good: Vec<u8> =
        sqlx::query_scalar("SELECT envelope FROM upstream_account_data WHERE account_id='b'")
            .fetch_one(&store.0)
            .await
            .unwrap();
    sqlx::query("UPDATE upstream_account_data SET envelope=randomblob(64) WHERE account_id='b'")
        .execute(&store.0)
        .await
        .unwrap();
    assert!(expire_proxies(&store).await.is_err());
    assert_eq!(binding(&store, "a").await, (Some("p".into()), None));
    assert_eq!(binding(&store, "c").await, (None, Some("q".into())));
    let states: Vec<String> = sqlx::query_scalar("SELECT status FROM upstream_proxies ORDER BY id")
        .fetch_all(&store.0)
        .await
        .unwrap();
    assert_eq!(states, ["active", "expired"]);
    sqlx::query("UPDATE upstream_account_data SET envelope=? WHERE account_id='b'")
        .bind(good)
        .execute(&store.0)
        .await
        .unwrap();
    assert!(expire_proxies(&store).await.is_ok());
    let events: Vec<String> =
        sqlx::query_scalar("SELECT payload FROM account_scheduler_events ORDER BY id")
            .fetch_all(&store.0)
            .await
            .unwrap();
    assert_eq!(
        events,
        [r#"{"account_ids":["c"]}"#, r#"{"account_ids":["a","b"]}"#]
    );
}

#[test]
fn unchanged_api_key_identity_and_spark_settings_follow_distinct_revert_rules() {
    let extra = json!({"upstream_billing_probe":{"ok":true},"upstream_billing_probe_enabled":true,
        "ollama_cloud_usage_snapshot":{"fetched_at":1},"opencode_go_usage_auto_refresh":true,
        "upstream_model_catalog":{"names":["m"]},"upstream_model_metadata":null,"keep":false});
    let fields = extra.as_object().unwrap();
    let mut unchanged = fields.clone();
    assert!(!ProbeUpdate::for_account(false).apply(&mut unchanged));
    assert_eq!(unchanged, *fields);
    let mut changed = fields.clone();
    assert!(ProbeUpdate::for_account(true).apply(&mut changed));
    let mut expected = fields.clone();
    expected.remove("upstream_billing_probe");
    assert_eq!(changed, expected);
    for same_proxy in [true, false] {
        let mut shadow = fields.clone();
        assert!(ProbeUpdate::SparkShadow { same_proxy }.apply(&mut shadow));
        assert_eq!(shadow.contains_key("upstream_billing_probe"), same_proxy);
        shadow.remove("upstream_billing_probe");
        assert_eq!(
            json!(shadow),
            json!({"upstream_model_catalog":{"names":["m"]},"keep":false,
                "ollama_cloud_usage_snapshot":{"fetched_at":1},"opencode_go_usage_auto_refresh":true})
        );
    }
}

#[tokio::test]
async fn pending_notification_failure_does_not_hold_up_new_expiries() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("state")).await.unwrap();
    proxy(&store, "first", "active", Some(1), "direct", None).await;
    proxy(&store, "second", "active", None, "direct", None).await;
    account(&store, "b", "first", "oauth", None).await;
    account(&store, "a", "second", "apikey", None).await;
    sqlx::query("CREATE TRIGGER reject_bulk BEFORE INSERT ON account_scheduler_events BEGIN SELECT RAISE(ABORT,'fixture'); END")
        .execute(&store.0).await.unwrap();
    assert!(expire_proxies(&store).await.is_err());
    sqlx::query("UPDATE upstream_proxies SET expires_at=1 WHERE id='second'")
        .execute(&store.0)
        .await
        .unwrap();
    assert!(expire_proxies(&store).await.is_err());
    assert_eq!(binding(&store, "a").await, (None, Some("second".into())));
    sqlx::query("DROP TRIGGER reject_bulk")
        .execute(&store.0)
        .await
        .unwrap();
    expire_proxies(&store).await.unwrap();
    let events: Vec<String> = sqlx::query_scalar("SELECT payload FROM account_scheduler_events")
        .fetch_all(&store.0)
        .await
        .unwrap();
    assert_eq!(events, [r#"{"account_ids":["a","b"]}"#]);
}
