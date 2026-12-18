use super::*;

#[tokio::test]
async fn password_login_checks_captcha_before_creating_a_session() {
    let (_dir, app, db) = fixture().await;
    let login = || {
        request(
            &app,
            "login",
            Some(json!({"email":"b@example.test","password":"test-password-only"})),
            None,
        )
    };
    sqlx::query("INSERT OR REPLACE INTO captcha_public_settings(name,value) VALUES('turnstile_enabled','true')").execute(&db).await.unwrap();
    let (status, body) = login().await;
    assert_eq!(status, 503);
    assert_eq!(body["reason"], "TURNSTILE_NOT_CONFIGURED");
    sqlx::query("INSERT OR REPLACE INTO captcha_public_settings(name,value) VALUES('tencent_captcha_enabled','true')").execute(&db).await.unwrap();
    let (status, body) = login().await;
    assert_eq!(status, 503);
    assert_eq!(body["reason"], "CAPTCHA_PROVIDER_CONFLICT");
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM auth_sessions")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    sqlx::query("UPDATE captcha_public_settings SET value='false' WHERE name IN ('turnstile_enabled','tencent_captcha_enabled')").execute(&db).await.unwrap();
    assert_eq!(login().await.0, 200);
}

#[tokio::test]
async fn captcha_settings_require_one_complete_provider_and_keep_existing_secrets() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let path = "admin/settings";
    let key = uuid::Uuid::now_v7().to_string();
    let input = json!({"tencent_captcha_enabled":true,"tencent_captcha_app_id":" 123 ",
        "tencent_captcha_app_secret_key":key,"tencent_captcha_cloud_secret_id":key,
        "tencent_captcha_cloud_secret_key":key,"tencent_captcha_region":"intl"});
    assert_eq!(
        api(
            &app,
            "PUT",
            path,
            Some(input.clone()),
            user["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    let (status, response) = api(&app, "PUT", path, Some(input), jwt).await;
    assert_eq!(status, 200);
    assert_eq!(
        response["data"]["tencent_captcha_cloud_secret_key_configured"],
        true
    );
    assert!(!response.to_string().contains(&key));
    let (status, response) = api(
        &app,
        "PUT",
        path,
        Some(json!({"tencent_captcha_app_secret_key":" ", "tencent_captcha_region":"unknown"})),
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(response["data"]["tencent_captcha_region"], "cn");
    assert_eq!(
        response["data"]["tencent_captcha_app_secret_key_configured"],
        true
    );
    for bad in [
        json!({"turnstile_enabled":true}),
        json!({"tencent_captcha_app_id":"0"}),
        json!({"tencent_captcha_enabled":false,"aliyun_captcha_enabled":true}),
    ] {
        assert_eq!(api(&app, "PUT", path, Some(bad), jwt).await.0, 400);
    }
    let public = api(&app, "GET", "settings/public", None, None).await.1;
    assert_eq!(public["data"]["tencent_captcha_app_id"], "123");
    assert_eq!(public["data"]["tencent_captcha_enabled"], true);
    assert!(!public.to_string().contains(&key));
    let audit: Vec<String> = sqlx::query_scalar("SELECT changed_fields FROM settings_changes")
        .fetch_all(&db)
        .await
        .unwrap();
    assert!(audit.iter().all(|row| !row.contains(&key)));
}
