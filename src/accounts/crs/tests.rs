use super::*;
use axum::{
    Json, Router,
    http::{HeaderMap, Uri},
    routing::{get, post},
};
use std::sync::Arc;

#[tokio::test]
async fn preview_projects_the_four_export_lists_without_disclosing_private_fields() {
    let source = Router::new()
        .route("/mounted/web/auth/login", post(|Json(login): Json<Value>| async move {
            assert_eq!(login, json!({"username":"fixture","password":"fixture-password"}));
            Json(json!({"success":true,"token":"fixture-session"}))
        }))
        .route("/mounted/admin/sync/export-accounts", get(|headers: HeaderMap, uri: Uri| async move {
            assert_eq!(uri.query(), Some("include_secrets=true"));
            assert_eq!(headers["authorization"], "Bearer fixture-session");
            Json(json!({"success":true,"data":{
                "claudeAccounts":[{"id":"one","kind":"claude","name":" One ","authType":" setup-token ","credentials":{"access_token":"fixture-access"}}],
                "claudeConsoleAccounts":[{"id":"two","kind":"console","name":null}],
                "openaiOAuthAccounts":[{"id":"three","kind":"oauth","proxy":{"password":"fixture-proxy"}}],
                "openaiResponsesAccounts":[{"id":"four","kind":"responses","name":"Four"}]
            }}))
        }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, source).await.unwrap() });
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("app.sqlite")).await.unwrap();
    Arc::get_mut(&mut store.8).unwrap().url_allowlist = serde_yaml_ng::from_str(
        "crs_hosts: ['127.0.0.1']\nallow_private_hosts: true\nallow_insecure_http: true",
    )
    .unwrap();
    let lists = remote::preview(
        &store,
        remote::Input {
            base_url: format!("http://{addr}/mounted/"),
            username: "fixture".into(),
            password: "fixture-password".into(),
        },
    )
    .await
    .ok()
    .unwrap();
    // Local row IDs differ from CRS IDs. Deleted accounts and Spark shadows must not match.
    for (source, parent, deleted) in [
        ("one", None, false),
        ("three", None, false),
        ("two", None, true),
        ("four", Some("local-three"), false),
    ] {
        let id = format!("local-{source}");
        let fields: crate::accounts::dto::PrivateFields = serde_json::from_value(json!({
            "credentials":{}, "extra":{"crs_account_id":source}
        }))
        .unwrap();
        sqlx::query("INSERT INTO upstream_accounts(id,name,platform,account_type,parent_account_id,deleted_at,quota_dimension) VALUES(?1,?1,'openai','oauth',?2,?3,CASE WHEN ?2 IS NULL THEN 'global' ELSE 'spark' END)")
            .bind(&id).bind(parent).bind(deleted.then_some("2025-01-01")).execute(&store.0).await.unwrap();
        let sealed = crypto::seal(&store.1, &id, &fields).ok().unwrap();
        sqlx::query("INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,auto_pause) VALUES(?1,?2,randomblob(32),?1,0,1,1,10000,1)")
            .bind(&id).bind(sealed).execute(&store.0).await.unwrap();
    }
    let mut db = store.0.acquire().await.unwrap();
    let ids = existing_ids(&store, &mut db).await.ok().unwrap();
    let data = lists.classify(&ids);
    assert_eq!(
        data,
        json!({
            "new_accounts":[{"crs_account_id":"four","kind":"responses","name":"Four","platform":"openai","type":"apikey"}],
            "existing_accounts":[{"crs_account_id":"three","kind":"oauth","name":"CRS three","platform":"openai","type":"oauth"}]
        })
    );
    server.abort();
}

#[tokio::test]
async fn confirmation_rolls_back_invalid_rows_and_reuses_only_unambiguous_accounts() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("app.sqlite")).await.unwrap();
    let fixture = json!({
        "claudeConsoleAccounts":[{"id":"existing","name":"Shared","kind":"console","isActive":true,
            "credentials":{"api_key":"fixture-console"},"maxConcurrentTasks":7}],
        "openaiResponsesAccounts":[{"id":"new","name":"Shared","kind":"responses","credentials":{"api_key":"fixture-key"},
            "extra":{"anti_degradation":false,"anti_degrade":{"prev":{"concurrency":99}}},
            "proxy":{"protocol":"socks","host":"fixture.invalid","port":1000}},
            {"id":"invalid","credentials":{"api_key":"fixture-invalid"},"extra":{"openai_long_context_billing_enabled":"invalid"},
             "proxy":{"protocol":"http","host":"rollback.invalid","port":1000}},
            {"id":"duplicate","credentials":{"api_key":"fixture-first"}},{"id":"duplicate","credentials":{"api_key":"fixture-second"}}]
    });
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await.unwrap();
    let selected = ["existing".to_owned()].into_iter().collect();
    let (first, _) = sync::apply(
        &store,
        &mut tx,
        serde_json::from_value(fixture.clone()).unwrap(),
        Some(&selected),
        true,
    )
    .await
    .ok()
    .unwrap();
    assert_eq!(
        (
            first["created"].as_u64(),
            first["skipped"].as_u64(),
            first["failed"].as_u64()
        ),
        (Some(0), Some(3), Some(2))
    );
    let (second, _) = sync::apply(
        &store,
        &mut tx,
        serde_json::from_value(fixture.clone()).unwrap(),
        None,
        true,
    )
    .await
    .ok()
    .unwrap();
    assert_eq!(
        second,
        json!({"created":1,"updated":0,"failed":3,"skipped":1,"items":[
        {"crs_account_id":"existing","name":"Shared","kind":"console","action":"skipped","error":"unsupported account platform"},
        {"crs_account_id":"new","name":"Shared","kind":"responses","action":"created"},
        {"crs_account_id":"invalid","name":"","kind":"","action":"failed","error":"openai_long_context_billing_enabled must be a boolean"},
        {"crs_account_id":"duplicate","name":"","kind":"","action":"failed","error":"missing or ambiguous CRS account ID"},
        {"crs_account_id":"duplicate","name":"","kind":"","action":"failed","error":"missing or ambiguous CRS account ID"}]})
    );
    let response_id: String =
        sqlx::query_scalar("SELECT id FROM upstream_accounts WHERE platform='openai'")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    let read_fields = async |db: &mut sqlx::SqliteConnection| {
        let blob: Vec<u8> =
            sqlx::query_scalar("SELECT envelope FROM upstream_account_data WHERE account_id=?")
                .bind(&response_id)
                .fetch_one(db)
                .await
                .unwrap();
        crate::accounts::crypto::open(&store.1, &response_id, &blob)
            .ok()
            .expect("read synthetic CRS account")
            .extra
            .unwrap()
    };
    let before = read_fields(&mut tx).await;
    assert_eq!(before["protection_scope"], "generic_v1");
    assert_eq!(before["anti_degrade"]["prev"]["concurrency"], 3);
    let (third, _) = sync::apply(
        &store,
        &mut tx,
        serde_json::from_value(fixture).unwrap(),
        Some(&Default::default()),
        false,
    )
    .await
    .ok()
    .unwrap();
    assert_eq!(third["updated"], 1);
    let after = read_fields(&mut tx).await;
    assert_eq!(after["anti_degradation"], true);
    assert_eq!(after["anti_degrade"], before["anti_degrade"]);
    let accounts: i64 = sqlx::query_scalar("SELECT count(*) FROM upstream_accounts")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let proxies: Vec<(String, String)> =
        sqlx::query_as("SELECT protocol,host FROM upstream_proxies")
            .fetch_all(&mut *tx)
            .await
            .unwrap();
    assert_eq!(accounts, 1);
    assert_eq!(proxies, vec![("socks5".into(), "fixture.invalid".into())]);
    let bound: i64 =
        sqlx::query_scalar("SELECT count(*) FROM upstream_accounts WHERE proxy_id IS NOT NULL")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(bound, 1);
    tx.rollback().await.unwrap();
}
