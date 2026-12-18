use super::*;

const TARGET: &str = "00000000-0000-7000-8000-000000000001";

async fn source(db: &sqlx::SqlitePool, platform: &str) -> String {
    let id = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO groups(id,name,platform) VALUES(?1,?1,?2)")
        .bind(&id)
        .bind(platform)
        .execute(db)
        .await
        .unwrap();
    id
}

async fn add_account(db: &sqlx::SqlitePool, id: &str, kind: &str, groups: &[&str]) {
    sqlx::query(
        "INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES(?1,?1,'openai',?2)",
    )
    .bind(id)
    .bind(kind)
    .execute(db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,auto_pause) VALUES(?1,zeroblob(50),zeroblob(32),?1,0,1,7,10000,0)").bind(id).execute(db).await.unwrap();
    for group in groups {
        sqlx::query("INSERT INTO upstream_account_groups(account_id,group_id) VALUES(?,?)")
            .bind(id)
            .bind(group)
            .execute(db)
            .await
            .unwrap();
    }
}

async fn members(db: &sqlx::SqlitePool, id: &str) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT account_id FROM upstream_account_groups WHERE group_id=? ORDER BY account_id",
    )
    .bind(id)
    .fetch_all(db)
    .await
    .unwrap()
}

#[tokio::test]
async fn group_copy_replaces_only_target_with_distinct_members_and_preserves_empty_input() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let path = format!("admin/groups/{TARGET}");
    let put = |v| api(&app, "PUT", &path, Some(v), admin["access_token"].as_str());
    let a = source(&db, "openai").await;
    let b = source(&db, "openai").await;
    let empty = source(&db, "openai").await;
    sqlx::query("UPDATE groups SET status='inactive' WHERE id=?")
        .bind(&b)
        .execute(&db)
        .await
        .unwrap();
    add_account(&db, "old", "apikey", &[TARGET]).await;
    add_account(&db, "api", "apikey", &[&a]).await;
    add_account(&db, "both", "oauth", &[&a, &b]).await;
    add_account(&db, "off", "oauth", &[&b]).await;
    add_account(&db, "gone", "oauth", &[&a]).await;
    sqlx::query(
        "UPDATE upstream_account_data SET status='inactive',schedulable=0 WHERE account_id='off'",
    )
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("UPDATE upstream_accounts SET deleted_at='then' WHERE id='gone'")
        .execute(&db)
        .await
        .unwrap();
    let (s, v) = put(json!({"copy_accounts_from_group_ids":[a,b,a]})).await;
    assert_eq!(s, 200, "{v}");
    // As in Go, PUT carries pre-copy counts, whereas GET observes the committed memberships.
    assert_eq!(v["data"]["account_count"], 1);
    let fresh = api(&app, "GET", &path, None, admin["access_token"].as_str())
        .await
        .1;
    assert_eq!(fresh["data"]["account_count"], 3);
    assert_eq!(fresh["data"]["active_account_count"], 2);
    assert_eq!(members(&db, TARGET).await, ["api", "both", "gone", "off"]);
    assert_eq!(
        put(json!({"require_oauth_only":true,"copy_accounts_from_group_ids":[a,b]}))
            .await
            .0,
        200
    );
    for input in [
        json!({}),
        json!({"copy_accounts_from_group_ids":null}),
        json!({"copy_accounts_from_group_ids":[]}),
    ] {
        assert_eq!(put(input).await.0, 200);
        assert_eq!(members(&db, TARGET).await, ["both", "off"]);
    }
    assert_eq!(
        put(json!({"copy_accounts_from_group_ids":[empty]})).await.0,
        200
    );
    assert!(members(&db, TARGET).await.is_empty());
    assert_eq!(members(&db, &a).await, ["api", "both", "gone"]);
    assert_eq!(members(&db, &b).await, ["both", "off"]);
}

#[tokio::test]
async fn group_copy_checks_sources_and_admin_and_rolls_back_even_after_delete() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let path = format!("admin/groups/{TARGET}");
    let a = source(&db, "openai").await;
    let other = source(&db, "anthropic").await;
    let gone = source(&db, "openai").await;
    sqlx::query("UPDATE groups SET deleted_at=1 WHERE id=?")
        .bind(&gone)
        .execute(&db)
        .await
        .unwrap();
    add_account(&db, "old", "apikey", &[TARGET]).await;
    add_account(&db, "new", "oauth", &[&a]).await;
    let before = api(&app, "GET", &path, None, admin["access_token"].as_str())
        .await
        .1;
    for (sources, expected, token) in [
        (json!([a]), 401, None),
        (json!([a]), 403, user["access_token"].as_str()),
        (json!([TARGET]), 500, admin["access_token"].as_str()),
        (json!([a, other]), 404, admin["access_token"].as_str()),
        (json!([gone]), 404, admin["access_token"].as_str()),
        (
            json!([uuid::Uuid::now_v7().to_string()]),
            404,
            admin["access_token"].as_str(),
        ),
        (json!([3]), 400, admin["access_token"].as_str()),
        (json!("no"), 400, admin["access_token"].as_str()),
        (json!(["not-a-uuid"]), 500, admin["access_token"].as_str()),
    ] {
        let (s, v) = api(
            &app,
            "PUT",
            &path,
            Some(json!({"description":"not committed","copy_accounts_from_group_ids":sources})),
            token,
        )
        .await;
        assert_eq!(s, expected, "{v}");
        if s == 404 {
            assert_eq!(v["reason"], "GROUP_NOT_FOUND");
        }
        if s == 500 {
            assert_eq!(v, json!({"code":500,"message":"internal error"}));
        }
    }
    sqlx::query("CREATE TRIGGER copy_error BEFORE INSERT ON upstream_account_groups BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    assert_eq!(
        api(
            &app,
            "PUT",
            &path,
            Some(json!({"description":"not committed","copy_accounts_from_group_ids":[a]})),
            admin["access_token"].as_str()
        )
        .await
        .0,
        500
    );
    assert_eq!(
        api(&app, "GET", &path, None, admin["access_token"].as_str())
            .await
            .1,
        before
    );
    assert_eq!(members(&db, TARGET).await, ["old"]);
    assert_eq!(members(&db, &a).await, ["new"]);
}

#[tokio::test]
async fn group_copy_rejects_archived_sources_and_targets_without_disturbing_membership() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let path = format!("admin/groups/{TARGET}");
    let source_id = source(&db, "gemini").await;
    let composite = source(&db, "composite").await;
    let unknown = source(&db, "other").await;
    add_account(&db, "api", "apikey", &[&source_id]).await;
    add_account(&db, "up", "upstream", &[&composite]).await;
    let put = |ids| {
        api(
            &app,
            "PUT",
            &path,
            Some(json!({"require_oauth_only":true,"copy_accounts_from_group_ids":ids})),
            admin["access_token"].as_str(),
        )
    };
    add_account(&db, "old", "oauth", &[TARGET]).await;
    for ids in [json!([source_id]), json!([composite]), json!([unknown])] {
        assert_eq!(put(ids).await.0, 404);
        assert_eq!(members(&db, TARGET).await, ["old"]);
    }
    let live = source(&db, "openai").await;
    sqlx::query("UPDATE groups SET platform='composite' WHERE id=?")
        .bind(TARGET)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(put(json!([live])).await.0, 404);
    assert_eq!(members(&db, TARGET).await, ["old"]);
    assert_eq!(members(&db, &source_id).await, ["api"]);
    assert_eq!(members(&db, &composite).await, ["up"]);
}
