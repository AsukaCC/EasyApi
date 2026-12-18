use super::*;
use crate::accounts::{Import, import};
use std::sync::Arc;

#[tokio::test]
async fn bound_import_restores_the_source_session_only_for_the_original_identity() {
    let tmp = tempfile::tempdir().unwrap();
    let mut store = Store::open(&tmp.path().join("db")).await.unwrap();
    let source = Uuid::now_v7();
    let account = Uuid::now_v7();
    let key = Uuid::now_v7().to_string();
    let cipher = SessionCipher::from_hex(&hex::encode([7u8; 32]))
        .unwrap()
        .unwrap();
    let sealed = cipher
        .seal(&format!("session={}", Uuid::now_v7()))
        .ok()
        .unwrap();
    let snapshot =
        json!({"status":"ok","data":{"plan":"synthetic"},"last_attempt_at":"2025-03-03T00:00:00Z"});
    let data = json!({"account":account,"platform":"openai","kind":"apikey","proxy":null,
        "credentials":{"base_url":"https://ollama.com","api_key":key},"updated":"2025-03-03T00:00:00.123456Z",
        "values":{SESSION:sealed,AUTO:false,SNAPSHOT:snapshot}});
    let who = import::fixture_operator();
    let mut db = store.0.acquire().await.unwrap();
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('admin','admin@example.test','fixture','admin');
        INSERT INTO auth_sessions(sid,user_id,token_version,refresh_hash,refresh_expires) VALUES('fixture','admin',0,randomblob(32),unixepoch()+300);
        INSERT INTO admin_compliance_receipts(admin_user_id,version,document_zh,document_en,accepted_at_us) VALUES('admin','v2026.06.10','docs/legal/admin-compliance.zh.md','docs/legal/admin-compliance.en.md',1);")
        .execute(&mut *db).await.unwrap();
    sqlx::query("INSERT INTO legacy_account_creation_times VALUES(?,0)")
        .bind(account.to_string())
        .execute(&mut *db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_account_creation_manifest VALUES(1,?,1)")
        .bind(source.to_string())
        .execute(&mut *db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_account_profit_manifest VALUES(1,?,0,0)")
        .bind(source.to_string())
        .execute(&mut *db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_account_scheduling VALUES(?,'inactive',0,NULL)")
        .bind(account.to_string())
        .execute(&mut *db)
        .await
        .unwrap();
    Arc::get_mut(&mut store.1).unwrap().ollama_session = None;
    let frame = serde_json::to_vec(&data).unwrap();
    assert!(
        store
            .archive_ollama_usage(&mut db, source, &frame)
            .await
            .is_err()
    );
    Arc::get_mut(&mut store.1).unwrap().ollama_session = Some(cipher);
    store
        .archive_ollama_usage(&mut db, source, &frame)
        .await
        .unwrap();
    let archive: Vec<u8> = sqlx::query_scalar("SELECT envelope FROM legacy_ollama_usage")
        .fetch_one(&mut *db)
        .await
        .unwrap();
    assert!(
        !archive
            .windows(sealed.len())
            .any(|v| v == sealed.as_bytes())
    );
    assert!(
        read(&mut db, &store.1, Uuid::now_v7(), account)
            .await
            .is_err()
    );
    drop(db);

    let request = |api_key: &str| -> Import {
        serde_json::from_value(json!({"migration_origin":{"source_id":source,"source_account_id":account,"sha256":"fixture"},
            "data":{"accounts":[{"name":"example","platform":"openai","type":"apikey",
                "credentials":{"base_url":"https://ollama.com","api_key":api_key},
                "extra":{SESSION:"invalid",AUTO:true}}],"proxies":[]}})).unwrap()
    };
    assert!(matches!(
        import::ImportTransaction::begin(&store, &who, request(&format!("{key} ")), None)
            .await
            .unwrap()
            .run(&store)
            .await,
        Err(Error::ProxyFailure(_, "MIGRATION_OLLAMA_USAGE_CONFLICT", _))
    ));
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM upstream_accounts")
        .fetch_one(&store.0)
        .await
        .unwrap();
    assert_eq!(count, 0);
    let mut proxy_conflict = request(&key);
    proxy_conflict.data.proxies = serde_json::from_value(json!([{
        "name":"example","protocol":"http","host":"127.0.0.1","port":3128,"proxy_key":"test-route"
    }]))
    .unwrap();
    proxy_conflict.data.accounts[0]["proxy_key"] = json!("test-route");
    assert!(matches!(
        import::ImportTransaction::begin(&store, &who, proxy_conflict, None)
            .await
            .unwrap()
            .run(&store)
            .await,
        Err(Error::ProxyFailure(_, "MIGRATION_OLLAMA_USAGE_CONFLICT", _))
    ));
    let proxies: i64 = sqlx::query_scalar("SELECT count(*) FROM upstream_proxies")
        .fetch_one(&store.0)
        .await
        .unwrap();
    assert_eq!(proxies, 0);
    sqlx::query("INSERT INTO legacy_account_kinds(account_id,platform,account_type,updated_us) VALUES(?,'openai','apikey',0)")
        .bind(account.to_string()).execute(&store.0).await.unwrap();
    assert!(matches!(
        import::ImportTransaction::begin(&store, &who, request(&key), None)
            .await
            .unwrap()
            .run(&store)
            .await,
        Err(Error::ProxyFailure(
            _,
            "MIGRATION_ACCOUNT_TIMESTAMP_CONFLICT",
            _
        ))
    ));
    // A candidate upgraded from 0398 can have the timestamp only in its usage archive.
    sqlx::query("UPDATE legacy_account_kinds SET updated_us=NULL WHERE account_id=?")
        .bind(account.to_string())
        .execute(&store.0)
        .await
        .unwrap();
    let (first, replayed) = import::ImportTransaction::begin(&store, &who, request(&key), None)
        .await
        .unwrap()
        .run(&store)
        .await
        .ok()
        .unwrap();
    assert!(!replayed);
    let id = first["migration_binding"]["account_id"].as_str().unwrap();
    let (saved,updated,status,on):(Vec<u8>,String,String,bool)=sqlx::query_as("SELECT envelope,updated_at,status,schedulable FROM upstream_account_data WHERE account_id=?").bind(id).fetch_one(&store.0).await.unwrap();
    assert_eq!(updated, "2025-03-03T00:00:00.123456Z");
    assert_eq!(status, "inactive");
    assert!(!on);
    let fields = crypto::open(&store.1, id, &saved).ok().unwrap();
    assert!(Managed::load(&fields).values == *data["values"].as_object().unwrap());
    let (replay, replayed) =
        import::ImportTransaction::begin(&store, &who, request(&key), Some("replay"))
            .await
            .unwrap()
            .run(&store)
            .await
            .ok()
            .unwrap();
    assert!(replayed);
    assert_eq!(first, replay);

    let mut db = store.0.acquire().await.unwrap();
    sqlx::query("UPDATE upstream_account_data SET envelope=? WHERE account_id=?")
        .bind(
            crypto::seal(
                &store.1,
                id,
                &PrivateFields {
                    extra: None,
                    ..fields
                },
            )
            .ok()
            .unwrap(),
        )
        .bind(id)
        .execute(&mut *db)
        .await
        .unwrap();
    let tag = group(
        &store.1,
        "openai",
        "apikey",
        data["credentials"].as_object().unwrap(),
    );
    assert!(matches!(
        check_siblings(&mut db, &store.1, source, &tag).await,
        Err(Error::ProxyFailure(_, "MIGRATION_OLLAMA_USAGE_CONFLICT", _))
    ));
}
