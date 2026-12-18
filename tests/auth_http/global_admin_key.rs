use super::*;

#[tokio::test]
async fn global_admin_key_rotates_only_existing_credentials_and_rechecks_step_up()
-> anyhow::Result<()> {
    let (dir, app, db) = fixture().await;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite")).await?;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let path = "admin/settings/admin-api-key";
    let rotate = "admin/settings/admin-api-key/regenerate";
    assert_eq!(
        api(&app, "GET", path, None, jwt).await.1["data"],
        json!({"exists":false,"masked_key":""})
    );
    assert_eq!(api(&app, "POST", rotate, None, jwt).await.0, 403);
    let old = format!(
        "admin-{}{}",
        uuid::Uuid::now_v7().simple(),
        uuid::Uuid::now_v7().simple()
    );
    let mut tx = db.begin().await?;
    store
        .import_legacy_global_admin_key(&mut tx, "fixture", &old)
        .await?;
    tx.commit().await?;
    assert_eq!(
        api(&app, "GET", path, None, jwt).await.1["data"]["masked_key"],
        format!("{}...{}", &old[..10], &old[old.len() - 4..])
    );
    let mut tx = db.begin().await?;
    store
        .import_legacy_global_admin_key(&mut tx, "fixture", &old)
        .await?;
    assert!(
        store
            .import_legacy_global_admin_key(&mut tx, "other", &old)
            .await
            .is_err()
    );
    tx.rollback().await?;
    let use_key = async |path: &str, key: &str| {
        let req = Request::get(format!("/api/v1/{path}"))
            .header("x-api-key", key)
            .body(Body::empty())
            .unwrap();
        app.clone().oneshot(req).await.unwrap().status().as_u16()
    };
    let health = "admin/ops/auth-cache-invalidation/health";
    assert_eq!(use_key(health, &old).await, 200);
    assert_eq!(use_key(path, &old).await, 403);
    let response = api(&app, "POST", rotate, None, jwt).await;
    assert_eq!(response.0, 200);
    let new = response.1["data"]["key"].as_str().unwrap();
    assert_eq!(new.len(), 70);
    assert!(new.starts_with("admin-"));
    assert_eq!(use_key(health, &old).await, 401);
    assert_eq!(use_key(health, new).await, 200);
    sqlx::query("UPDATE panel_settings SET step_up_enabled=1")
        .execute(&db)
        .await?;
    assert_eq!(api(&app, "DELETE", path, None, jwt).await.0, 403);
    assert_eq!(use_key(health, new).await, 200);
    sqlx::query("UPDATE panel_settings SET step_up_enabled=0")
        .execute(&db)
        .await?;
    assert_eq!(api(&app, "DELETE", path, None, jwt).await.0, 200);
    assert_eq!(use_key(health, new).await, 401);
    assert_eq!(api(&app, "POST", rotate, None, jwt).await.0, 403);
    let mut tx = db.begin().await?;
    assert!(
        store
            .import_legacy_global_admin_key(&mut tx, "fixture", &old)
            .await
            .is_err()
    );
    tx.rollback().await?;
    let actions: Vec<String> = sqlx::query_scalar(
        "SELECT action FROM audit_logs WHERE action LIKE 'admin.admin_api_key.%'",
    )
    .fetch_all(&db)
    .await?;
    for action in ["read", "regenerate", "delete"] {
        assert!(actions.contains(&format!("admin.admin_api_key.{action}")));
    }
    Ok(())
}
