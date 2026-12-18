use super::*;

const OP: &str = "admin/subscriptions/bulk-assign";
const PLAN: &str = "20000000-0000-4000-8000-000000000001";

async fn counts(db: &sqlx::SqlitePool) -> (i64, i64, i64) {
    sqlx::query_as("SELECT (SELECT count(*) FROM user_subscriptions),(SELECT count(*) FROM pending_subscriptions),(SELECT count(*) FROM subscription_reset_cards)")
        .fetch_one(db).await.unwrap()
}

#[tokio::test]
async fn validate_entire_batch_before_writing_and_enforce_permission_and_source() {
    let (_dir, app, db) = fixture().await;
    let admin = login_only(&app, "a").await;
    let t = admin["access_token"].as_str();
    let member = login_only(&app, "b").await;
    let request = json!({"user_ids":["b"], "group_id":PLAN});
    let post = |v| api(&app, "POST", OP, Some(v), t);
    assert_eq!(
        api(&app, "POST", OP, Some(request.clone()), None).await.0,
        401
    );
    assert_eq!(
        api(
            &app,
            "POST",
            OP,
            Some(request.clone()),
            member["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    assert_eq!(post(request.clone()).await.0, 423);
    admin_compliance::acknowledge_fixture(&app, t).await;
    assert_eq!(post(request).await.0, 503);
    admin_assign::setup(&db).await;
    for invalid in [
        json!({}),
        json!({"user_id":"b","group_id":PLAN}),
        json!({"user_ids":["b"],"group_id":""}),
        json!({"user_ids":[],"group_id":PLAN}),
        json!({"user_ids":["b",""],"group_id":PLAN}),
        json!({"user_ids":["b",null],"group_id":PLAN}),
        json!({"user_ids":"b","group_id":PLAN}),
        json!({"user_ids":["b"],"group_id":PLAN,"validity_days":"30"}),
        json!({"user_ids":["b"],"group_id":PLAN,"validity_days":36501}),
        json!({"user_ids":vec!["b";101],"group_id":PLAN}),
    ] {
        assert_eq!(post(invalid.clone()).await.0, 400, "{invalid}");
    }
    assert_eq!(counts(&db).await, (0, 0, 0));
    let (s, r) = post(json!({"USER_IDS":vec![" ";100], "GROUP_ID":PLAN})).await;
    assert_eq!(s, 200);
    let data = &r["data"];
    assert_eq!(data["failed_count"], 100);
    assert_eq!(data["errors"].as_array().unwrap().len(), 100);
    assert_eq!(data["statuses"], json!({" ":"failed"}));
    assert_eq!(data["subscriptions"], json!([]));
    assert_eq!(
        data["errors"][0],
        "user  : error: code=400 reason=\"INVALID_INPUT\" message=\"user and group are required\" metadata=map[]"
    );
    assert_eq!(counts(&db).await, (0, 0, 0));
}

#[tokio::test]
async fn mixed_results_count_occurrences_preserve_order_and_keep_raw_keys() {
    let uid = "aaaaaaaa-0000-4000-8000-000000000001";
    let alias = uid.to_uppercase();
    let (_dir, app, db) = fixture_with_ids("a", uid).await;
    admin_assign::setup(&db).await;
    sqlx::query("INSERT INTO user_subscriptions(id,user_id,group_id,status,starts_at_us,expires_at_us) VALUES('old','a',?,'expired',1,2)").bind(PLAN).execute(&db).await.unwrap();
    let admin = login(&app, "a").await;
    let post = |v| api(&app, "POST", OP, Some(v), admin["access_token"].as_str());
    let (s,r)=post(json!({"user_ids":[uid,&alias,uid,"missing","a"],"group_id":PLAN,"validity_days":-1,"notes":"batch"})).await;
    assert_eq!(s, 200, "{r}");
    let d = &r["data"];
    for (k, n) in [
        ("success_count", 3),
        ("created_count", 2),
        ("failed_count", 2),
        ("reused_count", 0),
    ] {
        assert_eq!(d[k], n);
    }
    assert_eq!(
        d["statuses"],
        json!({(uid):"failed",(alias):"pending","missing":"failed","a":"created"})
    );
    let rows = d["subscriptions"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["user_id"], uid);
    assert_eq!(rows[1]["id"], "old");
    for row in rows {
        assert_eq!(row["notes"], "batch");
        assert!(row.get("ID").is_none());
        assert_eq!(row["reset_cards"]["expiry_breakdown"], json!([]));
        assert!(row["user"].get("password_hash").is_none());
    }
    assert_eq!(
        d["errors"][0],
        format!(
            "user {uid}: error: code=409 reason=\"SUBSCRIPTION_PLATFORM_PENDING_EXISTS\" message=\"a pending subscription already exists for this platform\" metadata=map[]"
        )
    );
    assert!(
        d["errors"][1]
            .as_str()
            .unwrap()
            .starts_with("user missing: ")
    );
    let p: (String, String, String, i64, String) = sqlx::query_as(
        "SELECT source_type,source_id,assigned_by,validity_days,notes FROM pending_subscriptions",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(
        p,
        (
            "admin_bulk_assignment".into(),
            "".into(),
            "a".into(),
            30,
            "batch".into()
        )
    );
    assert_eq!(counts(&db).await, (2, 1, 0));
}

#[tokio::test]
async fn rollback_broken_item_and_continue_without_disclosing_storage_details() {
    let (_dir, app, db) = fixture().await;
    admin_assign::setup(&db).await;
    sqlx::raw_sql("CREATE TRIGGER corrupt_bulk_item AFTER INSERT ON user_subscriptions WHEN NEW.user_id='b' BEGIN UPDATE user_subscriptions SET daily_usage='broken-receipt' WHERE id=NEW.id; END;").execute(&db).await.unwrap();
    let admin = login(&app, "a").await;
    let post = |v| api(&app, "POST", OP, Some(v), admin["access_token"].as_str());
    let (s, r) = post(json!({"user_ids":["a","b","a"],"group_id":PLAN})).await;
    assert_eq!(s, 200);
    let d = &r["data"];
    assert_eq!(d["success_count"], 2);
    assert_eq!(d["failed_count"], 1);
    assert_eq!(d["statuses"], json!({"a":"pending","b":"failed"}));
    assert_eq!(counts(&db).await, (1, 1, 0));
    assert!(!r.to_string().contains("broken-receipt"));
    sqlx::query("DROP TRIGGER corrupt_bulk_item")
        .execute(&db)
        .await
        .unwrap();
    let (s, r) = post(json!({"user_ids":["b"],"group_id":PLAN,"validity_days":36500})).await;
    assert_eq!(s, 200);
    assert_eq!(r["data"]["errors"], json!([]));
    assert_eq!(
        r["data"]["subscriptions"][0]["expires_at"],
        "2099-12-31T23:59:59Z"
    );
    assert_eq!(counts(&db).await, (2, 1, 0));
}

#[tokio::test]
async fn revoking_compliance_after_first_commit_blocks_later_items() {
    let (_dir, app, db) = fixture().await;
    admin_assign::setup(&db).await;
    let admin = login(&app, "a").await;
    sqlx::raw_sql("CREATE TRIGGER withdraw_after_grant AFTER INSERT ON user_subscriptions BEGIN DELETE FROM admin_compliance_receipts; END;").execute(&db).await.unwrap();
    let (s, r) = api(
        &app,
        "POST",
        OP,
        Some(json!({"user_ids":["a","b"],"group_id":PLAN})),
        admin["access_token"].as_str(),
    )
    .await;
    assert_eq!(s, 200);
    assert_eq!(r["data"]["statuses"], json!({"a":"created","b":"failed"}));
    assert_eq!(counts(&db).await, (1, 0, 0));
}
