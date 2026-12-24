#![cfg(feature = "legacy-postgres")]
use super::{api, fixture, json, login};

#[tokio::test]
async fn imported_provider_waits_for_matching_proxy_and_rejects_conflicting_rerun() {
    let (dir, app, db) = fixture().await;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let key = uuid::Uuid::now_v7().to_string();
    let origin = "00000000-0000-4000-8000-000000000012";
    let cfg =
        json!({"enabled":true,"providers":[{"type":"tavily","api_key":key,"proxy_id":origin}]});
    let proxy = json!({"name":"search","protocol":"http","host":"192.0.2.1","port":8123});
    let context = json!({"proxies":{(origin):proxy},"quota":{"tavily":[4,null]}});
    let raw = serde_json::to_vec(&cfg).unwrap();
    let state = serde_json::to_vec(&context).unwrap();
    for _ in 0..2 {
        let mut conn = db.acquire().await.unwrap();
        let audit = store
            .install_web_search_settings(&mut conn, &raw, &state)
            .await
            .unwrap();
        assert_eq!(audit["quota_rows"], 1);
    }
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    let archived_proxy: String = sqlx::query_scalar(
        "SELECT proxy_id FROM web_search_providers WHERE kind='tavily' AND imported_proxy=1",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(archived_proxy, origin);
    let inserted = api(
        &app,
        "POST",
        "admin/accounts/data",
        Some(json!({"data":{"accounts":[],"proxies":[proxy]}})),
        token,
    )
    .await;
    assert_eq!(inserted.0, 200);
    let local: String = sqlx::query_scalar("SELECT id FROM upstream_proxies WHERE name='search'")
        .fetch_one(&db)
        .await
        .unwrap();
    let matched: String = sqlx::query_scalar(
        "SELECT a.id FROM current_upstream_proxies a JOIN web_search_providers p ON a.identity_tag=p.proxy_identity WHERE p.kind='tavily'",
    ).fetch_one(&db).await.unwrap();
    assert_eq!(matched, local);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT used FROM web_search_quota WHERE kind='tavily'")
            .fetch_one(&db)
            .await
            .unwrap(),
        4
    );
    assert!(
        store
            .install_web_search_settings(
                &mut *db.acquire().await.unwrap(),
                &raw,
                br#"{"proxies":{},"quota":{}}"#
            )
            .await
            .is_err()
    );
    sqlx::query("DELETE FROM web_search_quota WHERE kind='tavily'")
        .execute(&db)
        .await
        .unwrap();
    assert!(
        store
            .install_web_search_settings(&mut *db.acquire().await.unwrap(), &raw, &state)
            .await
            .is_err()
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM web_search_quota")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
}
