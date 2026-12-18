use super::*;

#[tokio::test]
async fn dingtalk_settings_drive_authorization_and_internal_sync() {
    let (_dir, app, db) = fixture().await;
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let admin = login(&app, "a").await;
    let save = |v| {
        api(
            &app,
            "PUT",
            "admin/settings",
            Some(v),
            admin["access_token"].as_str(),
        )
    };
    let start = || {
        app.clone().oneshot(
            Request::builder()
                .uri("/api/v1/auth/oauth/dingtalk/start")
                .body(Body::empty())
                .unwrap(),
        )
    };
    let disabled = start().await.unwrap();
    assert_eq!(disabled.status(), 302);
    assert_eq!(
        disabled.headers()["location"],
        "/auth/dingtalk/callback#error=dingtalk_not_enabled"
    );
    let (status,saved)=save(json!({"dingtalk_connect_enabled":true,"dingtalk_connect_client_id":"example",
        "dingtalk_connect_client_secret":"synthetic-secret","dingtalk_connect_redirect_url":"https://panel.example.test/api/v1/auth/oauth/dingtalk/callback",
        "dingtalk_connect_corp_restriction_policy":"internal_only","dingtalk_connect_sync_dept":true,
        "dingtalk_connect_bypass_registration":true})).await;
    assert_eq!(status, 200);
    assert!(
        saved["data"]
            .get("dingtalk_connect_client_secret")
            .is_none()
    );
    assert_eq!(
        saved["data"]["dingtalk_connect_client_secret_configured"],
        true
    );
    let public = api(&app, "GET", "settings/public", None, None).await.1;
    assert_eq!(public["data"]["dingtalk_oauth_enabled"], true);
    assert!(public["data"].get("dingtalk_connect_client_id").is_none());
    let value: String = sqlx::query_scalar(
        "SELECT name FROM user_attribute_definitions WHERE key='dingtalk_department'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(value, "钉钉部门");
    let response = start().await.unwrap();
    assert_eq!(response.status(), 302);
    let url = reqwest::Url::parse(response.headers()["location"].to_str().unwrap()).unwrap();
    let query: std::collections::HashMap<_, _> = url.query_pairs().collect();
    assert_eq!(query["prompt"], "consent");
    assert_eq!(query["client_id"], "example");
    assert!(!query["state"].is_empty());
    let (status, post) = api(
        &app,
        "POST",
        "auth/oauth/dingtalk/start",
        Some(json!({})),
        None,
    )
    .await;
    assert_eq!(status, 200);
    assert!(
        post["data"]["authorize_url"]
            .as_str()
            .unwrap()
            .contains("response_type=code")
    );
    assert_eq!(
        api(&app, "GET", "auth/oauth/dingtalk/bind/start", None, None)
            .await
            .0,
        401
    );
    let (_,updated)=save(json!({"dingtalk_connect_client_secret":"","dingtalk_connect_corp_restriction_policy":"whitelist"})).await;
    assert_eq!(
        updated["data"]["dingtalk_connect_corp_restriction_policy"],
        "none"
    );
    assert_eq!(
        updated["data"]["dingtalk_connect_client_secret_configured"],
        true
    );
    let (_, again) =
        save(json!({"dingtalk_connect_corp_restriction_policy":"internal_only"})).await;
    assert_eq!(again["data"]["dingtalk_connect_bypass_registration"], false);
    assert_eq!(again["data"]["dingtalk_connect_sync_dept"], false);
}

#[tokio::test]
async fn deleting_imported_dingtalk_binding_removes_ownership_and_revokes_the_session() {
    let (dir, app, db) = fixture().await;
    let session = login_only(&app, "b").await;
    let jwt = session["access_token"].as_str();
    let profile = || api(&app, "GET", "user/profile", None, jwt);
    let (_, empty) = profile().await;
    assert_eq!(empty["data"]["identities"]["dingtalk"]["can_bind"], true);
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let mut tx = db.begin().await.unwrap();
    for owner in ["a", "b"] {
        sqlx::query("INSERT INTO profile_identity_sources(identity_id,user_id,provider,provider_key,sort_time_us,display_name_hash,avatar_url_hash)
            VALUES(?,?,'dingtalk','dingtalk',1,zeroblob(32),zeroblob(32))")
            .bind(owner).bind(owner).execute(&mut *tx).await.unwrap();
        let record = json!({"id":owner,"user_id":owner,"provider_type":"dingtalk","provider_key":"dingtalk","provider_subject":format!("test-union-{owner}"),"metadata":{"nickname":"Fixture Staff"}});
        store
            .project_legacy_dingtalk_identity(&mut tx, &serde_json::to_vec(&record).unwrap())
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    let (_, bound) = profile().await;
    assert_eq!(
        bound["data"]["identities"]["dingtalk"]["display_name"],
        "Fixture Staff"
    );
    assert_eq!(
        bound["data"]["identities"]["dingtalk"]["subject_hint"],
        "tes***n-b"
    );
    assert_eq!(bound["data"]["dingtalk_bound"], true);
    let remove = || api(&app, "DELETE", "user/account-bindings/dingtalk", None, jwt);
    sqlx::query(
        "UPDATE users SET email='b@dingtalk-connect.invalid',signup_source='dingtalk' WHERE id='b'",
    )
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(remove().await.0, 401);
    let changed = login_with_address(&app, "b", "b@dingtalk-connect.invalid").await;
    assert_eq!(
        api(
            &app,
            "DELETE",
            "user/account-bindings/dingtalk",
            None,
            changed["access_token"].as_str()
        )
        .await
        .0,
        409
    );
    sqlx::query("UPDATE users SET email='b@example.test',signup_source='email' WHERE id='b'")
        .execute(&db)
        .await
        .unwrap();
    let restored = login_only(&app, "b").await;
    let jwt = restored["access_token"].as_str();
    let (status, unbound) = api(&app, "DELETE", "user/account-bindings/dingtalk", None, jwt).await;
    assert_eq!(status, 200);
    assert_eq!(unbound["data"]["dingtalk_bound"], false);
    assert_eq!(api(&app, "GET", "user/profile", None, jwt).await.0, 401);
    let remaining: Vec<String> = sqlx::query_scalar(
        "SELECT identity_id FROM dingtalk_oauth_identities ORDER BY identity_id",
    )
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(remaining, ["a"]);
}
