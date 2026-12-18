use super::*;

const BATCH: &str = "admin/accounts/batch-delete";

#[tokio::test]
async fn delete_obeys_the_original_id_and_authorization_contracts() {
    let (_dir, app, _) = fixture().await;
    let admin = login_only(&app, "a").await;
    let token = admin["access_token"].as_str().unwrap();
    let member = login(&app, "b").await;
    let missing = uuid::Uuid::now_v7().to_string();
    let path = format!("admin/accounts/{missing}");
    let body = Some(json!({"account_ids":[missing]}));
    for (jwt, code) in [
        (None, 401),
        (member["access_token"].as_str(), 403),
        (Some(token), 423),
    ] {
        assert_eq!(api(&app, "DELETE", &path, None, jwt).await.0, code);
        assert_eq!(api(&app, "POST", BATCH, body.clone(), jwt).await.0, code);
    }
    admin_compliance::acknowledge_fixture(&app, Some(token)).await;
    let jwt = Some(token);
    assert_eq!(
        api(&app, "DELETE", &path, None, jwt).await.1["data"],
        json!({"message":"Account deleted successfully"})
    );
    for id in [
        "not-an-id",
        "batch-delete",
        "batch-clear-error",
        "data",
        "admin-usage",
    ] {
        let r = api(&app, "DELETE", &format!("admin/accounts/{id}"), None, jwt).await;
        assert_eq!(r.0, 400, "{id}");
        assert_eq!(r.1["message"], "Invalid account ID");
    }
    assert_eq!(api(&app, "GET", BATCH, None, jwt).await.0, 400);
    for ids in [json!([]), json!([null, ""]), json!(null)] {
        let result = api(&app, "POST", BATCH, Some(json!({"account_ids":ids})), jwt).await;
        assert_eq!(result.0, 400);
        assert_eq!(result.1["message"], "account_ids is required");
    }
    let ids = account_batch_reset::seed(&app, token, &["A"]).await;
    let single = &ids[0];
    let alias = single.replace('-', "").to_uppercase();
    let result = api(
        &app,
        "POST",
        BATCH,
        Some(json!({"account_ids":[single," "]})),
        jwt,
    )
    .await;
    assert_eq!(
        result,
        (500, json!({"code":500,"message":"internal error"}))
    );
    let r = api(
        &app,
        "POST",
        BATCH,
        Some(json!({"account_ids":[alias,missing,alias,""]})),
        jwt,
    )
    .await;
    let mut failed = vec![&alias, &missing];
    failed.sort_unstable();
    assert_eq!(
        r.1["data"],
        json!({"total":2,"success":0,"failed":2,"success_ids":[],"failed_ids":failed,
        "errors":failed.iter().map(|id| json!({"account_id":id,"error":"account not found"})).collect::<Vec<_>>()})
    );
    assert_eq!(
        api(&app, "GET", &format!("admin/accounts/{single}"), None, jwt)
            .await
            .0,
        200
    );
    assert_eq!(
        api(
            &app,
            "DELETE",
            &format!("admin/accounts/{alias}"),
            None,
            jwt
        )
        .await
        .0,
        200
    );
    assert_eq!(
        api(&app, "GET", &format!("admin/accounts/{single}"), None, jwt)
            .await
            .0,
        404
    );
}

#[tokio::test]
async fn batch_cascade_isolates_failed_families_and_retains_original_group_notifications() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let token = a["access_token"].as_str().unwrap();
    let ids = account_batch_reset::seed(&app, token, &["A", "B", "C", "D"]).await;
    let (parent, shadow, other, keep) = (&ids[0], &ids[1], &ids[2], &ids[3]);
    let post = async |chosen: Value| {
        api(
            &app,
            "POST",
            BATCH,
            Some(json!({"account_ids":chosen})),
            Some(token),
        )
        .await
    };
    assert_eq!(post(json!([])).await.0, 400);
    sqlx::query(
        "UPDATE upstream_accounts SET parent_account_id=?,quota_dimension='spark' WHERE id=?",
    )
    .bind(parent)
    .bind(shadow)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO groups(id,name) VALUES('group','Group')")
        .execute(&db)
        .await
        .unwrap();
    for id in &ids {
        sqlx::query("INSERT INTO upstream_account_groups(account_id,group_id) VALUES(?,'group')")
            .bind(id)
            .execute(&db)
            .await
            .unwrap();
        sqlx::query("INSERT INTO scheduled_test_plans(id,account_id) VALUES(?,?)")
            .bind(id)
            .bind(id)
            .execute(&db)
            .await
            .unwrap();
        sqlx::query("INSERT INTO scheduled_test_results(id,plan_id) VALUES(?,?)")
            .bind(id)
            .bind(id)
            .execute(&db)
            .await
            .unwrap();
    }
    // A pending ordinary change must not swallow a deletion carrying former group IDs.
    assert_eq!(
        api(
            &app,
            "POST",
            &format!("admin/accounts/{parent}/schedulable"),
            Some(json!({"schedulable":false})),
            Some(token)
        )
        .await
        .0,
        200
    );
    sqlx::query("CREATE TRIGGER refuse_parent BEFORE UPDATE OF deleted_at ON upstream_accounts WHEN OLD.name='A' BEGIN SELECT RAISE(ABORT,'internal fixture'); END").execute(&db).await.unwrap();
    let r = post(json!([other, parent, parent, shadow, null])).await;
    let mut family = vec![parent, shadow];
    family.sort_unstable();
    assert_eq!(r.0, 200);
    assert_eq!(r.1["data"]["success_ids"], json!([other]));
    assert_eq!(r.1["data"]["failed_ids"], json!(family));
    assert_eq!(r.1["data"]["total"], 3);
    assert!(!r.1.to_string().contains("internal fixture"));
    let state = async |id: &str| {
        sqlx::query_as::<_,(bool,i64,i64,i64)>("SELECT deleted_at IS NOT NULL,(SELECT count(*) FROM upstream_account_groups WHERE account_id=a.id),(SELECT count(*) FROM scheduled_test_plans WHERE account_id=a.id),(SELECT count(*) FROM scheduled_test_results WHERE id=a.id) FROM upstream_accounts a WHERE id=?").bind(id).fetch_one(&db).await.unwrap()
    };
    assert_eq!(state(parent).await, (false, 1, 1, 1));
    assert_eq!(state(shadow).await, (false, 1, 1, 1));
    assert_eq!(state(other).await, (true, 0, 0, 0));
    sqlx::query("DROP TRIGGER refuse_parent")
        .execute(&db)
        .await
        .unwrap();
    let r = post(json!([shadow, parent])).await;
    assert_eq!(
        r.1["data"],
        json!({"total":2,"success":2,"failed":0,"failed_ids":[],"success_ids":family,"errors":[]})
    );
    for id in [parent, shadow] {
        assert_eq!(state(id).await, (true, 0, 0, 0));
        let events: Vec<String> = sqlx::query_scalar(
            "SELECT payload FROM account_scheduler_events WHERE account_id=? AND payload!='null'",
        )
        .bind(id)
        .fetch_all(&db)
        .await
        .unwrap();
        assert_eq!(events, vec![r#"{"group_ids":["group"]}"#]);
    }
    assert_eq!(state(keep).await, (false, 1, 1, 1));
    assert_eq!(post(json!([parent])).await.1["data"]["failed"], 1);
}

#[tokio::test]
async fn deleting_a_shadow_leaves_its_parent_and_batch_revocation_stops_further_writes() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str().unwrap();
    let mut ids = account_batch_reset::seed(&app, token, &["A", "B", "C"]).await;
    sqlx::query("DELETE FROM account_scheduler_events WHERE event_type='account_changed'")
        .execute(&db)
        .await
        .unwrap();
    ids.sort_unstable();
    sqlx::query(
        "UPDATE upstream_accounts SET parent_account_id=?,quota_dimension='spark' WHERE id=?",
    )
    .bind(&ids[0])
    .bind(&ids[2])
    .execute(&db)
    .await
    .unwrap();
    let single_path = format!("admin/accounts/URN:UUID:{}", ids[2]);
    let (one, two) = tokio::join!(
        api(&app, "DELETE", &single_path, None, Some(token)),
        api(&app, "DELETE", &single_path, None, Some(token))
    );
    assert_eq!(one, two);
    assert_eq!(one.0, 200);
    let events: i64 =
        sqlx::query_scalar("SELECT count(*) FROM account_scheduler_events WHERE account_id=?")
            .bind(&ids[2])
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(events, 1);
    assert_eq!(
        api(
            &app,
            "GET",
            &format!("admin/accounts/{}", ids[0]),
            None,
            Some(token)
        )
        .await
        .0,
        200
    );
    sqlx::query("CREATE TRIGGER revoke_after_delete AFTER UPDATE OF deleted_at ON upstream_accounts BEGIN DELETE FROM admin_compliance_receipts; END").execute(&db).await.unwrap();
    let r = api(
        &app,
        "POST",
        BATCH,
        Some(json!({"account_ids":[ids[1],ids[0]]})),
        Some(token),
    )
    .await;
    assert_eq!(r.0, 423);
    let remain: Vec<String> =
        sqlx::query_scalar("SELECT id FROM upstream_accounts WHERE deleted_at IS NULL")
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(remain, ids[1..2]);
}

#[tokio::test]
async fn full_key_bulk_maintenance_stops_when_its_grant_changes() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str().unwrap();
    let mut ids = account_batch_reset::seed(&app, jwt, &["A", "B", "C"]).await;
    ids.sort_unstable();
    let restricted = issue_admin_key(
        &app,
        Some(jwt),
        json!({"rules":[{
        "permissions":["accounts.delete","accounts.recover"],"platforms":["anthropic"],
        "all_groups":true,"include_ungrouped":true,"account_types":["apikey"]}]}),
    )
    .await;
    let full = issue_admin_key(&app, Some(jwt), json!({"full_access":true})).await;
    let reset = "admin/accounts/batch-clear-error";
    let run = async |key: &str, path: &str, chosen: &[String]| {
        let req = Request::post(format!("/api/v1/{path}"))
            .header("x-api-key", key)
            .header("content-type", "application/json")
            .body(Body::from(json!({"account_ids":chosen}).to_string()))
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        (
            res.status().as_u16(),
            serde_json::from_slice::<Value>(&to_bytes(res.into_body(), 65536).await.unwrap())
                .unwrap(),
        )
    };
    for path in [reset, BATCH] {
        assert_eq!(run(&restricted, path, &ids).await.0, 403);
    }
    sqlx::query("UPDATE upstream_account_data SET status='error'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("CREATE TRIGGER disable_full_after_reset AFTER UPDATE OF status ON upstream_account_data
        BEGIN UPDATE scoped_admin_api_keys SET enabled=0 WHERE json_extract(policy,'$.full_access')=1; END").execute(&db).await.unwrap();
    assert_eq!(run(&full, reset, &ids).await.0, 401);
    let restored: Vec<String> =
        sqlx::query_scalar("SELECT account_id FROM upstream_account_data WHERE status='active'")
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(restored, ids[..1]);
    sqlx::query("DROP TRIGGER disable_full_after_reset")
        .execute(&db)
        .await
        .unwrap();
    let fresh = issue_admin_key(&app, Some(jwt), json!({"full_access":true})).await;
    let (code, result) = run(&fresh, reset, &ids[1..]).await;
    assert_eq!(code, 200);
    assert_eq!(
        result["data"],
        json!({"total":2,"success":2,"failed":0,"errors":null})
    );

    sqlx::query(
        "CREATE TRIGGER restrict_after_archive AFTER UPDATE OF deleted_at ON upstream_accounts
        BEGIN UPDATE scoped_admin_api_keys SET policy=(SELECT policy FROM scoped_admin_api_keys
        WHERE coalesce(json_extract(policy,'$.full_access'),0)=0 LIMIT 1)
        WHERE json_extract(policy,'$.full_access')=1; END",
    )
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(run(&fresh, BATCH, &ids).await.0, 403);
    let archived: Vec<String> =
        sqlx::query_scalar("SELECT id FROM upstream_accounts WHERE deleted_at IS NOT NULL")
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(archived, ids[..1]);
    sqlx::query("DROP TRIGGER restrict_after_archive")
        .execute(&db)
        .await
        .unwrap();
    let replacement = issue_admin_key(&app, Some(jwt), json!({"full_access":true})).await;
    let (code, result) = run(&replacement, BATCH, &ids).await;
    assert_eq!(code, 200);
    assert_eq!(result["data"]["success_ids"], json!(ids[1..]));
    assert_eq!(result["data"]["failed_ids"], json!(ids[..1]));
}
