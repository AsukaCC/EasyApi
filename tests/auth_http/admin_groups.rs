use super::*;

#[tokio::test]
async fn group_key_directory_matches_secondary_membership_but_projects_primary_only() {
    let (_dir, app, db) = fixture().await;
    let primary = "00000000-0000-7000-8000-000000000001";
    let secondary = uuid::Uuid::now_v7().to_string();
    let path = format!("admin/groups/{secondary}/api-keys");
    let user = login(&app, "b").await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    assert_eq!(api(&app, "GET", &path, None, None).await.0, 401);
    assert_eq!(
        api(&app, "GET", &path, None, user["access_token"].as_str())
            .await
            .0,
        403
    );
    assert_eq!(
        api(&app, "GET", "admin/groups/invalid/api-keys", None, token)
            .await
            .0,
        400
    );
    assert_eq!(
        api(&app, "GET", &path, None, token).await.1["data"],
        json!({"items":[],"total":0,"page":1,"page_size":20,"pages":1})
    );
    sqlx::query("INSERT INTO groups(id,name) VALUES(?,'secondary')")
        .bind(&secondary)
        .execute(&db)
        .await
        .unwrap();
    for (name, auth) in [("first", &user), ("second", &admin), ("archived", &user)] {
        let (status, key) = api(
            &app,
            "POST",
            "keys",
            Some(json!({"name":name,"group_id":primary})),
            auth["access_token"].as_str(),
        )
        .await;
        assert_eq!(status, 200);
        let id = key["data"]["id"].as_str().unwrap();
        sqlx::query("UPDATE personal_keys SET ordered_groups=? WHERE id=?")
            .bind(json!([&secondary, primary]).to_string())
            .bind(id)
            .execute(&db)
            .await
            .unwrap();
        if name == "archived" {
            assert_eq!(
                api(
                    &app,
                    "DELETE",
                    &format!("keys/{id}"),
                    None,
                    auth["access_token"].as_str()
                )
                .await
                .0,
                200
            );
        }
    }
    let (status, body) = api(
        &app,
        "GET",
        &format!("{path}?limit=1&sort_order=asc&search=absent"),
        None,
        token,
    )
    .await;
    assert_eq!(status, 200);
    let page = &body["data"];
    assert_eq!(page["total"], 2);
    assert_eq!(page["pages"], 2);
    let key = &page["items"][0];
    assert_eq!(key["name"], "second");
    assert_eq!(key["group_ids"], json!([primary]));
    assert!(key.get("group").is_none());
    assert_eq!(key["user"]["email"], "a@example.test");
    assert!(key["user"].get("notes").is_none());
    assert_eq!(
        api(
            &app,
            "GET",
            &format!("{path}?page=2&page_size=1"),
            None,
            token
        )
        .await
        .1["data"]["items"][0]["name"],
        "first"
    );
}

#[tokio::test]
async fn capacity_summary_tracks_schedulable_shared_accounts_and_empty_active_groups() {
    let (_dir, app, db) = fixture().await;
    let path = "admin/groups/capacity-summary";
    let ordinary = login(&app, "b").await;
    assert_eq!(api(&app, "GET", path, None, None).await.0, 401);
    assert_eq!(
        api(&app, "GET", path, None, ordinary["access_token"].as_str())
            .await
            .0,
        403
    );
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    let original: String = sqlx::query_scalar("SELECT id FROM groups")
        .fetch_one(&db)
        .await
        .unwrap();
    sqlx::raw_sql("INSERT INTO groups(id,name,sort_order,status,platform) VALUES ('first','first',-5,'active','openai'),('last','last',20,'active','openai'),('off','off',30,'disabled','openai')").execute(&db).await.unwrap();
    let (_,created)=api(&app,"POST","admin/accounts/data",Some(json!({"skip_default_group_bind":true,"data":{"proxies":[],"accounts":[{"name":"capacity","type":"apikey","platform":"openai","concurrency":7,"credentials":{"api_key":"synthetic-capacity"},"extra":{"max_sessions":" 3 ","base_rpm":23.8}}]}})),token).await;
    assert_eq!(created["data"]["account_created"], 1, "{created}");
    sqlx::query("INSERT INTO upstream_account_groups(account_id,group_id) SELECT a.id,g.id FROM upstream_accounts a CROSS JOIN groups g WHERE g.id<>'last'").execute(&db).await.unwrap();
    let expected = |id: &str, c, s, r| json!({"group_id":id,"concurrency_used":0,"concurrency_max":c,"sessions_used":0,"sessions_max":s,"rpm_used":0,"rpm_max":r});
    let read = || api(&app, "GET", path, None, token);
    assert_eq!(
        read().await.1["data"],
        json!([
            expected("first", 7, 3, 23),
            expected(&original, 7, 3, 23),
            expected("last", 0, 0, 0)
        ])
    );
    let empty = json!([
        expected("first", 0, 0, 0),
        expected(&original, 0, 0, 0),
        expected("last", 0, 0, 0)
    ]);
    for column in [
        "temp_unschedulable_until",
        "rate_limit_reset_at",
        "overload_until",
    ] {
        sqlx::query(&format!(
            "UPDATE upstream_account_data SET {column}=unixepoch()+90"
        ))
        .execute(&db)
        .await
        .unwrap();
        assert_eq!(read().await.1["data"], empty);
        sqlx::query(&format!("UPDATE upstream_account_data SET {column}=NULL"))
            .execute(&db)
            .await
            .unwrap();
    }
    sqlx::query("UPDATE upstream_account_data SET expires_at=1,auto_pause=1")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(read().await.1["data"], empty);
    sqlx::query("UPDATE upstream_account_data SET auto_pause=0")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(read().await.1["data"][0], expected("first", 7, 3, 23));
    sqlx::query("UPDATE upstream_account_data SET schedulable=0")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(read().await.1["data"], empty);
}

#[tokio::test]
async fn live_capability_requires_admin_and_reports_the_server_environment() {
    let (_dir, app, _db) = fixture().await;
    let path = "admin/groups/live-capability";
    assert_eq!(api(&app, "GET", path, None, None).await.0, 401);
    let ordinary = login(&app, "b").await;
    assert_eq!(
        api(&app, "GET", path, None, ordinary["access_token"].as_str())
            .await
            .0,
        403
    );
    let admin = login(&app, "a").await;
    let (status, body) = api(&app, "GET", path, None, admin["access_token"].as_str()).await;
    assert_eq!(status, 200);
    let data = &body["data"];
    if data["supported"].as_bool().unwrap() {
        assert_eq!(data, &json!({"supported":true}));
    } else {
        assert!(!data["reason"].as_str().unwrap().is_empty());
    }
    #[cfg(not(target_os = "macos"))]
    assert_eq!(
        data,
        &json!({"supported":false,"reason":"live attestation is only supported when EasySub2api runs on macOS; Windows support is not implemented yet"})
    );
}

#[tokio::test]
async fn dynamic_rate_summary_preserves_rule_order_and_legacy_metadata() {
    let (_dir, app, db) = fixture().await;
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let id: String = sqlx::query_scalar("SELECT id FROM groups")
        .fetch_one(&db)
        .await
        .unwrap();
    let path = format!("admin/groups/{id}/dynamic-rate-usage");
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    let ordinary = login(&app, "b").await;
    assert_eq!(api(&app, "GET", &path, None, None).await.0, 401);
    assert_eq!(
        api(&app, "GET", &path, None, ordinary["access_token"].as_str())
            .await
            .0,
        403
    );
    assert_eq!(
        api(
            &app,
            "GET",
            "admin/groups/bad/dynamic-rate-usage",
            None,
            token
        )
        .await
        .0,
        400
    );
    assert_eq!(
        api(&app, "GET", &path, None, token).await.1["data"],
        json!([])
    );
    let rules = json!([
        {"id":"current","enabled":false,"name":"Current","start_at":"2020-01-01T8:00:00,00120+08:00","end_at":"2099-05-01T00:00:00Z","multiplier":0.75,"shared_quota_amount":2.123456785},
        {"id":"old","enabled":true,"levels":[2],"start_at":"2020-01-01T00:00:00Z","end_at":"2021-01-01T00:00:00Z","personal_quota_amount":3,"shared_quota_amount":5},
        {"id":"daily","enabled":true,"timezone":"Asia/Shanghai"},
        {"id":"invalid","enabled":true,"start_at":"2021-01-01T00:00:00Z","end_at":"2020-01-01T00:00:00Z"},
        {"id":"future","enabled":true,"start_at":"2098-01-01T00:00:00Z","end_at":"2099-01-01T00:00:00Z"},
        {"id":"past","enabled":false,"start_at":"2019-01-01T00:00:00Z","end_at":"2020-01-01T00:00:00Z"}
    ]);
    sqlx::query("UPDATE groups SET config=? WHERE id=?")
        .bind(json!({"dynamic_rate_rules":rules}).to_string())
        .bind(&id)
        .execute(&db)
        .await
        .unwrap();
    let (status, res) = api(&app, "GET", &path, None, token).await;
    assert_eq!(status, 200);
    let data = res["data"].as_array().unwrap();
    assert_eq!(
        data[0],
        json!({"rule_id":"current","rule_name":"Current","status":"active","start_at":"2020-01-01T00:00:00.0012Z","end_at":"2099-05-01T00:00:00Z","discount_coefficient":0.75,"personal_quota_amount":2.12345679,"shared_quota_amount":0,"shared_used_amount":0,"shared_remaining_amount":null,"usage_scope":"per_user"})
    );
    assert_eq!(
        data.iter()
            .map(|v| v["status"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "active",
            "legacy",
            "legacy",
            "invalid",
            "not_started",
            "expired"
        ]
    );
    assert_eq!(data[1]["end_at"], "2021-01-01T00:00:00Z");
    assert_eq!(data[1]["personal_quota_amount"], 3);
    assert_eq!(data[2]["discount_coefficient"], 1);
    assert_eq!(data[3]["start_at"], "");
    let detail = api(&app, "GET", &format!("admin/groups/{id}"), None, token)
        .await
        .1;
    let projected = &detail["data"]["dynamic_rate_rules"][0];
    assert_eq!(projected["personal_quota_amount"], json!(2.123456785));
    assert_eq!(projected["shared_quota_amount"], 0);
    assert_eq!(projected["discount_coefficient"], json!(0.75));
    assert_eq!(detail["data"]["dynamic_rate_rules"][1]["id"], "old");
    assert!(
        detail["data"]["dynamic_rate_rules"][1]
            .get("levels")
            .is_none()
    );
    sqlx::query("UPDATE installation SET native_dispatch=0")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "GET", &path, None, token).await.0, 503);
    sqlx::query("UPDATE groups SET deleted_at=unixepoch() WHERE id=?")
        .bind(id)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(&app, "GET", &path, None, token).await.1["reason"],
        "GROUP_NOT_FOUND"
    );
}

#[tokio::test]
async fn retired_group_rate_writes_validate_then_preserve_existing_overrides() {
    let (_dir, app, db) = fixture().await;
    let id: String = sqlx::query_scalar("SELECT id FROM groups")
        .fetch_one(&db)
        .await
        .unwrap();
    let path = format!("admin/groups/{id}/rate-multipliers");
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    let user = login(&app, "b").await;
    sqlx::query("INSERT INTO user_group_overrides VALUES('b',?,1234,17)")
        .bind(&id)
        .execute(&db)
        .await
        .unwrap();
    let valid = json!({"entries":[{"user_id":"b","rate_multiplier":2}]});
    let retired = (
        400,
        json!({"code":400,"reason":"USER_GROUP_RATE_DEPRECATED","message":"user group rate overrides are retired; assign a user level rule instead"}),
    );
    for method in ["PUT", "DELETE"] {
        assert_eq!(
            api(&app, method, &path, Some(valid.clone()), None).await.0,
            401
        );
        assert_eq!(
            api(
                &app,
                method,
                &path,
                Some(valid.clone()),
                user["access_token"].as_str()
            )
            .await
            .0,
            403
        );
        assert_eq!(
            api(
                &app,
                method,
                "admin/groups/bad/rate-multipliers",
                Some(json!({})),
                token
            )
            .await
            .1["message"],
            "Invalid group ID"
        );
        assert_eq!(
            api(&app, method, &path, Some(valid.clone()), token).await,
            retired
        );
    }
    assert_eq!(
        api(&app, "PUT", &path, Some(json!({"entries":[]})), token).await,
        retired
    );
    for body in [
        json!({}),
        json!({"entries":null}),
        json!({"entries":[{"rate_multiplier":"2"}]}),
    ] {
        let (status, error) = api(&app, "PUT", &path, Some(body), token).await;
        assert_eq!(status, 400);
        assert!(
            error["message"]
                .as_str()
                .unwrap()
                .starts_with("Invalid request: ")
        );
        assert!(error.get("reason").is_none());
    }
    assert_eq!(
        sqlx::query_as::<_, (i64, i64)>(
            "SELECT rate_units,rpm_override FROM user_group_overrides WHERE group_id=?"
        )
        .bind(id)
        .fetch_one(&db)
        .await
        .unwrap(),
        (1234, 17)
    );
}

#[tokio::test]
async fn rpm_overrides_replace_only_the_group_rpm_column_atomically() {
    let a = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
    let b = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
    let (_dir, app, db) = fixture_with_ids(a, b).await;
    let group: String = sqlx::query_scalar("SELECT id FROM groups")
        .fetch_one(&db)
        .await
        .unwrap();
    let rates = format!("admin/groups/{group}/rate-multipliers");
    let rpm = format!("admin/groups/{group}/rpm-overrides");
    let admin = login(&app, a).await;
    let token = admin["access_token"].as_str();
    let ordinary = login(&app, b).await;
    let empty = json!({"entries":[]});
    assert_eq!(api(&app, "GET", &rates, None, None).await.0, 401);
    for method in ["PUT", "DELETE"] {
        assert_eq!(
            api(
                &app,
                method,
                &rpm,
                Some(empty.clone()),
                ordinary["access_token"].as_str()
            )
            .await
            .0,
            403
        );
    }
    assert_eq!(api(&app, "GET", &rates, None, token).await.0, 503);
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO user_group_overrides VALUES(?,?,1234,9)")
        .bind(a)
        .bind(&group)
        .execute(&db)
        .await
        .unwrap();
    let update = json!({"entries":[{"user_id":b,"rpm_override":7},{"user_id":b,"rpm_override":0}]});
    assert_eq!(api(&app, "PUT", &rpm, Some(update), token).await.0, 200);
    let list = api(&app, "GET", &rates, None, token).await.1["data"].clone();
    assert_eq!(
        list,
        json!([
            {"user_id":a,"user_name":"","user_notes":"","user_email":format!("{a}@example.test"),"user_status":"active","rate_multiplier":0.1234},
            {"user_id":b,"user_name":"","user_notes":"","user_email":format!("{b}@example.test"),"user_status":"active","rpm_override":0}
        ])
    );
    let alias = b.to_ascii_uppercase();
    for entries in [
        json!([{"user_id":b,"rpm_override":0},{"user_id":alias,"rpm_override":null}]),
        json!([{"user_id":b,"rpm_override":null},{"user_id":alias,"rpm_override":0}]),
    ] {
        assert_eq!(
            api(&app, "PUT", &rpm, Some(json!({"entries":entries})), token)
                .await
                .0,
            200
        );
        assert_eq!(api(&app, "GET", &rates, None, token).await.1["data"], list);
    }
    let duplicate =
        json!({"entries":[{"user_id":b,"rpm_override":7},{"user_id":alias,"rpm_override":9}]});
    assert_eq!(api(&app, "PUT", &rpm, Some(duplicate), token).await.0, 500);
    assert_eq!(api(&app, "GET", &rates, None, token).await.1["data"], list);
    let invalid = json!({"entries":[{"user_id":b,"rpm_override":-1}]});
    assert_eq!(
        api(&app, "PUT", &rpm, Some(invalid), token).await.1["reason"],
        "INVALID_RPM_OVERRIDE"
    );
    let unknown = json!({"entries":[{"user_id":uuid::Uuid::now_v7(),"rpm_override":4}]});
    assert_eq!(api(&app, "PUT", &rpm, Some(unknown), token).await.0, 500);
    assert_eq!(api(&app, "GET", &rates, None, token).await.1["data"], list);
    assert_eq!(api(&app, "DELETE", &rpm, None, token).await.0, 200);
    assert_eq!(
        api(&app, "GET", &rates, None, token).await.1["data"],
        json!([list[0]])
    );
}

#[tokio::test]
async fn group_override_writes_require_full_management_key() {
    let (_dir, app, db) = fixture().await;
    let group: String = sqlx::query_scalar("SELECT id FROM groups")
        .fetch_one(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let admin = login(&app, "a").await;
    for (policy, full) in [
        (json!({"global_permissions":["groups.read"]}), false),
        (json!({"full_access":true}), true),
    ] {
        let key = issue_admin_key(&app, admin["access_token"].as_str(), policy).await;
        for (endpoint, expected) in [("rpm-overrides", 200), ("rate-multipliers", 400)] {
            for method in ["PUT", "DELETE"] {
                let request = Request::builder()
                    .method(method)
                    .uri(format!("/api/v1/admin/groups/{group}/{endpoint}"))
                    .header("x-api-key", &key)
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"entries":[]}"#))
                    .unwrap();
                let reply = app.clone().oneshot(request).await.unwrap();
                assert_eq!(reply.status().as_u16(), if full { expected } else { 403 });
                if full && endpoint == "rate-multipliers" {
                    let body: Value =
                        serde_json::from_slice(&to_bytes(reply.into_body(), 4096).await.unwrap())
                            .unwrap();
                    assert_eq!(body["reason"], "USER_GROUP_RATE_DEPRECATED");
                }
            }
        }
    }
}

#[tokio::test]
async fn group_usage_summary_counts_paid_cost_on_the_correct_side_of_the_rollup_boundary() {
    let (_dir, app, db) = fixture().await;
    let path = "admin/groups/usage-summary";
    let admin = login(&app, "a").await;
    let ordinary = login(&app, "b").await;
    let token = admin["access_token"].as_str();
    assert_eq!(api(&app, "GET", path, None, None).await.0, 401);
    assert_eq!(
        api(&app, "GET", path, None, ordinary["access_token"].as_str())
            .await
            .0,
        403
    );
    let gid: String = sqlx::query_scalar("SELECT id FROM groups")
        .fetch_one(&db)
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO installation(singleton,native_dispatch) VALUES(1,0);
        INSERT INTO legacy_usage_manifest VALUES(1,'old',2,0,1,'0','0','0');",
    )
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(api(&app, "GET", path, None, token).await.0, 503);
    let zone = chrono_tz::Asia::Shanghai;
    let today = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now())
        .with_timezone(&zone)
        .date_naive();
    let yesterday = today.pred_opt().unwrap();
    let boundary = today
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_local_timezone(zone)
        .unwrap()
        .timestamp_micros();
    sqlx::query("INSERT INTO legacy_group_rollup_state VALUES(1,'old',?,0,'Asia/Shanghai')")
        .bind(today.to_string())
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_group_daily_rollups VALUES(?,?,?)")
        .bind(yesterday.to_string())
        .bind(&gid)
        .bind("2.5000000001")
        .execute(&db)
        .await
        .unwrap();
    for us in [-1, boundary - 1, boundary] {
        sqlx::query(r#"INSERT INTO legacy_usage_history(id,user_id,group_id,measured_us,raw_model,raw_kind,raw_stream,hide_old_test,doc) VALUES(?,'a',?,?,'f',1,0,1,'{"total_cost":100,"actual_cost":1.25}')"#)
            .bind(us.to_string()).bind(&gid).bind(us).execute(&db).await.unwrap();
    }
    let summary = api(&app, "GET", path, None, token).await;
    assert_eq!(summary.0, 200);
    assert_eq!(
        summary.1["data"],
        json!([{"group_id":gid,"total_cost":3.7500000001,"today_cost":1.25,"yesterday_cost":2.5000000001}])
    );
    sqlx::query("UPDATE legacy_group_rollup_state SET timezone_name='UTC'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(&app, "GET", path, None, token).await.1["data"],
        json!([{"group_id":gid,"total_cost":2.5,"today_cost":1.25,"yesterday_cost":1.25}])
    );
    // Locally published day sums can exceed the precision of a single PG usage row.
    sqlx::query("UPDATE native_group_rollup_state SET closed_before=?,retained_us=0,timezone_name='Asia/Shanghai'")
        .bind(today.to_string()).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO native_group_daily_rollups VALUES(?,?,?)")
        .bind(yesterday.to_string())
        .bind(&gid)
        .bind("10000000000.0000000001")
        .execute(&db)
        .await
        .unwrap();
    let result = api(&app, "GET", path, None, token).await;
    assert_eq!(result.0, 200);
    let row = &result.1["data"][0];
    assert_eq!(row["total_cost"].to_string(), "10000000002.5000000001");
    assert_eq!(row["yesterday_cost"].to_string(), "10000000001.2500000001");

    let stats = format!("admin/groups/{gid}/stats");
    let discounts = format!("admin/groups/{gid}/dynamic-rate-usage");
    for (policy, expected) in [
        (json!({"full_access":true}), 200),
        (
            json!({"global_permissions":["groups.read","dashboard.read"]}),
            403,
        ),
    ] {
        let key = issue_admin_key(&app, token, policy).await;
        for endpoint in [path, &stats, &discounts] {
            let req = Request::get(format!("/api/v1/{endpoint}"))
                .header("x-api-key", &key)
                .body(Body::empty())
                .unwrap();
            let reply = app.clone().oneshot(req).await.unwrap();
            assert_eq!(reply.status().as_u16(), expected);
            if expected == 200 {
                let data: Value =
                    serde_json::from_slice(&to_bytes(reply.into_body(), 4096).await.unwrap())
                        .unwrap();
                assert_eq!(data, api(&app, "GET", endpoint, None, token).await.1);
            }
        }
    }
}

#[tokio::test]
async fn group_stats_preserve_historical_cost_after_key_deletion() {
    let (_dir, app, db) = fixture().await;
    let group: String = sqlx::query_scalar("SELECT id FROM groups")
        .fetch_one(&db)
        .await
        .unwrap();
    let path = format!("admin/groups/{group}/stats");
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    let ordinary = login(&app, "b").await;
    assert_eq!(api(&app, "GET", &path, None, None).await.0, 401);
    assert_eq!(
        api(&app, "GET", &path, None, ordinary["access_token"].as_str())
            .await
            .0,
        403
    );
    assert_eq!(
        api(&app, "GET", "admin/groups/invalid/stats", None, token)
            .await
            .0,
        400
    );
    assert_eq!(api(&app, "GET", &path, None, token).await.0, 503);
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1);
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('acc','stats','anthropic','apikey');")
        .execute(&db).await.unwrap();
    let expected = |keys, active, requests, cost: Value| json!({"total_api_keys":keys,"active_api_keys":active,"total_requests":requests,"total_cost":cost});
    assert_eq!(
        api(&app, "GET", &path, None, token).await.1["data"],
        expected(0, 0, 0, json!(0))
    );
    sqlx::query("INSERT INTO personal_keys(id,user_id,group_id,name,status,lookup,envelope,policy,created_at,updated_at)
        SELECT status,'b',?,status,status,randomblob(32),zeroblob(50),'{}','then','then'
        FROM (SELECT 'active' status UNION ALL SELECT 'disabled' UNION ALL SELECT 'archived')")
        .bind(&group).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO message_calls(id,user_id,key_id,account_id,group_id,request_tag,payload_tag,explicit_id,model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,measured_us,input_tokens,output_tokens,base_cost,actual_cost)
        SELECT id,'b',id,'acc',group_id,randomblob(32),zeroblob(32),1,'m',1,1,0,0,'UTC','0',1,'settled',1,1,1,'1.25000000','0.00000001' FROM personal_keys")
        .execute(&db).await.unwrap();
    sqlx::query(
        "UPDATE personal_keys SET deleted_at='now',lookup=NULL,envelope=NULL WHERE id='archived'",
    )
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(
        api(&app, "GET", &path, None, token).await.1["data"],
        expected(2, 1, 3, json!(3.75))
    );
    sqlx::raw_sql("UPDATE installation SET native_dispatch=0;
        INSERT INTO legacy_usage_manifest(singleton,source_id,records,tokens,base_e10,paid_e10) VALUES(1,'old',1,'0','1','0');")
        .execute(&db).await.unwrap();
    sqlx::query(r#"INSERT INTO legacy_usage_history(id,user_id,group_id,measured_us,raw_model,raw_kind,raw_stream,hide_old_test,doc)
        VALUES('old','b',?,1,'m',1,0,1,'{"total_cost":0.0000000001,"actual_cost":0}')"#)
        .bind(&group).execute(&db).await.unwrap();
    assert_eq!(
        api(&app, "GET", &path, None, token).await.1["data"],
        expected(2, 1, 4, serde_json::from_str("3.7500000001").unwrap())
    );
    sqlx::query("UPDATE groups SET deleted_at=unixepoch() WHERE id=?")
        .bind(&group)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "GET", &path, None, token).await.0, 404);
}

#[cfg(feature = "legacy-postgres")]
#[tokio::test]
async fn offline_rehearsals_do_not_register_operator_group_routes() {
    let (store, _db) = easyapi::Store::login_rehearsal().await.unwrap();
    for app in [
        easyapi::access_rehearsal_router(store.clone()),
        easyapi::key_rehearsal_router(store),
    ] {
        for path in [
            "admin/groups",
            "admin/groups/all",
            "admin/groups/models-list-candidates",
            "admin/groups/00000000-0000-7000-8000-000000000001/models-list-candidates",
            "admin/groups/00000000-0000-7000-8000-000000000001",
        ] {
            assert_eq!(api(&app, "GET", path, None, None).await.0, 404, "{path}");
        }
        assert_eq!(
            api(
                &app,
                "PUT",
                "admin/groups/sort-order",
                Some(json!({})),
                None
            )
            .await
            .0,
            404
        );
        assert_eq!(
            api(&app, "GET", "groups/available", None, None).await.0,
            401
        );
    }
}

#[tokio::test]
async fn operator_group_detail_projects_one_record_and_optional_account_counts() {
    let (_dir, app, db) = fixture().await;
    let id: String = sqlx::query_scalar("SELECT id FROM groups")
        .fetch_one(&db)
        .await
        .unwrap();
    let path = format!("admin/groups/{id}");
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let ordinary = login(&app, "b").await;
    for (token, status) in [(None, 401), (ordinary["access_token"].as_str(), 403)] {
        assert_eq!(api(&app, "GET", &path, None, token).await.0, status);
    }
    assert_eq!(
        api(&app, "GET", "admin/groups/invalid", None, jwt).await,
        (400, json!({"code":400,"message":"Invalid group ID"}))
    );
    let missing = format!("admin/groups/{}", uuid::Uuid::now_v7());
    let not_found = (
        404,
        json!({"code":404,"message":"group not found","reason":"GROUP_NOT_FOUND"}),
    );
    assert_eq!(api(&app, "GET", &missing, None, jwt).await, not_found);
    sqlx::query("UPDATE groups SET status='disabled', admin_config=json_set(admin_config,'$.messages_dispatch_model_config',json('{\"opus_mapped_model\":\"alias\"}'))").execute(&db).await.unwrap();
    sqlx::query("INSERT INTO upstream_accounts(id,name,platform,account_type,deleted_at) VALUES('bound','a','anthropic','apikey',NULL),('other','b','anthropic','apikey',NULL),('archived','c','anthropic','apikey',1)").execute(&db).await.unwrap();
    sqlx::query("INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,auto_pause,overload_until) SELECT id,zeroblob(50),zeroblob(32),id,0,1,1,10000,0,unixepoch()+600 FROM upstream_accounts").execute(&db).await.unwrap();
    sqlx::query(
        "INSERT INTO upstream_account_groups(account_id,group_id) SELECT id,? FROM upstream_accounts WHERE id!='other'",
    )
    .bind(&id)
    .execute(&db)
    .await
    .unwrap();
    let list = api(&app, "GET", "admin/groups?status=disabled", None, jwt).await;
    assert_eq!(list.0, 200);
    let item = &list.1["data"]["items"][0];
    let alias = format!("admin/groups/%20{}%20", id.replace('-', ""));
    for p in [&path, &alias] {
        let (status, v) = api(&app, "GET", p, None, jwt).await;
        assert_eq!(status, 200);
        assert_eq!(&v["data"], item);
        assert_eq!(
            item["messages_dispatch_model_config"],
            json!({"opus_mapped_model":"alias"})
        );
        assert_eq!(
            (
                item["account_count"].as_i64(),
                item["rate_limited_account_count"].as_i64()
            ),
            (Some(1), Some(1))
        );
        for k in [
            "active_account_count",
            "account_groups",
            "credentials",
            "admin_config",
        ] {
            assert!(item.get(k).is_none());
        }
    }
    // The fixed GetByID reads the base row even if its supplementary counter query fails.
    sqlx::query("ALTER TABLE upstream_account_groups RENAME TO unavailable_bindings")
        .execute(&db)
        .await
        .unwrap();
    let (status, degraded) = api(&app, "GET", &path, None, jwt).await;
    assert_eq!(status, 200);
    let mut expected = item.clone();
    for k in ["account_count", "rate_limited_account_count"] {
        expected.as_object_mut().unwrap().remove(k);
    }
    assert_eq!(degraded["data"], expected);
    sqlx::query("UPDATE groups SET admin_config=NULL")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "GET", &path, None, jwt).await.0, 503);
    sqlx::query("UPDATE groups SET deleted_at=1")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "GET", &path, None, jwt).await, not_found);
    sqlx::query("UPDATE users SET role='user' WHERE id='a'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "GET", &path, None, jwt).await.0, 401);
}

#[tokio::test]
async fn operator_group_sort_is_atomic_and_changes_only_explicit_ranks() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let path = "admin/groups/sort-order";
    for (token, status) in [(None, 401), (user["access_token"].as_str(), 403)] {
        assert_eq!(
            api(&app, "PUT", path, Some(json!({})), token).await.0,
            status
        );
    }
    let put = |v| api(&app, "PUT", path, Some(v), jwt);
    let base: String = sqlx::query_scalar("SELECT id FROM groups")
        .fetch_one(&db)
        .await
        .unwrap();
    let ids = [
        uuid::Uuid::now_v7().to_string(),
        uuid::Uuid::now_v7().to_string(),
    ];
    sqlx::query("INSERT INTO groups(id,name,status,deleted_at,sort_order,platform) VALUES(?,'off','disabled',NULL,1,'openai'),(?,'gone','active',1,4,'openai')").bind(&ids[0]).bind(&ids[1]).execute(&db).await.unwrap();
    sqlx::query("UPDATE groups SET updated_at='unchanged'")
        .execute(&db)
        .await
        .unwrap();
    for bad in [
        json!({}),
        json!({"updates":null}),
        json!({"updates":[]}),
        json!({"updates":[{"id":5}]}),
        json!({"updates":[{"id":base,"sort_order":1.5}]}),
    ] {
        assert_eq!(put(bad).await.0, 400);
    }
    let success =
        json!({"code":0,"message":"success","data":{"message":"Sort order updated successfully"}});
    assert_eq!(
        put(json!({"updates":[null,{}]})).await,
        (200, success.clone())
    );
    assert_eq!(put(json!({"updates":[{"id":base,"sort_order":44},{"id":ids[0],"sort_order":null},{"id":base,"sort_order":-5}]})).await,(200,success));
    let orders = || {
        sqlx::query_as::<_, (String, i64)>(
            "SELECT name,sort_order FROM groups WHERE updated_at='unchanged' ORDER BY name",
        )
        .fetch_all(&db)
    };
    let saved = vec![
        ("default".into(), -5),
        ("gone".into(), 4),
        ("off".into(), 0),
    ];
    assert_eq!(orders().await.unwrap(), saved);
    for absent in [&ids[1], &uuid::Uuid::now_v7().to_string()] {
        let (s, v) = put(json!({"updates":[{"id":base,"sort_order":22},{"id":absent}]})).await;
        assert_eq!((s, v["reason"].as_str()), (404, Some("GROUP_NOT_FOUND")));
    }
    for invalid in [
        json!({"id":"not-uuid"}),
        json!({"id":ids[0],"sort_order":2147483648_i64}),
    ] {
        assert_eq!(put(json!({"updates":[{"id":base},invalid]})).await.0, 500);
    }
    let braced = format!("{{{base}}}");
    assert_eq!(
        put(json!({"updates":[{"id":braced,"sort_order":-5}]}))
            .await
            .0,
        200
    );
    assert_eq!(
        put(json!({"updates":[{"id":braced},{"id":base}]})).await.0,
        404
    );
    let pending: Vec<String> = sqlx::query_scalar(
        "SELECT group_id FROM group_scheduler_events WHERE consumed=0 ORDER BY group_id",
    )
    .fetch_all(&db)
    .await
    .unwrap();
    let mut expected = vec![base.clone(), ids[0].clone()];
    expected.sort();
    assert_eq!(pending, expected);
    sqlx::query("CREATE TRIGGER fail_notify BEFORE INSERT ON group_scheduler_events BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    assert_eq!(
        put(json!({"updates":[{"id":base,"sort_order":23}]}))
            .await
            .0,
        503
    );
    assert_eq!(orders().await.unwrap(), saved);
    sqlx::query("DROP TRIGGER fail_notify")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("CREATE TRIGGER fail_one_rank BEFORE UPDATE OF sort_order ON groups WHEN NEW.name='off' BEGIN SELECT RAISE(ABORT,'synthetic write failure'); END").execute(&db).await.unwrap();
    assert_eq!(
        put(json!({"updates":[{"id":base},{"id":ids[0],"sort_order":77}]}))
            .await
            .0,
        503
    );
    sqlx::query("UPDATE users SET role='user' WHERE id='a'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(put(json!({"updates":[{"id":base}]})).await.0, 401);
    assert_eq!(orders().await.unwrap(), saved);
}

#[tokio::test]
async fn operator_group_catalog_separates_owner_fields_filters_and_counts() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    for path in ["admin/groups", "admin/groups/all"] {
        assert_eq!(api(&app, "GET", path, None, None).await.0, 401);
        assert_eq!(
            api(&app, "GET", path, None, user["access_token"].as_str())
                .await
                .0,
            403
        );
    }
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let gid: String = sqlx::query_scalar("SELECT id FROM groups")
        .fetch_one(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE groups SET admin_config=json_set(admin_config,'$.profit_min_margin',0.1234,'$.model_routing',json('{\"fixture-model\":[\"a1\"]}')),i18n='{\"en\":{\"name\":\"translated\"}}'").execute(&db).await.unwrap();
    sqlx::query("INSERT INTO groups(id,name,status,platform,is_exclusive,description,sort_order,admin_config,model_forwarding,deleted_at) SELECT 'g2','paused','disabled','openai',1,'Alpha',-1,admin_config,'{}',NULL FROM groups WHERE id=?").bind(&gid).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO groups(id,name,deleted_at) VALUES('gone','removed',1)")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('a1','x','openai','apikey'),('a2','y','openai','apikey')").execute(&db).await.unwrap();
    sqlx::query("INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,auto_pause,temp_unschedulable_until) SELECT id,zeroblob(50),zeroblob(32),id,0,1,1,10000,0,CASE id WHEN 'a1' THEN unixepoch()+600 END FROM upstream_accounts").execute(&db).await.unwrap();
    sqlx::query("INSERT INTO upstream_account_groups(account_id,group_id) SELECT id,'g2' FROM upstream_accounts")
        .execute(&db)
        .await
        .unwrap();
    let (s, v) = api(&app, "GET", "admin/groups/all", None, jwt).await;
    assert_eq!(s, 200);
    let active = v["data"].as_array().unwrap();
    assert_eq!(active.len(), 1);
    let g = &active[0];
    assert_eq!(g["id"], gid);
    assert_eq!(g["name"], "default");
    assert_eq!(g["i18n"]["en"]["name"], "translated");
    assert_eq!(g["profit_min_margin"], json!(0.1234));
    assert_eq!(g["model_routing"], json!({"fixture-model":["a1"]}));
    assert_eq!(g["models_list_config"], json!({"enabled":false}));
    // Fixed Group + AdminGroup wire keys for a translated group without accounts or
    // video model overrides. Nullable prices are present; omitempty counts are absent.
    let expected = "id name description i18n platform rate_multiplier level_rate_multipliers
        dynamic_rate_rules is_exclusive status subscription_type daily_limit_usd daily_limit_points
        weekly_limit_usd weekly_limit_points monthly_limit_usd monthly_limit_points
        long_context_pricing_enabled allow_image_generation image_count_billing image_rate_independent
        image_rate_multiplier video_rate_independent video_rate_multiplier peak_rate_enabled peak_start
        peak_end peak_rate_multiplier image_price_1k image_price_2k image_price_4k video_price_480p
        video_price_720p video_price_1080p web_search_price_per_call search_price_per_1k
        audio_realtime_price_per_min audio_tts_price_per_million_chars audio_stt_price_per_hour
        claude_code_only fallback_group_id fallback_group_id_on_invalid_request allow_messages_dispatch
        allow_live ccs_codex_ws_enabled require_oauth_only require_privacy_set rpm_limit max_reasoning_effort
        max_reasoning_effort_over_limit reasoning_effort_mappings created_at updated_at force_openai_fast
        force_openai_ultrafast free_openai_fast profit_control_enabled profit_min_margin profit_safety_buffer
        model_pricing model_routing model_routing_enabled default_mapped_model messages_dispatch_model_config
        model_forwarding models_list_config codex_models_manifest_config sort_order";
    use std::collections::BTreeSet;
    assert_eq!(
        g.as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect::<BTreeSet<_>>(),
        expected.split_whitespace().collect::<BTreeSet<_>>()
    );
    assert!(g["model_pricing"].is_null());
    for (path, ids) in [
        (
            "admin/groups/all?include_inactive=true&platform=absent",
            vec!["g2", gid.as_str()],
        ),
        (
            "admin/groups/all?include_inactive=True&platform=openai",
            vec![gid.as_str()],
        ),
        ("admin/groups/all?platform=anthropic", vec![]),
    ] {
        let (s, v) = api(&app, "GET", path, None, jwt).await;
        assert_eq!(s, 200);
        assert_eq!(
            v["data"]
                .as_array()
                .unwrap()
                .iter()
                .map(|g| g["id"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ids
        );
    }
    for path in [
        "admin/groups?platform=openai&status=disabled&is_exclusive=true&search=%20ALpHa%20",
        "admin/groups?page_size=1&sort_by=account_count&sort_order=desc",
    ] {
        let (s, v) = api(&app, "GET", path, None, jwt).await;
        assert_eq!(s, 200);
        let g = &v["data"]["items"][0];
        assert_eq!(g["id"], "g2");
        assert_eq!(g["account_count"], 2);
        assert_eq!(g["active_account_count"], 1);
        assert_eq!(g["rate_limited_account_count"], 1);
    }
    let (_, v) = api(
        &app,
        "GET",
        "admin/groups?sort_by=account_count&sort_order=desc&page_size=1&page=2",
        None,
        jwt,
    )
    .await;
    assert_eq!(v["data"]["total"], 2);
    assert_eq!(v["data"]["items"][0]["id"], gid);
    let (_, v) = api(
        &app,
        "GET",
        "groups/available",
        None,
        user["access_token"].as_str(),
    )
    .await;
    for key in [
        "profit_min_margin",
        "model_routing",
        "i18n",
        "account_count",
        "admin_config",
    ] {
        assert!(v["data"][0].get(key).is_none());
    }
    sqlx::query("UPDATE groups SET admin_config=NULL WHERE id=?")
        .bind(gid)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "GET", "admin/groups/all", None, jwt).await.0, 503);
}

#[tokio::test]
async fn saving_group_discounts_normalizes_legacy_fields_and_releases_only_replaced_tier_refs() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let rule = json!({"name":"  offer  ","enabled":true,"start_at":"2020-01-01T8:00:00,000+08:00","end_at":"2099-01-01T00:00:00Z",
        "shared_quota_amount":1.123456785,"multiplier":0.54325,"level_tier_ids":["old"]});
    let (status, created) = api(
        &app,
        "POST",
        "admin/groups",
        Some(json!({"name":"Offers","dynamic_rate_rules":[rule]})),
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    let group = created["data"]["id"].as_str().unwrap();
    let path = format!("admin/groups/{group}");
    let normalized = &created["data"]["dynamic_rate_rules"][0];
    assert!(uuid::Uuid::parse_str(normalized["id"].as_str().unwrap()).is_ok());
    assert_eq!(normalized["name"], "offer");
    assert_eq!(normalized["start_at"], "2020-01-01T00:00:00Z");
    assert_eq!(normalized["personal_quota_amount"], json!(1.12345679));
    assert_eq!(normalized["shared_quota_amount"], 0);
    assert_eq!(normalized["discount_coefficient"], json!(0.5433));
    assert!(normalized.get("multiplier").is_none());
    assert!(normalized.get("level_tier_ids").is_none());
    assert_eq!(
        api(
            &app,
            "PUT",
            &path,
            Some(json!({"dynamic_rate_rules":[]})),
            member["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    let duplicate = json!({"name":"must roll back","dynamic_rate_rules":[normalized,normalized]});
    assert_eq!(api(&app, "PUT", &path, Some(duplicate), jwt).await.0, 500);
    let after = api(
        &app,
        "PUT",
        &path,
        Some(json!({
            "dynamic_rate_rules":null, "Description":"edited", "id":"read-only",
            "account_count":999, "sort_order":-123, "exact_model_mappings":[],
            "MODEL_FORWARDING":{"CaseSensitiveAlias":"CaseSensitiveTarget"},
            "level_rate_multipliers":{"old":0.25, "empty":null}
        })),
        jwt,
    )
    .await
    .1;
    assert_eq!(after["data"]["name"], "Offers");
    assert_eq!(after["data"]["id"], group);
    assert_eq!(after["data"]["description"], "edited");
    assert_eq!(
        after["data"]["model_forwarding"],
        json!({"CaseSensitiveAlias":"CaseSensitiveTarget"})
    );
    assert_eq!(after["data"]["sort_order"], created["data"]["sort_order"]);
    assert_eq!(
        after["data"]["level_rate_multipliers"],
        created["data"]["level_rate_multipliers"]
    );
    assert_eq!(after["data"]["dynamic_rate_rules"][0], *normalized);
    let malformed = json!({"description":"must roll back","level_rate_multipliers":{"old":"0.25"}});
    assert_eq!(api(&app, "PUT", &path, Some(malformed), jwt).await.0, 400);
    let saved = api(&app, "GET", &path, None, jwt).await;
    assert_eq!(saved.0, 200);
    assert_eq!(saved.1["data"]["description"], "edited");

    let imported = "00000000-0000-7000-8000-000000000001";
    let edit = format!("admin/groups/{imported}");
    sqlx::query("INSERT INTO legacy_level_tier_refs VALUES ('t','dynamic_group',?),('t','announcement','notice')").bind(imported).execute(&db).await.unwrap();
    let daily = json!({"name":"daily","start_time":"9:00","end_time":"15:00","quota_amount":1});
    let reply = api(
        &app,
        "PUT",
        &edit,
        Some(json!({"dynamic_rate_rules":[daily]})),
        jwt,
    )
    .await;
    assert_eq!(reply.0, 200);
    let legacy = &reply.1["data"]["dynamic_rate_rules"][0];
    assert_eq!(legacy["timezone"], "Asia/Shanghai");
    assert_eq!(legacy["enabled"], false);
    assert_eq!(legacy["discount_coefficient"], 1);
    let refs: Vec<String> =
        sqlx::query_scalar("SELECT consumer FROM level_tier_references WHERE tier_id='t'")
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(refs, ["announcement"]);
    let reply = api(
        &app,
        "PUT",
        &edit,
        Some(json!({"dynamic_rate_rules":[]})),
        jwt,
    )
    .await;
    assert_eq!(reply.0, 200);
    assert_eq!(reply.1["data"]["dynamic_rate_rules"], json!([]));
}
