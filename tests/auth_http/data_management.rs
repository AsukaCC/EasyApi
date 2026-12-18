use super::*;

#[tokio::test]
async fn deprecated_agent_keeps_health_validation_and_sensitive_write_guards() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let health = "admin/data-management/agent/health";
    assert_eq!(
        api(&app, "GET", health, None, user["access_token"].as_str())
            .await
            .0,
        403
    );
    let (status, body) = api(&app, "GET", health, None, jwt).await;
    assert_eq!(status, 200);
    assert_eq!(
        body["data"],
        json!({"enabled":false,"reason":"DATA_MANAGEMENT_DEPRECATED","socket_path":"/tmp/easysub2api-datamanagement.sock"})
    );
    for (method, path, body) in [
        ("GET", "config", None),
        ("PUT", "config", Some(json!({}))),
        ("GET", "backups?page_size=bad", None),
        ("GET", "backups/id", None),
        ("POST", "backups", Some(json!({"backup_type":"full"}))),
        ("GET", "sources/postgres/profiles", None),
        (
            "POST",
            "sources/redis/profiles",
            Some(json!({"profile_id":"sample","name":"one","config":{"db":0}})),
        ),
        (
            "PUT",
            "sources/redis/profiles/id",
            Some(json!({"name":"two","config":{"port":42}})),
        ),
        ("DELETE", "sources/postgres/profiles/id", None),
        ("POST", "sources/postgres/profiles/id/activate", None),
        ("GET", "s3/profiles", None),
        (
            "POST",
            "s3/test",
            Some(json!({"bucket":"fixture","region":"auto"})),
        ),
        (
            "POST",
            "s3/profiles",
            Some(json!({"profile_id":"sample","name":"one"})),
        ),
        ("PUT", "s3/profiles/id", Some(json!({"name":"two"}))),
        ("DELETE", "s3/profiles/id", None),
        ("POST", "s3/profiles/id/activate", None),
    ] {
        let (status, result) = api(
            &app,
            method,
            &format!("admin/data-management/{path}"),
            body,
            jwt,
        )
        .await;
        assert_eq!(status, 503, "{method} {path}");
        assert_eq!(result["reason"], "DATA_MANAGEMENT_DEPRECATED");
        assert_eq!(
            result["metadata"]["socket_path"],
            "/tmp/easysub2api-datamanagement.sock"
        );
    }
    assert_eq!(
        api(
            &app,
            "GET",
            "admin/data-management/sources/sqlite/profiles",
            None,
            jwt
        )
        .await
        .0,
        400
    );
    assert_eq!(
        api(
            &app,
            "POST",
            "admin/data-management/backups",
            Some(json!({"backup_type":"sqlite"})),
            jwt
        )
        .await
        .0,
        400
    );
    sqlx::query("UPDATE panel_settings SET step_up_enabled=1")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(
            &app,
            "POST",
            "admin/data-management/backups",
            Some(json!({})),
            jwt
        )
        .await
        .0,
        403
    );
    assert_eq!(
        api(
            &app,
            "PUT",
            "admin/data-management/config",
            Some(json!({})),
            jwt
        )
        .await
        .0,
        503
    );
}
