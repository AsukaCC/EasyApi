use super::*;

#[tokio::test]
async fn revert_fallback_requires_admin_and_reports_absent_fallback_on_valid_ids() {
    let (_dir, app, _) = fixture().await;
    let admin = login_only(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let member = login(&app, "b").await;
    let valid = "admin/accounts/00000000000040008000000000000001/revert-proxy-fallback";
    for (token, status) in [
        (None, 401),
        (member["access_token"].as_str(), 403),
        (jwt, 423),
    ] {
        assert_eq!(api(&app, "POST", valid, None, token).await.0, status);
    }
    admin_compliance::acknowledge_fixture(&app, jwt).await;
    assert_eq!(
        api(
            &app,
            "POST",
            "admin/accounts/invalid/revert-proxy-fallback",
            None,
            jwt
        )
        .await
        .0,
        400
    );
    let (status, reply) = api(&app, "POST", valid, None, jwt).await;
    assert_eq!(status, 400);
    assert_eq!(reply["reason"], "ACCOUNT_NOT_IN_FALLBACK");
}

#[tokio::test]
async fn restoring_parent_is_atomic_with_live_shadow_and_handles_archived_origin() {
    let (dir, app, db) = fixture().await;
    let auth = login(&app, "a").await;
    let jwt = auth["access_token"].as_str();
    let proxy = |name: &str, port: i64| json!({"name":name,"protocol":"http","host":"127.0.0.1","port":port,"username":"operator"});
    let records: Vec<_> = ["parent","child","archived"].into_iter().map(|name|
        json!({"name":name,"platform":"openai","type":"oauth","credentials":{"model_mapping":{"m":name}},"proxy_key":"http|127.0.0.1|19401|operator|"})
    ).collect();
    let data = json!({"proxies":[proxy("Origin",19401),proxy("Reserve",19402)],"accounts":records});
    assert_eq!(
        api(
            &app,
            "POST",
            "admin/accounts/data",
            Some(json!({"data":data})),
            jwt
        )
        .await
        .1["data"]["account_created"],
        3
    );
    let proxy_ids: Vec<String> =
        sqlx::query_scalar("SELECT id FROM upstream_proxies ORDER BY name")
            .fetch_all(&db)
            .await
            .unwrap();
    let (origin, reserve) = (&proxy_ids[0], &proxy_ids[1]);
    let accounts: Vec<String> =
        sqlx::query_scalar("SELECT id FROM upstream_accounts ORDER BY name")
            .fetch_all(&db)
            .await
            .unwrap();
    let (archived, child, parent) = (&accounts[0], &accounts[1], &accounts[2]);
    sqlx::query("DELETE FROM account_scheduler_events WHERE event_type='account_changed'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE upstream_accounts SET deleted_at='archived',parent_account_id=?,quota_dimension='spark' WHERE id=?").bind(parent).bind(archived).execute(&db).await.unwrap();
    sqlx::query(
        "UPDATE upstream_accounts SET parent_account_id=?,quota_dimension='spark' WHERE id=?",
    )
    .bind(parent)
    .bind(child)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("UPDATE upstream_proxies SET expires_at=1,fallback_mode='proxy',backup_proxy_id=? WHERE id=?").bind(reserve).bind(origin).execute(&db).await.unwrap();
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    easyapi::expire_proxies(&store).await.unwrap();
    let detail = format!("admin/accounts/{parent}");
    let path = format!("{detail}/revert-proxy-fallback");
    let row = &api(&app, "GET", &detail, None, jwt).await.1["data"];
    assert_eq!(row["proxy_id"], reserve.as_str());
    assert_eq!(row["proxy"]["username"], "operator");
    assert!(row["proxy"].get("password").is_none());
    assert_eq!(row["proxy_fallback_origin_name"], "Origin");
    assert_eq!(row["quota_dimension"], "global");
    assert!(row.get("parent_account_id").is_none());
    let child_detail = format!("admin/accounts/{child}");
    let moved = &api(&app, "GET", &child_detail, None, jwt).await.1["data"];
    assert_eq!(moved["parent_account_id"], parent.as_str());
    assert_eq!(moved["quota_dimension"], "spark");
    assert_eq!(
        api(
            &app,
            "DELETE",
            &format!("admin/proxies/{origin}"),
            None,
            jwt
        )
        .await
        .0,
        200
    );
    let hidden = &api(&app, "GET", &detail, None, jwt).await.1["data"];
    assert!(hidden.get("proxy_fallback_origin_name").is_none());
    assert_eq!(hidden["proxy_fallback_origin_id"], origin.as_str());
    sqlx::query("CREATE TRIGGER fail_shadow BEFORE UPDATE OF proxy_id ON upstream_accounts WHEN OLD.quota_dimension='spark' BEGIN SELECT RAISE(ABORT,'fixture'); END")
        .execute(&db).await.unwrap();
    assert_eq!(api(&app, "POST", &path, None, jwt).await.0, 503);
    assert_eq!(
        api(&app, "GET", &detail, None, jwt).await.1["data"],
        *hidden
    );
    sqlx::query("DROP TRIGGER fail_shadow")
        .execute(&db)
        .await
        .unwrap();
    let (left, right) = tokio::join!(
        api(&app, "POST", &path, Some(json!({"unused":true})), jwt),
        api(&app, "POST", &path, None, jwt)
    );
    let mut codes = [left.0, right.0];
    codes.sort();
    assert_eq!(codes, [200, 400]);
    let restored = &api(&app, "GET", &detail, None, jwt).await.1["data"];
    assert_eq!(restored["proxy_id"], origin.as_str());
    assert_eq!(restored["proxy_fallback_origin_id"], Value::Null);
    assert_eq!(restored["proxy"], Value::Null);
    let shadow = &api(&app, "GET", &child_detail, None, jwt).await.1["data"];
    assert_eq!(shadow["proxy_id"], origin.as_str());
    assert_eq!(shadow["proxy_fallback_origin_id"], origin.as_str());
    let events:Vec<String>=sqlx::query_scalar("SELECT account_id FROM account_scheduler_events WHERE event_type='account_changed' ORDER BY id")
        .fetch_all(&db).await.unwrap();
    assert_eq!(events, [parent.clone(), child.clone()]);
    sqlx::query("UPDATE upstream_accounts SET proxy_fallback_origin_id=? WHERE id=?")
        .bind(reserve)
        .bind(archived)
        .execute(&db)
        .await
        .unwrap();
    let gone = api(
        &app,
        "POST",
        &format!("admin/accounts/{archived}/revert-proxy-fallback"),
        None,
        jwt,
    )
    .await;
    assert_eq!(gone.0, 400);
    assert_eq!(gone.1["reason"], "ACCOUNT_NOT_IN_FALLBACK");
}
