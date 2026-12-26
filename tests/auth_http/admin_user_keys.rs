use super::*;

#[tokio::test]
async fn user_read_keys_project_directory_rows_and_authorize_only_read_routes() {
    let admin = uuid::Uuid::now_v7().to_string();
    let owner = uuid::Uuid::now_v7().to_string();
    let (_dir, app, db) = fixture_with_ids(&admin, &owner).await;
    let session = login(&app, &admin).await;
    let jwt = session["access_token"].as_str();
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE wallet_balances SET recharge_balance='7.00000000',bonus_balance='1.00000000',frozen_recharge_balance='2.00000000' WHERE user_id=?").bind(&owner).execute(&db).await.unwrap();
    let detail = format!("admin/users/{owner}");
    let list = format!("admin/users?search={owner}&include_subscriptions=true");
    for (permissions, balance, groups) in [
        (vec!["users.read"], false, false),
        (
            vec!["users.read", "users.balance.read", "groups.read"],
            true,
            true,
        ),
        (vec!["users.balance.read", "groups.read"], true, true),
    ] {
        let (status,key) = api(&app,"POST","admin/settings/admin-api-keys",Some(json!({"enabled":true,"name":"directory reader","policy":{"global_permissions":permissions}})),jwt).await;
        assert_eq!(status, 200);
        let call = |method: &str, path: &str| {
            let req = Request::builder()
                .method(method)
                .uri(format!("/api/v1/{path}"))
                .header("x-api-key", key["data"]["key"].as_str().unwrap())
                .body(Body::empty())
                .unwrap();
            app.clone().oneshot(req)
        };
        for path in [
            &detail,
            &list,
            &format!("{detail}/rpm-status"),
            &format!("{detail}/attributes"),
        ] {
            let res = call("GET", path).await.unwrap();
            if !permissions.contains(&"users.read") {
                assert_eq!(res.status(), 403);
                continue;
            }
            assert_eq!(res.status(), 200);
            let body: Value =
                serde_json::from_slice(&to_bytes(res.into_body(), 65536).await.unwrap()).unwrap();
            if path != &detail && path != &list {
                assert_eq!(body, api(&app, "GET", path, None, jwt).await.1);
                continue;
            }
            let user = if path == &list {
                assert_eq!(body["data"]["total"], 1);
                &body["data"]["items"][0]
            } else {
                &body["data"]
            };
            assert_eq!(user["id"], owner);
            assert_eq!(
                user.as_object().unwrap().len(),
                11 + usize::from(balance) * 3 + usize::from(groups) * 2
            );
            for field in [
                "email",
                "username",
                "role",
                "status",
                "concurrency",
                "rpm_limit",
                "last_active_at",
                "created_at",
                "updated_at",
                "deleted_at",
            ] {
                assert!(user.get(field).is_some());
            }
            assert!(user["deleted_at"].is_null());
            assert_eq!(user.get("balance").is_some(), balance);
            assert_eq!(user.get("allowed_groups").is_some(), groups);
            if balance {
                assert_eq!(user["balance"].as_f64(), Some(8.0));
                assert_eq!(
                    user["frozen_balance"].as_f64(),
                    Some(if path == &detail { 2.0 } else { 0.0 })
                );
            }
            assert!(user.get("inviter").is_none());
            assert!(user.get("subscriptions").is_none());
        }
        assert_eq!(
            call("PUT", &format!("{detail}/attributes"))
                .await
                .unwrap()
                .status(),
            403
        );
        assert_eq!(
            call("PUT", &format!("{detail}/inviter"))
                .await
                .unwrap()
                .status(),
            403
        );
        assert_eq!(
            call("GET", "admin/affiliates/users/lookup?purpose=inviter&q=x")
                .await
                .unwrap()
                .status(),
            403
        );
        assert_eq!(
            call("GET", "admin/users/archived").await.unwrap().status(),
            403
        );
    }
}

#[tokio::test]
async fn scoped_quota_keys_read_replace_and_reset_under_separate_permissions() {
    let admin = uuid::Uuid::now_v7().to_string();
    let owner = uuid::Uuid::now_v7().to_string();
    let (_dir, app, db) = fixture_with_ids(&admin, &owner).await;
    let session = login(&app, &admin).await;
    let jwt = session["access_token"].as_str();
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let keys = "admin/settings/admin-api-keys";
    let mut issued = Vec::new();
    for permission in ["users.quotas.read", "users.quotas.write", "users.read"] {
        let (status,body) = api(&app,"POST",keys,Some(json!({"name":permission,"enabled":true,"policy":{"global_permissions":[permission]}})),jwt).await;
        assert_eq!(status, 200);
        issued.push(body["data"].clone());
    }
    let path = format!("admin/users/{owner}/platform-quotas");
    let call = |index: usize, method: &str, suffix: &str, data: Value| {
        let request = Request::builder()
            .method(method)
            .uri(format!("/api/v1/{path}{suffix}"))
            .header("x-api-key", issued[index]["key"].as_str().unwrap())
            .header("content-type", "application/json")
            .body(Body::from(data.to_string()))
            .unwrap();
        app.clone().oneshot(request)
    };
    let save = json!({"quotas":[{"platform":"openai","daily_limit_points":"4.5"}]});
    let reset = json!({"platform":"openai","window":"daily"});
    for i in [0, 2] {
        assert_eq!(
            call(i, "PUT", "", save.clone()).await.unwrap().status(),
            403
        );
        assert_eq!(
            call(i, "POST", "/reset", reset.clone())
                .await
                .unwrap()
                .status(),
            403
        );
    }
    for i in [1, 2] {
        assert_eq!(call(i, "GET", "", Value::Null).await.unwrap().status(), 403);
    }
    assert_eq!(call(1, "PUT", "", save).await.unwrap().status(), 200);
    sqlx::query(
        "UPDATE user_platform_quotas SET daily_usage_usd='2', weekly_usage_usd='3' WHERE user_id=?",
    )
    .bind(&owner)
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(
        call(1, "POST", "/reset", reset.clone())
            .await
            .unwrap()
            .status(),
        200
    );
    let read = call(0, "GET", "", Value::Null).await.unwrap();
    assert_eq!(read.status(), 200);
    let body: Value =
        serde_json::from_slice(&to_bytes(read.into_body(), 65536).await.unwrap()).unwrap();
    assert_eq!(body, api(&app, "GET", &path, None, jwt).await.1);
    let quota = &body["data"]["platform_quotas"][0];
    assert_eq!(quota["daily_limit_points"], 4.5);
    assert_eq!(quota["daily_usage_points"], 0);
    assert_eq!(quota["weekly_usage_points"], 3);
    assert!(quota["daily_window_start"].is_string());
    let revoke = format!("{keys}/{}", issued[1]["item"]["id"].as_str().unwrap());
    assert_eq!(api(&app, "DELETE", &revoke, None, jwt).await.0, 200);
    assert_eq!(
        call(1, "POST", "/reset", reset).await.unwrap().status(),
        401
    );
}

#[tokio::test]
async fn platform_quota_edits_preserve_usage_and_reset_one_window() {
    let admin = uuid::Uuid::now_v7().to_string();
    let owner = uuid::Uuid::now_v7().to_string();
    let (_dir, app, db) = fixture_with_ids(&admin, &owner).await;
    let auth = login(&app, &admin).await;
    let jwt = auth["access_token"].as_str();
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let path = format!("admin/users/{owner}/platform-quotas");
    let edit = |rows| api(&app, "PUT", &path, Some(json!({"quotas":rows})), jwt);
    assert_eq!(
        edit(json!([{"platform":"gemini","daily_limit_points":"0"}]))
            .await
            .0,
        400
    );
    let payload = json!([{"platform":"openai","daily_limit_points":"0","weekly_limit_usd":3}]);
    assert_eq!(edit(payload.clone()).await.0, 200);
    sqlx::query("UPDATE user_platform_quotas SET daily_usage_usd='2',weekly_usage_usd='3'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        edit(payload.clone()).await.1["data"]["platform_quotas"][0]["daily_usage_points"],
        2
    );
    assert_eq!(
        edit(json!([{"platform":"openai","daily_limit_usd":0,"daily_limit_points":null}]))
            .await
            .0,
        400
    );
    let reset = api(
        &app,
        "POST",
        &format!("{path}/reset"),
        Some(json!({"platform":"openai","window":"daily"})),
        jwt,
    )
    .await;
    assert_eq!(reset.0, 200);
    let row = &reset.1["data"]["platform_quotas"][0];
    assert_eq!(row["daily_usage_points"], 0);
    assert_eq!(row["weekly_usage_points"], 3);
    assert!(row["daily_window_start"].is_string());
    assert_eq!(
        edit(json!([])).await.1["data"]["platform_quotas"],
        json!([])
    );
    assert_eq!(
        edit(payload).await.1["data"]["platform_quotas"][0]["weekly_usage_points"],
        0
    );
}

#[tokio::test]
async fn user_rpm_status_reads_primary_groups_and_current_minute_only() {
    let admin = uuid::Uuid::now_v7().to_string();
    let owner = uuid::Uuid::now_v7().to_string();
    let (_dir, app, db) = fixture_with_ids(&admin, &owner).await;
    let operator = login_only(&app, &admin).await;
    let normal = login(&app, &owner).await;
    let path = format!("admin/users/{owner}/rpm-status");
    let jwt = operator["access_token"].as_str();
    for (token, status) in [(None, 401), (normal["access_token"].as_str(), 403)] {
        assert_eq!(api(&app, "GET", &path, None, token).await.0, status);
    }
    assert_eq!(
        api(&app, "GET", "admin/users/bad/rpm-status", None, jwt)
            .await
            .0,
        400
    );
    let (_, empty) = api(&app, "GET", &path, None, jwt).await;
    assert_eq!(
        empty["data"],
        json!({"user_rpm_limit":0,"user_rpm_used":0,"per_group":null})
    );
    for group in ["alpha", "beta", "secondary"] {
        sqlx::query("INSERT INTO groups(platform,id,name,config) VALUES('openai',?,?,json_object('rpm_limit',8))")
            .bind(group)
            .bind(group)
            .execute(&db)
            .await
            .unwrap();
    }
    for (id, group) in [
        ("0", "secondary"),
        ("1001", "alpha"),
        ("1002", "alpha"),
        ("1003", "beta"),
    ] {
        sqlx::query("INSERT INTO personal_keys(id,user_id,name,group_id,ordered_groups,status,lookup,envelope,policy,created_at,updated_at) VALUES(?,?,'example',?,json_array('secondary'),'disabled',randomblob(32),randomblob(41),'{}','now','now')")
            .bind(id).bind(&owner).bind(group).execute(&db).await.unwrap();
    }
    sqlx::query(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<997)
        INSERT INTO personal_keys(id,user_id,name,lookup,envelope,policy,created_at,updated_at)
        SELECT 'z'||i,?,'none',randomblob(32),randomblob(41),'{}','now','now' FROM n",
    )
    .bind(&owner)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO user_group_overrides(user_id,group_id,rpm_override) VALUES(?,'beta',0)",
    )
    .bind(&owner)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("UPDATE users SET rpm_limit=20 WHERE id=?")
        .bind(&owner)
        .execute(&db)
        .await
        .unwrap();
    // A read may straddle midnight or any other minute boundary. Only assert
    // the active-bucket counts if the fixture and response share the same minute.
    loop {
        let minute: i64 = sqlx::query_scalar("SELECT unixepoch()/60")
            .fetch_one(&db)
            .await
            .unwrap();
        sqlx::query(
            "INSERT OR REPLACE INTO gateway_rpm(user_id,scope,minute,requests)
            VALUES(?1,'',?2,4),(?1,'alpha',?2,3),(?1,'beta',?2-1,9)",
        )
        .bind(&owner)
        .bind(minute)
        .execute(&db)
        .await
        .unwrap();
        let (status, got) = api(&app, "GET", &path, None, jwt).await;
        assert_eq!(status, 200);
        let after: i64 = sqlx::query_scalar("SELECT unixepoch()/60")
            .fetch_one(&db)
            .await
            .unwrap();
        if after == minute {
            assert_eq!(
                got["data"],
                json!({"user_rpm_limit":20,"user_rpm_used":4,"per_group":[
                {"group_id":"alpha","group_name":"alpha","used":3,"limit":8,"source":"group"},
                {"group_id":"beta","group_name":"beta","used":0,"limit":0,"source":"override"}]})
            );
            break;
        }
    }
    sqlx::query("UPDATE users SET deleted_at=updated_at WHERE id=?")
        .bind(&owner)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(&app, "GET", &path, None, jwt).await.1["reason"],
        "USER_NOT_FOUND"
    );
}

#[tokio::test]
async fn admin_replaces_ordered_key_groups_and_preserves_grants_on_clear() {
    let admin = uuid::Uuid::now_v7().to_string();
    let owner = uuid::Uuid::now_v7().to_string();
    let (_dir, app, db) = fixture_with_ids(&admin, &owner).await;
    let op = login(&app, &admin).await;
    let user = login(&app, &owner).await;
    let jwt = op["access_token"].as_str();
    let member = user["access_token"].as_str();
    let first = uuid::Uuid::now_v7().to_string();
    let second = uuid::Uuid::now_v7().to_string();
    let sub = uuid::Uuid::now_v7().to_string();
    for (id, exclusive, kind) in [
        (&first, true, "standard"),
        (&second, false, "standard"),
        (&sub, false, "subscription"),
    ] {
        sqlx::query("INSERT INTO groups(platform,id,name,is_exclusive,subscription_type) VALUES('openai',?,?,?,?)")
            .bind(id)
            .bind(id)
            .bind(exclusive)
            .bind(kind)
            .execute(&db)
            .await
            .unwrap();
    }
    let created = api(&app, "POST", "keys", Some(json!({"name":"sample"})), member)
        .await
        .1;
    let id = created["data"]["id"].as_str().unwrap();
    let path = format!("admin/api-keys/{id}");
    let body = json!({"group_ids":[first,second,first]});
    assert_eq!(
        api(&app, "PUT", &path, Some(body.clone()), member).await.0,
        403
    );
    sqlx::query("UPDATE personal_keys SET usage_5h='4',window_5h_us=1 WHERE id=?")
        .bind(id)
        .execute(&db)
        .await
        .unwrap();
    let denied = api(
        &app,
        "PUT",
        &path,
        Some(json!({"group_ids":[first,sub],"reset_rate_limit_usage":true})),
        jwt,
    )
    .await;
    assert_eq!(denied.0, 400);
    assert_eq!(denied.1["reason"], "SUBSCRIPTION_REQUIRED");
    let reset: (String, Option<i64>) =
        sqlx::query_as("SELECT usage_5h,window_5h_us FROM personal_keys WHERE id=?")
            .bind(id)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(reset, ("0".into(), None));
    let count = || {
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM user_allowed_groups WHERE user_id=? AND group_id=?",
        )
        .bind(&owner)
        .bind(&first)
        .fetch_one(&db)
    };
    assert_eq!(count().await.unwrap(), 0);
    let (status, saved) = api(&app, "PUT", &path, Some(body), jwt).await;
    assert_eq!(status, 200);
    assert_eq!(saved["data"]["granted_group_id"], first);
    assert_eq!(
        saved["data"]["api_key"]["group_ids"],
        json!([first, second])
    );
    assert_eq!(
        api(&app, "PUT", &path, Some(json!({"group_id":second})), jwt)
            .await
            .0,
        200
    );
    let personal = format!("keys/{id}");
    let row = api(&app, "GET", &personal, None, member).await.1;
    assert_eq!(row["data"]["group_id"], second);
    assert_eq!(row["data"]["group_ids"], json!([first, second]));
    assert_eq!(
        api(&app, "PUT", &path, Some(json!({"group_ids":[]})), jwt)
            .await
            .0,
        200
    );
    let row = api(&app, "GET", &personal, None, member).await.1;
    assert!(row["data"]["group_id"].is_null() && row["data"]["group_ids"].is_null());
    assert_eq!(count().await.unwrap(), 1);
}

#[tokio::test]
async fn admin_lists_only_the_requested_owners_live_keys() {
    let admin = uuid::Uuid::now_v7().to_string();
    let owner = uuid::Uuid::now_v7().to_string();
    let (_dir, app, _) = fixture_with_ids(&admin, &owner).await;
    let operator = login_only(&app, &admin).await;
    let ordinary = login(&app, &owner).await;
    let jwt = operator["access_token"].as_str();
    let member = ordinary["access_token"].as_str();
    let path = format!("admin/users/{owner}/api-keys");
    for (token, status) in [(None, 401), (member, 403)] {
        assert_eq!(api(&app, "GET", &path, None, token).await.0, status);
    }
    let mut ids = Vec::new();
    for (token, name) in [
        (member, "A"),
        (member, "B"),
        (member, "removed"),
        (jwt, "private"),
    ] {
        let (status, result) = api(&app, "POST", "keys", Some(json!({"name":name})), token).await;
        assert_eq!(status, 200);
        ids.push(result["data"]["id"].as_str().unwrap().to_owned());
    }
    assert_eq!(
        api(&app, "DELETE", &format!("keys/{}", ids[2]), None, member)
            .await
            .0,
        200
    );
    let (code, res) = api(
        &app,
        "GET",
        &format!("{path}?limit=1&page=2&sort_by=name&sort_order=asc&search=private"),
        None,
        jwt,
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(res["data"]["total"], 2);
    assert_eq!(res["data"]["pages"], 2);
    let row = &res["data"]["items"][0];
    assert_eq!(row["id"], ids[1]);
    assert_eq!(row["user_id"], owner);
    let own = api(&app, "GET", &format!("keys/{}", ids[1]), None, member)
        .await
        .1;
    assert!(row["key"].is_string() && row["key"] == own["data"]["key"]);
    let absent = format!("admin/users/{}/api-keys", uuid::Uuid::now_v7());
    assert_eq!(
        api(&app, "GET", &absent, None, jwt).await.1["data"]["items"],
        json!([])
    );
    assert_eq!(
        api(&app, "GET", "admin/users/invalid/api-keys", None, jwt)
            .await
            .0,
        400
    );
}
