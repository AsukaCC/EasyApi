use super::*;
use crate::accounts::{
    Import,
    import::{ImportTransaction, fixture_operator},
};

#[tokio::test]
async fn replay_parent_then_restore_its_child_without_copying_credentials() {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open(&directory.path().join("db")).await.unwrap();
    let source = Uuid::now_v7();
    let parent = Uuid::now_v7();
    let child = Uuid::now_v7();
    let child_group = Uuid::now_v7().to_string();
    let who = fixture_operator();
    let mut db = store.0.acquire().await.unwrap();
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('admin','admin@example.test','fixture','admin');
        INSERT INTO auth_sessions(sid,user_id,token_version,refresh_hash,refresh_expires) VALUES('fixture','admin',0,randomblob(32),unixepoch()+300);
        INSERT INTO admin_compliance_receipts(admin_user_id,version,document_zh,document_en,accepted_at_us) VALUES('admin','v2026.06.10','docs/legal/admin-compliance.zh.md','docs/legal/admin-compliance.en.md',1);")
        .execute(&mut *db).await.unwrap();
    for query in [
        "INSERT INTO legacy_account_profit_manifest VALUES(1,?,0,0)",
        "INSERT INTO legacy_account_creation_manifest VALUES(1,?,2)",
        "INSERT INTO legacy_account_group_manifest VALUES(1,?,1)",
    ] {
        sqlx::query(query)
            .bind(source.to_string())
            .execute(&mut *db)
            .await
            .unwrap();
    }
    for (id, parent_id) in [(parent, None), (child, Some(parent.to_string()))] {
        sqlx::query("INSERT INTO legacy_account_creation_times VALUES(?,0)")
            .bind(id.to_string())
            .execute(&mut *db)
            .await
            .unwrap();
        sqlx::query("INSERT INTO legacy_account_kinds(account_id,platform,account_type,parent_account_id) VALUES(?,'openai','oauth',?)")
            .bind(id.to_string())
            .bind(parent_id)
            .execute(&mut *db)
            .await
            .unwrap();
    }
    sqlx::query("INSERT INTO groups(id,name,platform) VALUES(?,'child group','openai')")
        .bind(&child_group)
        .execute(&mut *db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_account_group_memberships(account_id,group_id,priority,created_us) VALUES(?,?,12,0)")
        .bind(child.to_string()).bind(&child_group).execute(&mut *db).await.unwrap();
    sqlx::query("INSERT INTO legacy_account_scheduling VALUES(?,'active',0,NULL)")
        .bind(child.to_string())
        .execute(&mut *db)
        .await
        .unwrap();
    let models = json!({"model_mapping":{"synthetic-model":"mapped-model"}});
    let standby = json!({"name":"standby","protocol":"http","host":"standby.invalid","port":8080});
    let primary = json!({"name":"primary","protocol":"http","host":"primary.invalid","port":8080,
        "fallback_mode":"proxy","backup_proxy_name":"standby"});
    let rows = serde_json::from_value(json!([standby, primary])).unwrap();
    let (outcome, _) = proxies::import_rows(
        &mut db,
        &store.1,
        rows,
        &mut proxies::ImportProbes::for_account_file(),
        true,
    )
    .await
    .ok()
    .expect("seed synthetic proxy routes");
    assert_eq!(outcome.proxy_created, 2);
    let archive = json!({"child":child,"parent":parent,"dimension":"spark","name":"child","notes":"synthetic note",
        "models":models,"extra":{},"concurrency":2,"priority":4,"rate":0.4321,"expires":null,"auto_pause":false,
        "updated_us":1,"proxy":primary,"fallback":null,
        "proxy_policy":{"mode":"proxy","backup":standby,
            "backup_settings":{"status":"active","expires_at":null,"expiry_warn_days":0}}});
    store
        .archive_linked_shadow(&mut db, source, &serde_json::to_vec(&archive).unwrap())
        .await
        .unwrap();
    drop(db);
    let request = |linked, preflight| {
        let mut input: Import = serde_json::from_value(json!({
            "migration_origin":{"source_id":source,"source_account_id":parent,"sha256":"fixture"},
            "data":{"proxies":[],"accounts":[{"name":"parent","platform":"openai","type":"oauth",
            "credentials":{"access_token":parent.to_string()}}]},"restore_linked_shadow":linked}))
        .unwrap();
        input.preflight = preflight;
        input
    };
    let run = |linked, preflight| {
        let input = request(linked, preflight);
        let (store, who) = (&store, &who);
        async move {
            ImportTransaction::begin(store, who, input, Some("fixture"))
                .await
                .unwrap()
                .run(store)
                .await
        }
    };
    assert!(matches!(
        run(true, false).await,
        Err(Error::ProxyFailure(
            _,
            "MIGRATION_SHADOW_SNAPSHOT_REQUIRED",
            _
        ))
    ));
    let accounts: i64 = sqlx::query_scalar("SELECT count(*) FROM upstream_accounts")
        .fetch_one(&store.0)
        .await
        .unwrap();
    assert_eq!(accounts, 0);
    sqlx::query("INSERT INTO legacy_spark_shadow_manifest VALUES(1,?,1)")
        .bind(source.to_string())
        .execute(&store.0)
        .await
        .unwrap();
    // Older candidate copies can have the parent tier but no archived child tier row.
    sqlx::query("INSERT INTO legacy_account_tiers(account_id,subscription_tier) VALUES(?,'team')")
        .bind(parent.to_string())
        .execute(&store.0)
        .await
        .unwrap();
    let (initial, _) = run(false, false).await.ok().unwrap();
    assert!(initial.get("linked_shadow").is_none());
    sqlx::query("UPDATE upstream_proxies SET fallback_mode='direct' WHERE name='primary'")
        .execute(&store.0)
        .await
        .unwrap();
    for preflight in [true, false] {
        assert!(matches!(
            run(true, preflight).await,
            Err(Error::ProxyFailure(_, "MIGRATION_SHADOW_CONFLICT", _))
        ));
    }
    let children: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM upstream_accounts WHERE parent_account_id IS NOT NULL",
    )
    .fetch_one(&store.0)
    .await
    .unwrap();
    assert_eq!(children, 0);
    sqlx::query("UPDATE upstream_proxies SET fallback_mode='proxy' WHERE name='primary'")
        .execute(&store.0)
        .await
        .unwrap();
    sqlx::query("UPDATE upstream_proxies SET expires_at=4102444800 WHERE name='standby'")
        .execute(&store.0)
        .await
        .unwrap();
    assert!(matches!(
        run(true, true).await,
        Err(Error::ProxyFailure(_, "MIGRATION_SHADOW_CONFLICT", _))
    ));
    sqlx::query("UPDATE upstream_proxies SET expires_at=NULL WHERE name='standby'")
        .execute(&store.0)
        .await
        .unwrap();
    let (preview, _) = run(true, true).await.ok().unwrap();
    let mut expected_routes = json!({"current":{"endpoint":true,"fallback_mode":true,"backup_endpoint":true,
        "backup_status":true,"backup_expires_at":true,"backup_expiry_warn_days":true},
        "fallback_origin":{"endpoint":true}});
    assert_eq!(
        preview["linked_shadow"],
        json!({"source_account_id":child,"already_bound":false,"proxy_routes":expected_routes,"group_memberships":{
            "source":1,"destination":1,"missing":0,"additional":0,"priority_changed":0,"created_at_changed":0,"group_state_changed":0
        }})
    );
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM upstream_accounts")
        .fetch_one(&store.0)
        .await
        .unwrap();
    assert_eq!(count, 1);
    let events = || {
        sqlx::query_as::<_, (String, String, String)>(
            "SELECT account_id,event_type,payload FROM account_scheduler_events ORDER BY id",
        )
        .fetch_all(&store.0)
    };
    let mut expected = vec![(
        initial["migration_binding"]["account_id"]
            .as_str()
            .unwrap()
            .to_owned(),
        "account_changed".to_owned(),
        "null".to_owned(),
    )];
    assert_eq!(events().await.unwrap(), expected);
    let (created, replayed) = run(true, false).await.ok().unwrap();
    assert!(!replayed);
    let id = created["linked_shadow"]["account_id"].as_str().unwrap();
    let (envelope, enabled, rate): (Vec<u8>, bool, i64) = sqlx::query_as(
        "SELECT envelope,schedulable,rate_units FROM upstream_account_data WHERE account_id=?",
    )
    .bind(id)
    .fetch_one(&store.0)
    .await
    .unwrap();
    let tier: String = sqlx::query_scalar(
        "SELECT subscription_tier FROM upstream_account_data WHERE account_id=?",
    )
    .bind(id)
    .fetch_one(&store.0)
    .await
    .unwrap();
    assert_eq!(tier, "team");
    assert!(!enabled);
    assert_eq!(rate, 4321);
    let fields = crypto::open(&store.1, id, &envelope).ok().unwrap();
    assert_eq!(json!(fields.credentials), models);
    assert_eq!(fields.notes.as_deref(), Some("synthetic note"));
    sqlx::query("UPDATE upstream_proxies SET expires_at=4102444800 WHERE name='standby'")
        .execute(&store.0)
        .await
        .unwrap();
    expected_routes["current"]["backup_expires_at"] = json!(false);
    let (audit, _) = run(true, true).await.ok().unwrap();
    assert_eq!(audit["linked_shadow"]["already_bound"], true);
    assert_eq!(audit["linked_shadow"]["proxy_routes"], expected_routes);
    let (again, replayed) = run(true, false).await.ok().unwrap();
    assert!(replayed);
    assert_eq!(again["linked_shadow"]["account_id"], id);
    expected.extend([
        (id.to_owned(), "account_changed".into(), "null".into()),
        (
            id.to_owned(),
            "account_groups_changed".into(),
            json!({"group_ids":[child_group]}).to_string(),
        ),
    ]);
    assert_eq!(events().await.unwrap(), expected);
    sqlx::query("UPDATE upstream_accounts SET deleted_at='2025-01-01T00:00:00Z' WHERE id=?")
        .bind(id)
        .execute(&store.0)
        .await
        .unwrap();
    assert!(matches!(
        run(true, false).await,
        Err(Error::ProxyFailure(_, "MIGRATION_SHADOW_CONFLICT", _))
    ));
    sqlx::query("UPDATE upstream_accounts SET deleted_at=NULL WHERE id=?")
        .bind(id)
        .execute(&store.0)
        .await
        .unwrap();
    sqlx::query("UPDATE account_import_origins SET outcome='{}' WHERE account_id=?")
        .bind(id)
        .execute(&store.0)
        .await
        .unwrap();
    assert!(matches!(
        run(true, false).await,
        Err(Error::ProxyFailure(_, "MIGRATION_BINDING_INCONSISTENT", _))
    ));
}
