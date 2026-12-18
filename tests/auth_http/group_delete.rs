use super::*;

const ID: &str = "00000000-0000-7000-8000-000000000001";
const PATH: &str = "admin/groups/00000000-0000-7000-8000-000000000001";

#[tokio::test]
async fn archived_copy_does_not_resurrect_on_cached_replay() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let jwt = a["access_token"].as_str();
    let (s, _, v) = super::group_duplicate::duplicate(&app, ID, jwt, Some("delete-copy")).await;
    assert_eq!(s, 200);
    let copy = v["data"]["id"].as_str().unwrap();
    let path = format!("admin/groups/{copy}");
    assert_eq!(api(&app, "DELETE", &path, None, jwt).await.0, 200);
    let (s, h, replay) =
        super::group_duplicate::duplicate(&app, ID, jwt, Some("delete-copy")).await;
    assert_eq!(s, 200);
    assert!(h.contains_key("x-idempotency-replayed"));
    assert_eq!(replay, v);
    assert_eq!(api(&app, "GET", &path, None, jwt).await.0, 404);
    sqlx::query("UPDATE group_duplicate_receipts SET expires_at=0")
        .execute(&db)
        .await
        .unwrap();
    let (s, _, next) = super::group_duplicate::duplicate(&app, ID, jwt, Some("delete-copy")).await;
    assert_eq!(s, 200);
    assert_ne!(next["data"]["id"], copy);
    assert_eq!(next["data"]["name"], v["data"]["name"]);
    assert_eq!(api(&app, "GET", &path, None, jwt).await.0, 404);
}

#[tokio::test]
async fn delete_checks_admin_and_leaves_keys_bound_to_archived_group() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let admin = a["access_token"].as_str();
    let b = login(&app, "b").await;
    let user = b["access_token"].as_str();
    assert_eq!(api(&app, "DELETE", PATH, None, None).await.0, 401);
    assert_eq!(api(&app, "DELETE", PATH, None, user).await.0, 403);
    assert_eq!(
        api(&app, "DELETE", "admin/groups/bad", None, admin).await.0,
        400
    );
    let (s, v) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"bound","group_id":ID})),
        user,
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let key = v["data"]["id"].as_str().unwrap();
    let credential = [("x-api-key", v["data"]["key"].as_str().unwrap())];
    assert_eq!(
        super::gateway_usage::get(&app, "", &credential).await.0,
        200
    );
    sqlx::query("INSERT INTO user_subscriptions(id,user_id,group_id,starts_at_us,expires_at_us) VALUES('old','b',?,0,1)").bind(ID).execute(&db).await.unwrap();
    let (one, two) = tokio::join!(
        api(&app, "DELETE", PATH, None, admin),
        api(&app, "DELETE", PATH, None, admin)
    );
    let (ok, missing) = if one.0 == 200 { (one, two) } else { (two, one) };
    assert_eq!(ok.0, 200);
    assert_eq!(
        ok.1["data"],
        json!({"message":"Group deleted successfully"})
    );
    assert_eq!(
        (missing.0, missing.1["reason"].as_str()),
        (404, Some("GROUP_NOT_FOUND"))
    );
    assert_eq!(api(&app, "GET", PATH, None, admin).await.0, 404);
    let (s, v) = api(&app, "GET", &format!("keys/{key}"), None, user).await;
    assert_eq!(s, 200);
    assert_eq!(v["data"]["group_id"], ID);
    assert!(v["data"]["group"].is_null());
    assert_eq!(
        super::gateway_usage::get(&app, "", &credential).await.1["code"],
        "GROUP_DELETED"
    );
    assert!(
        sqlx::query_scalar::<_, bool>(
            "SELECT deleted_at IS NULL FROM user_subscriptions WHERE id='old'"
        )
        .fetch_one(&db)
        .await
        .unwrap()
    );
}

#[tokio::test]
async fn subscription_cascade_is_atomic_and_scoped() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let jwt = a["access_token"].as_str();
    assert_eq!(
        api(
            &app,
            "DELETE",
            "admin/groups/00000000-0000-7000-8000-000000000099",
            None,
            jwt
        )
        .await
        .0,
        404
    );
    sqlx::raw_sql("UPDATE groups SET subscription_type='subscription'; INSERT INTO groups(id,name) VALUES('other','other'); INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('acct','one','anthropic','oauth'); INSERT INTO upstream_account_groups(account_id,group_id) SELECT 'acct',id FROM groups; INSERT INTO user_allowed_groups(user_id,group_id) SELECT 'b',id FROM groups; INSERT INTO user_subscriptions(id,user_id,group_id,starts_at_us,expires_at_us) SELECT id,'b',id,0,1 FROM groups; INSERT INTO user_subscriptions(id,user_id,group_id,starts_at_us,expires_at_us,deleted_at) SELECT 'archived','b',id,0,1,7 FROM groups WHERE name='default'; INSERT INTO composite_model_routes(id,group_id,public_model,target_platform) SELECT id,id,'example','openai' FROM groups; INSERT INTO composite_model_routes(id,group_id,public_model,target_platform,deleted_at) SELECT 'archived',id,'example','openai',7 FROM groups WHERE name='default'; CREATE TRIGGER late_failure BEFORE UPDATE OF deleted_at ON groups BEGIN SELECT RAISE(ABORT,'fixture failure'); END;").execute(&db).await.unwrap();
    async fn counts(db: &sqlx::SqlitePool) -> (i64, i64, i64, i64, i64) {
        sqlx::query_as("SELECT (SELECT count(*) FROM groups WHERE deleted_at IS NULL),(SELECT count(*) FROM user_allowed_groups),(SELECT count(*) FROM upstream_account_groups),(SELECT count(*) FROM user_subscriptions WHERE deleted_at IS NULL),(SELECT count(*) FROM composite_model_routes WHERE deleted_at IS NULL)").fetch_one(db).await.unwrap()
    }
    assert_ne!(api(&app, "DELETE", PATH, None, jwt).await.0, 200);
    assert_eq!(counts(&db).await, (2, 2, 2, 2, 2));
    sqlx::query("DROP TRIGGER late_failure")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "DELETE", PATH, None, jwt).await.0, 200);
    // Retired route rows are retained for reconciliation even after group deletion.
    assert_eq!(counts(&db).await, (1, 1, 1, 1, 2));
    let refs: (String,String,String,String,String) = sqlx::query_as("SELECT (SELECT id FROM groups WHERE deleted_at IS NULL),(SELECT group_id FROM user_allowed_groups),(SELECT group_id FROM upstream_account_groups),(SELECT group_id FROM user_subscriptions WHERE deleted_at IS NULL),(SELECT group_id FROM composite_model_routes WHERE deleted_at IS NULL AND group_id='other')").fetch_one(&db).await.unwrap();
    assert_eq!(
        refs,
        (
            "other".into(),
            "other".into(),
            "other".into(),
            "other".into(),
            "other".into()
        )
    );
    let old:(i64,i64,i64,String)=sqlx::query_as("SELECT (SELECT deleted_at FROM composite_model_routes WHERE id='archived'),(SELECT deleted_at FROM user_subscriptions WHERE id='archived'),(SELECT count(*) FROM upstream_accounts WHERE deleted_at IS NULL),(SELECT group_id FROM group_scheduler_events)").fetch_one(&db).await.unwrap();
    assert_eq!(old, (7, 7, 1, ID.into()));
}

#[tokio::test]
async fn candidate_without_route_inventory_cannot_delete() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let jwt = a["access_token"].as_str();
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,0)")
        .execute(&db)
        .await
        .unwrap();
    let (s, v) = api(&app, "DELETE", PATH, None, jwt).await;
    assert_eq!(
        (s, v["reason"].as_str()),
        (503, Some("GROUP_ROUTES_INCOMPLETE"))
    );
    assert!(
        sqlx::query_scalar::<_, bool>("SELECT deleted_at IS NULL FROM groups WHERE id=?")
            .bind(ID)
            .fetch_one(&db)
            .await
            .unwrap()
    );
}
