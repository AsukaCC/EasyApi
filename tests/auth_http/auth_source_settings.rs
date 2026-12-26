use super::*;

#[tokio::test]
async fn auth_source_admin_update_replaces_quota_and_rejects_retired_settings() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let path = "admin/settings";
    let quotas = "auth_source_default_google_platform_quotas";
    let balance = "auth_source_default_google_balance";
    sqlx::query("INSERT INTO auth_source_default_settings(name,value) VALUES(?,?)")
        .bind(quotas)
        .bind(r#"{"grok":{"daily":"archived"},"openai":{"daily":3}}"#)
        .execute(&db)
        .await
        .unwrap();
    let initial = json!({(balance): 4.12345678, (quotas): {"openai":{"weekly":0}}});
    assert_eq!(
        api(
            &app,
            "PUT",
            path,
            Some(initial.clone()),
            user["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    let (status, saved) = api(&app, "PUT", path, Some(initial), jwt).await;
    assert_eq!(status, 200);
    assert_eq!(
        saved["data"][quotas],
        json!({"openai":{"daily":null,"weekly":0,"monthly":null}})
    );
    for patch in [
        json!({(quotas):null}),
        json!({"auth_source_default_google_concurrency":0}),
    ] {
        let (code, response) = api(&app, "PUT", path, Some(patch), jwt).await;
        assert_eq!(code, 200);
        assert_eq!(response["data"][quotas], saved["data"][quotas]);
    }
    for retired in [
        json!({(balance):2,"auth_source_default_email_subscriptions":[{"group_id":"00000000-0000-7000-8000-000000000001","validity_days":5}]}),
        json!({(balance):2,"force_email_on_third_party_signup":true}),
        json!({(balance):2,"totp_enabled":false}),
        json!({(balance):2,"passkey_enabled":true}),
    ] {
        assert_eq!(api(&app, "PUT", path, Some(retired), jwt).await.0, 400);
        assert_eq!(
            api(&app, "GET", path, None, jwt).await.1["data"][balance],
            saved["data"][balance]
        );
    }
    for (invalid, reason) in [
        (
            json!({(balance):2,(quotas):{"unknown":null}}),
            "INVALID_DEFAULT_PLATFORM_QUOTA",
        ),
        (
            json!({(balance):2,(quotas):{"grok":{"daily":-1}}}),
            "INVALID_DEFAULT_PLATFORM_QUOTA",
        ),
    ] {
        let (code, response) = api(&app, "PUT", path, Some(invalid), jwt).await;
        assert_eq!(code, 400);
        assert_eq!(response["reason"], reason);
        assert_eq!(
            api(&app, "GET", path, None, jwt).await.1["data"][balance],
            saved["data"][balance]
        );
    }
    assert_eq!(
        api(&app, "PUT", path, Some(json!({(quotas):{}})), jwt)
            .await
            .1["data"][quotas],
        json!({})
    );
    let preserved: String =
        sqlx::query_scalar("SELECT value FROM auth_source_default_settings WHERE name=?")
            .bind(quotas)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(preserved, r#"{"grok":{"daily":"archived"}}"#);
    let public = api(&app, "GET", "settings/public", None, None).await.1;
    assert!(
        saved["data"]
            .get("force_email_on_third_party_signup")
            .is_none()
    );
    assert!(
        public["data"]
            .get("force_email_on_third_party_signup")
            .is_none()
    );
    assert_eq!(sqlx::query_scalar::<_,i64>("SELECT COUNT(*) FROM auth_source_default_settings WHERE name='force_email_on_third_party_signup'").fetch_one(&db).await.unwrap(),0);
    assert!(public["data"].get(balance).is_none());
}
