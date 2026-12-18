use super::{Body, Request, ServiceExt, api, fixture, json, login};
const BASE: &str = "admin/settings/web-search-emulation";

#[tokio::test]
async fn provider_settings_preserve_keys_order_and_quota_across_edits() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let token = admin["access_token"].as_str();
    let secret = uuid::Uuid::now_v7().to_string();
    assert_eq!(
        api(&app, "GET", BASE, None, user["access_token"].as_str())
            .await
            .0,
        403
    );
    assert_eq!(
        api(&app, "GET", BASE, None, token).await.1["data"],
        json!({"enabled":false,"providers":[]})
    );
    let write = async |cfg| api(&app, "PUT", BASE, Some(cfg), token).await;
    assert_eq!(
        write(json!({"enabled":true,"providers":[{"type":"brave"}]}))
            .await
            .1["reason"],
        "MISSING_API_KEY"
    );
    let first=write(json!({"enabled":true,"providers":[{"type":"brave","api_key":secret,"quota_limit":2,"proxy_id":null}, {"type":"tavily","api_key":secret,"expires_at":1}]})).await;
    assert_eq!(first.0, 200);
    assert_eq!(first.1["data"]["providers"][0]["api_key_configured"], true);
    assert_eq!(
        api(&app, "GET", "admin/settings", None, token).await.1["data"]["web_search_emulation_enabled"],
        true
    );
    sqlx::query("INSERT INTO web_search_quota VALUES('brave',2,NULL)")
        .execute(&db)
        .await
        .unwrap();
    let saved=write(json!({"enabled":true,"providers":[{"type":"tavily","expires_at":1},{"type":"brave","api_key":"","expires_at":1,"quota_used":99}]})).await;
    assert_eq!(saved.0, 200);
    let p = &saved.1["data"]["providers"][1];
    assert!(p["api_key"].as_str() == Some(secret.as_str()));
    assert_eq!(p["quota_used"], 2);
    assert_eq!(
        write(json!({"providers":[{"type":"brave"},{"type":"brave"}]}))
            .await
            .1["reason"],
        "INVALID_WEB_SEARCH_CONFIG"
    );
    assert_eq!(
        api(
            &app,
            "POST",
            &format!("{BASE}/test"),
            Some(json!({})),
            token
        )
        .await
        .0,
        400
    );
    let result = api(&app, "GET", BASE, None, token).await.1;
    assert_eq!(result["data"]["providers"][1]["quota_used"], 2);
    assert_eq!(
        api(
            &app,
            "POST",
            &format!("{BASE}/reset-usage"),
            Some(json!({"provider_type":"brave"})),
            token
        )
        .await
        .0,
        200
    );
    assert!(
        api(&app, "GET", BASE, None, token).await.1["data"]["providers"][1]
            .get("quota_used")
            .is_none()
    );
    let req = Request::get(format!("/api/v1/{BASE}"))
        .header("authorization", format!("Bearer {}", token.unwrap()))
        .body(Body::empty())
        .unwrap();
    let response = app.oneshot(req).await.unwrap();
    assert_eq!(response.status(), 200);
    assert!(
        response.headers()["cache-control"]
            .to_str()
            .unwrap()
            .split(',')
            .any(|v| v.trim() == "no-store")
    );
    let envelopes: Vec<Vec<u8>> =
        sqlx::query_scalar("SELECT key_envelope FROM web_search_providers")
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(envelopes.len(), 2);
    assert!(
        envelopes
            .iter()
            .all(|v| !v.windows(secret.len()).any(|s| s == secret.as_bytes()))
    );
}

#[cfg(feature = "legacy-postgres")]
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
    assert_eq!(
        api(&app, "GET", BASE, None, token).await.1["data"]["providers"][0]["proxy_id"],
        origin
    );
    assert_eq!(
        api(
            &app,
            "POST",
            &format!("{BASE}/test"),
            Some(json!({"query":"fixture"})),
            token
        )
        .await
        .0,
        400
    );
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
    let current = api(&app, "GET", BASE, None, token).await.1;
    assert_eq!(current["data"]["providers"][0]["proxy_id"], local);
    assert_eq!(current["data"]["providers"][0]["quota_used"], 4);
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
