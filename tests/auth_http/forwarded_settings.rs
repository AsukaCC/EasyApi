use super::*;

#[tokio::test]
async fn forwarded_header_settings_preserve_order_and_recover_from_malformed_rows() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    let path = "admin/settings";
    let (status, saved) = api(
        &app,
        "PUT",
        path,
        Some(json!({
            "api_key_acl_trust_forwarded_ip":true,
            "forwarded_client_ip_headers":[" x-cdn-ip ","X-CDN-IP","True-Client-IP"]
        })),
        token,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(saved["data"]["api_key_acl_trust_forwarded_ip"], true);
    assert_eq!(
        saved["data"]["forwarded_client_ip_headers"],
        json!(["X-Cdn-Ip", "True-Client-Ip"])
    );
    let public = api(&app, "GET", "settings/public", None, None).await.1;
    for field in easyapi::Store::FORWARDED_IP_SETTINGS {
        assert!(public["data"].get(field).is_none());
    }
    let (status, bad) = api(
        &app,
        "PUT",
        path,
        Some(json!({
            "api_key_acl_trust_forwarded_ip":false,
            "forwarded_client_ip_headers":["X Invalid"]
        })),
        token,
    )
    .await;
    assert_eq!(status, 400);
    assert_eq!(bad["reason"], "INVALID_FORWARDED_CLIENT_IP_HEADERS");
    let reread = api(&app, "GET", path, None, token).await.1;
    assert_eq!(reread["data"]["api_key_acl_trust_forwarded_ip"], true);
    let many: Vec<_> = (0..17).map(|i| format!("X-Test-{i}")).collect();
    let (status, _) = api(
        &app,
        "PUT",
        path,
        Some(json!({"forwarded_client_ip_headers":many})),
        token,
    )
    .await;
    assert_eq!(status, 400);
    let (status, cleared) = api(
        &app,
        "PUT",
        path,
        Some(json!({"forwarded_client_ip_headers":[]})),
        token,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(cleared["data"]["forwarded_client_ip_headers"], json!([]));
    assert_eq!(cleared["data"]["api_key_acl_trust_forwarded_ip"], true);
    sqlx::query(
        "UPDATE forwarded_ip_settings SET value='null' WHERE name='forwarded_client_ip_headers'",
    )
    .execute(&db)
    .await
    .unwrap();
    let malformed = api(&app, "GET", path, None, token).await.1;
    assert_eq!(malformed["data"]["api_key_acl_trust_forwarded_ip"], false);
    assert_eq!(malformed["data"]["forwarded_client_ip_headers"], json!([]));
    let (status, _) = api(
        &app,
        "PUT",
        path,
        Some(json!({"forwarded_client_ip_headers":null})),
        token,
    )
    .await;
    assert_eq!(status, 200);
    let rows: Vec<String> =
        sqlx::query_scalar("SELECT value FROM forwarded_ip_settings ORDER BY name")
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(rows, ["false", "[]"]);
}
