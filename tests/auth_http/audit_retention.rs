use super::*;

#[tokio::test]
async fn audit_retention_is_admin_only_and_preserves_omitted_updates() {
    let (_dir, app, _db) = fixture().await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    let path = "admin/settings";
    let field = "audit_log_retention_days";
    let (status, initial) = api(&app, "GET", path, None, token).await;
    assert_eq!(status, 200);
    assert_eq!(initial["data"][field], 180);
    for (payload, want) in [
        (json!({field:30}), 30),
        (json!({"site_name":"Synthetic"}), 30),
        (json!({field:null}), 0),
        (json!({field:-3}), 0),
    ] {
        let (status, result) = api(&app, "PUT", path, Some(payload), token).await;
        assert_eq!(status, 200);
        assert_eq!(result["data"][field], want);
    }
    let (status, _) = api(&app, "PUT", path, Some(json!({field:0.5})), token).await;
    assert_eq!(status, 400);
    assert_eq!(
        api(&app, "GET", path, None, token).await.1["data"][field],
        0
    );
    assert!(
        api(&app, "GET", "settings/public", None, None).await.1["data"]
            .get(field)
            .is_none()
    );
}
