use super::*;

#[tokio::test]
async fn cooldown_separates_pool_counts_and_blocks_test_admission_until_retest_finishes() {
    let (_dir, app, db) = fixture().await;
    let administrator = login(&app, "a").await;
    let jwt = administrator["access_token"].as_str();
    let member = login(&app, "b").await;
    let account = &account_batch_reset::seed(&app, jwt.unwrap(), &["paused", "available"]).await[0];
    // The wall-clock deadline has passed but the retest has not completed.
    sqlx::query(
        "UPDATE upstream_account_data SET fingerprint_cooldown_until_us=1000000,
        fingerprint_cooldown_reason='mismatch',fingerprint_retest_id='current' WHERE account_id=?",
    )
    .bind(account)
    .execute(&db)
    .await
    .unwrap();
    let monitor = "admin/accounts/monitor";
    let (status, result) = api(&app, "GET", monitor, None, jwt).await;
    assert_eq!(status, 200);
    assert_eq!(result["data"]["total"], 2);
    assert_eq!(result["data"]["available"], 1);
    assert_eq!(result["data"]["cooldown"], 1);
    assert_eq!(result["data"]["inactive"], 0);
    assert_eq!(
        api(&app, "GET", monitor, None, member["access_token"].as_str())
            .await
            .0,
        403
    );
    for (filter, total) in [
        ("cooldown", 1),
        ("active", 1),
        ("unschedulable", 0),
        ("inactive", 0),
    ] {
        let path = format!("admin/accounts?status={filter}&sort_by=schedulable");
        let (status, result) = api(&app, "GET", &path, None, jwt).await;
        assert_eq!(status, 200);
        assert_eq!(result["data"]["total"], total, "{filter}");
        if filter == "cooldown" {
            let row = &result["data"]["items"][0];
            assert_eq!(row["id"], account.as_str());
            assert_eq!(row["schedulable"], false);
            assert_eq!(row["fingerprint_cooldown"]["reason"], "mismatch");
            assert_eq!(row["fingerprint_cooldown"]["retesting"], true);
            assert!(row["fingerprint_cooldown"]["until"].is_string());
            assert!(row.get("fingerprint_retest_options").is_none());
        }
    }
    for operation in ["test", "model-fingerprint"] {
        let path = format!("admin/accounts/{account}/{operation}");
        let (status, result) = api(
            &app,
            "POST",
            &path,
            Some(json!({"model_id":"gpt-6.2-sol"})),
            jwt,
        )
        .await;
        assert_eq!(status, 409, "{operation}");
        assert_eq!(result["reason"], "ACCOUNT_FINGERPRINT_COOLDOWN");
    }
    let path = format!("admin/accounts/{account}/schedulable");
    let (status, result) = api(&app, "POST", &path, Some(json!({"schedulable":true})), jwt).await;
    assert_eq!(status, 200);
    assert_eq!(result["data"]["schedulable"], false);
    let path = format!("admin/accounts/{account}/model-fingerprint/history");
    assert_eq!(api(&app, "GET", &path, None, jwt).await.0, 200);
}

#[tokio::test]
async fn original_account_modal_reads_imported_snapshot_and_distinguishes_missing_accounts() {
    let (_dir, app, _db) = fixture().await;
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let token = admin["access_token"].as_str();
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
    let expired = now - chrono::Duration::seconds(1);
    let run = uuid::Uuid::now_v7().to_string();
    let snapshot = json!({"id":run,"model":"fixture","status":"waiting","started_at":now-chrono::Duration::hours(1),"expires_at":expired,"unrecognized":"private fixture"});
    let account = json!({"name":"fingerprint history fixture","platform":"openai","type":"apikey",
        "credentials":{"api_key":"synthetic-fingerprint-only"},"extra":{"model_fingerprint":snapshot}});
    let (_, imported) = api(
        &app,
        "POST",
        "admin/accounts/data",
        Some(json!({"data":{"accounts":[account],"proxies":[]}})),
        token,
    )
    .await;
    assert_eq!(imported["data"]["account_created"], 1);
    let (_, list) = api(&app, "GET", "admin/accounts", None, token).await;
    let account = list["data"]["items"][0]["id"].as_str().unwrap();
    let path = format!("admin/accounts/{account}/model-fingerprint");
    assert_eq!(
        api(&app, "GET", &path, None, member["access_token"].as_str())
            .await
            .0,
        403
    );
    let (status, latest) = api(&app, "GET", &path, None, token).await;
    assert_eq!(status, 200);
    let latest = &latest["data"];
    assert_eq!(latest["id"], run);
    assert_eq!(latest["status"], "failed");
    assert_eq!(latest["error"], "interrupted");
    assert_eq!(latest["finished_at"], latest["expires_at"]);
    assert!(latest.get("unrecognized").is_none());
    let missing = format!("admin/accounts/{}/model-fingerprint", uuid::Uuid::now_v7());
    assert_eq!(api(&app, "GET", &missing, None, token).await.0, 404);
    let (status, history) = api(
        &app,
        "GET",
        &format!("{missing}/history?page=garbled&page_size=150"),
        None,
        token,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        history["data"],
        json!({"items":[],"page":1,"page_size":100,"total":0})
    );
}

#[tokio::test]
async fn only_admin_sessions_can_initiate_tests_and_the_system_actor_has_no_credentials() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let user = member["access_token"].as_str();
    let account = &account_batch_reset::seed(&app, jwt.unwrap(), &["picker"]).await[0];
    let root = format!("admin/accounts/{account}/model-fingerprint");
    let choices = format!("{root}/api-keys");
    let (status, data) = api(&app, "GET", &choices, None, jwt).await;
    assert_eq!(status, 200);
    assert_eq!(
        data["data"],
        json!([{"id":"system-test","name":"System test","system_test":true}])
    );
    // Rotate an existing synthetic legacy entry through the authenticated API.
    sqlx::query(
        "INSERT INTO global_admin_key(singleton,source_id,digest,mask_envelope)
        VALUES(1,'fixture',randomblob(32),randomblob(64))",
    )
    .execute(&db)
    .await
    .unwrap();
    let (status, rotated) = api(
        &app,
        "POST",
        "admin/settings/admin-api-key/regenerate",
        None,
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    let old = rotated["data"]["key"].as_str().unwrap();
    let (status, created) = api(
        &app,
        "POST",
        "admin/settings/admin-api-keys",
        Some(
            json!({"name":"test authorizer fixture","enabled":true,"confirm_full_access":true,
        "policy":{"full_access":true}}),
        ),
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    let scoped = created["data"]["key"].as_str().unwrap();
    for (method, path) in [
        ("POST", format!("admin/accounts/{account}/test")),
        ("GET", choices),
        ("GET", format!("{root}/models")),
        ("PUT", format!("{root}/schedule")),
        ("POST", root),
        ("POST", "admin/settings/test-smtp".into()),
        ("POST", "admin/settings/send-test-email".into()),
        ("POST", "admin/backups/s3-config/test".into()),
        ("POST", "admin/backups/image-storage/test".into()),
        ("POST", "admin/risk-control/api-keys/test".into()),
        ("POST", format!("admin/proxies/{account}/test")),
        ("POST", format!("admin/proxies/{account}/quality-check")),
        (
            "POST",
            format!("admin/accounts/{account}/upstream-billing-probe"),
        ),
    ] {
        let body = (method != "GET").then(|| json!({"system_test":true,"user_id":"system-test"}));
        assert_eq!(api(&app, method, &path, body, user).await.0, 403, "{path}");
        for key in [scoped, old] {
            let req = Request::builder()
                .method(method)
                .uri(format!("/api/v1/{path}"))
                .header("x-api-key", key)
                .body(Body::empty())
                .unwrap();
            assert_eq!(
                app.clone().oneshot(req).await.unwrap().status().as_u16(),
                403,
                "{path}"
            );
        }
    }
    for (sql, expect) in [
        (
            "SELECT count(*) FROM system_test_account WHERE id='system-test'",
            1,
        ),
        ("SELECT count(*) FROM users WHERE id='system-test'", 0),
        (
            "SELECT count(*) FROM personal_keys WHERE user_id='system-test'",
            0,
        ),
        ("SELECT count(*) FROM system_test_requests", 0),
    ] {
        assert_eq!(
            sqlx::query_scalar::<_, i64>(sql)
                .fetch_one(&db)
                .await
                .unwrap(),
            expect
        );
    }
    assert_eq!(
        api(&app, "GET", "keys", None, Some("system-test")).await.0,
        401
    );
}

#[tokio::test]
async fn test_receipts_appear_only_in_admin_traffic_and_do_not_bill_users() {
    let (_dir, app, db) = fixture().await;
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_micros() as i64;
    sqlx::query("INSERT INTO system_test_requests
        (id,request_id,purpose,model,endpoint,stream,created_us,measured_us,outcome,input_tokens,output_tokens,base_cost)
        VALUES(?, 'test:sample','connection','gpt-demo','/admin/accounts/test',1,?,?,'success',15,8,'0.75000000')")
        .bind(uuid::Uuid::now_v7().to_string()).bind(now).bind(now).execute(&db).await.unwrap();
    sqlx::query(
        "INSERT INTO system_test_requests (id,request_id,purpose,model,endpoint,stream,created_us)
        VALUES(?, 'test:waiting','connection','gpt-demo','/admin/accounts/test',1,?)",
    )
    .bind(uuid::Uuid::now_v7().to_string())
    .bind(now)
    .execute(&db)
    .await
    .unwrap();
    for (scope, count) in [("system", 1), ("all", 1), ("regular", 0), ("admin", 0)] {
        let path = format!("admin/usage?scope={scope}&request_type=test&exact_total=true");
        let (status, reply) = api(&app, "GET", &path, None, jwt).await;
        assert_eq!(status, 200, "{scope}");
        let data = &reply["data"];
        assert_eq!(data["total"], count, "{scope}");
        assert_eq!(data["items"].as_array().unwrap().len(), count);
        if count > 0 {
            let row = &data["items"][0];
            assert_eq!(row["request_id"], "test:sample");
            assert_eq!(row["system_test"], true);
            assert_eq!(row["test_purpose"], "connection");
            assert_eq!(row["user_id"], "system-test");
            assert_eq!(row["user"]["role"], "system");
            assert_eq!(row["user"]["email"], "");
            assert!(row["api_key_id"].is_null());
            assert!(row["api_key"].is_null());
            assert_eq!(row["actual_cost"], 0);
        }
        let path = format!("admin/usage/stats?scope={scope}&request_type=test");
        let (status, reply) = api(&app, "GET", &path, None, jwt).await;
        assert_eq!(status, 200);
        let stats = &reply["data"];
        assert_eq!(stats["total_requests"], count);
        assert_eq!(stats["total_input_tokens"], 15 * count);
        assert_eq!(stats["total_output_tokens"], 8 * count);
        assert_eq!(stats["total_actual_cost"].as_f64(), Some(0.));
        assert_eq!(
            stats["total_account_cost"].as_f64(),
            Some(0.75 * count as f64)
        );
    }
    assert_eq!(
        api(
            &app,
            "GET",
            "admin/usage?scope=system",
            None,
            member["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    // Complete the second diagnostic while the first summary would still be cached.
    sqlx::query("UPDATE system_test_requests SET measured_us=created_us,outcome='success' WHERE request_id='test:waiting'")
        .execute(&db).await.unwrap();
    let (status, reply) = api(
        &app,
        "GET",
        "admin/usage/stats?scope=system&request_type=test",
        None,
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(reply["data"]["total_requests"], 2);
    for who in [jwt, member["access_token"].as_str()] {
        let (status, reply) = api(&app, "GET", "usage?request_type=test", None, who).await;
        assert_eq!(status, 200);
        assert_eq!(reply["data"]["total"], 0);
    }
}

#[tokio::test]
async fn native_fingerprint_catalog_uses_target_mappings_without_personal_keys() {
    let (_dir, app, db) = fixture().await;
    let administrator = login(&app, "a").await;
    let member = login(&app, "b").await;
    let jwt = administrator["access_token"].as_str();
    let member_token = member["access_token"].as_str();
    let group = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO groups(id,name,platform) VALUES(?1,?1,'openai')")
        .bind(&group)
        .execute(&db)
        .await
        .unwrap();
    let account = json!({"name":"native fixture","platform":"openai","type":"setup-token",
        "credentials":{"model_mapping":{"public":"claude-opus-4-6","alias":"claude-opus-4-6","media":"image-demo","other":"fixture","wild":"claude-*"}},
        "extra":{"upstream_model_metadata":{"models":{"fixture":{"supported_reasoning_levels":["low"]}}}}});
    let imported = api(
        &app,
        "POST",
        "admin/accounts/data",
        Some(json!({"data":{"accounts":[account],"proxies":[]}})),
        jwt,
    )
    .await;
    assert_eq!(imported.1["data"]["account_created"], 1);
    let account: String =
        sqlx::query_scalar("SELECT id FROM upstream_accounts WHERE name='native fixture'")
            .fetch_one(&db)
            .await
            .unwrap();
    sqlx::query("INSERT INTO upstream_account_groups(account_id,group_id) VALUES(?,?)")
        .bind(&account)
        .bind(&group)
        .execute(&db)
        .await
        .unwrap();
    let key = async |who| {
        let (status, res) = api(
            &app,
            "POST",
            "keys",
            Some(json!({"name":"model selection","group_id":group})),
            who,
        )
        .await;
        assert_eq!(status, 200);
        res["data"]["id"].as_str().unwrap().to_owned()
    };
    let own = key(jwt).await;
    let other = key(member_token).await;
    let path = format!("admin/accounts/{account}/model-fingerprint/models");
    let read =
        async |key: &str| api(&app, "GET", &format!("{path}?api_key_id={key}"), None, jwt).await;
    let (status, reply) = api(&app, "GET", &path, None, jwt).await;
    assert_eq!(read("").await.1["data"], reply["data"]);
    assert_eq!(read(&other).await.1["data"], reply["data"]);
    assert_eq!(status, 200);
    assert_eq!(
        reply["data"],
        json!([
            {"id":"claude-opus-4-6","display_name":"claude-opus-4-6","reasoning_levels":["low","medium","high","max"]},
            {"id":"fixture","display_name":"fixture","reasoning_levels":["low"]}
        ])
    );
    let root = format!("admin/accounts/{account}/model-fingerprint");
    let form = json!({"model_id":"fixture","reasoning_effort":"low"});
    let start = async || api(&app, "POST", &root, Some(form.clone()), jwt).await;
    let (first, second) = tokio::join!(start(), start());
    let (job, conflict) = if first.0 == 200 {
        (first, second)
    } else {
        (second, first)
    };
    assert_eq!(conflict.0, 409);
    assert_eq!(conflict.1["reason"], "MODEL_FINGERPRINT_RUNNING");
    let queued = &job.1["data"];
    assert_eq!(queued["status"], "queued");
    assert_eq!(queued["protocol"], "native");
    assert_eq!(queued["source"], "manual");
    assert_eq!(queued["user_id"], "system-test");
    assert_eq!(queued["system_test"], true);
    assert!(queued.get("api_key_id").is_none() && queued.get("operator_id").is_none());
    let cancel = format!("{}/{}/cancel", root, queued["id"].as_str().unwrap());
    assert_eq!(api(&app, "POST", &cancel, None, member_token).await.0, 403);
    let wrong = format!("{}/{}/cancel", root, uuid::Uuid::new_v4());
    assert_eq!(
        api(&app, "POST", &wrong, None, jwt).await.1["reason"],
        "MODEL_FINGERPRINT_CHANGED"
    );
    let cancelled = api(&app, "POST", &cancel, None, jwt).await.1["data"].clone();
    assert_eq!(cancelled["status"], "cancelled");
    assert_eq!(
        cancelled,
        api(&app, "POST", &cancel, None, jwt).await.1["data"]
    );
    assert_eq!(
        cancelled,
        api(&app, "GET", &root, None, jwt).await.1["data"]
    );
    let history = api(&app, "GET", &format!("{root}/history"), None, jwt)
        .await
        .1;
    assert_eq!(history["data"]["items"], json!([]));
    assert_eq!(history["data"]["total"], 0);
    sqlx::query("UPDATE upstream_account_data SET schedulable=0 WHERE account_id=?")
        .bind(&account)
        .execute(&db)
        .await
        .unwrap();
    let (status, skipped) = start().await;
    assert_eq!(status, 200);
    assert_eq!(skipped["data"]["status"], "skipped");
    assert_eq!(skipped["data"]["error"], "account_unavailable");
    let history = api(&app, "GET", &format!("{root}/history"), None, jwt)
        .await
        .1;
    assert_eq!(history["data"]["items"], json!([]));
    assert_eq!(history["data"]["total"], 0);
    assert_eq!(api(&app, "POST", &cancel, None, jwt).await.0, 409);
    sqlx::query("UPDATE upstream_account_data SET schedulable=1 WHERE account_id=?")
        .bind(&account)
        .execute(&db)
        .await
        .unwrap();
    let schedule = format!("admin/accounts/{account}/model-fingerprint/schedule");
    let (_, empty) = api(&app, "GET", &schedule, None, jwt).await;
    assert_eq!(empty["data"]["enabled"], false);
    assert_eq!(empty["data"]["tests_per_day"], 24);
    assert_eq!(empty["data"]["next_run_at"], "0001-01-01T00:00:00Z");
    let mut form = json!({"enabled":true,"options":{"api_key_id":own,"model_id":"fixture","reasoning_effort":"low"},
        "time_window":{"start_hour":9,"end_hour":11,"timezone":"Asia/Kathmandu"},"tests_per_day":3});
    assert_eq!(
        api(&app, "PUT", &schedule, Some(form.clone()), member_token)
            .await
            .0,
        403
    );
    let (status, saved) = api(&app, "PUT", &schedule, Some(form.clone()), jwt).await;
    assert_eq!(status, 200);
    assert_eq!(saved["data"]["options"]["protocol"], "native");
    assert!(saved["data"]["options"].get("api_key_id").is_none());
    assert_eq!(
        saved["data"],
        api(&app, "GET", &schedule, None, jwt).await.1["data"]
    );
    form["options"]["reasoning_effort"] = "max".into();
    assert_eq!(
        api(&app, "PUT", &schedule, Some(form.clone()), jwt).await.1["reason"],
        "INVALID_REASONING_EFFORT"
    );
    form["tests_per_day"] = 121.into();
    assert_eq!(
        api(&app, "PUT", &schedule, Some(form.clone()), jwt).await.1["reason"],
        "INVALID_FINGERPRINT_FREQUENCY"
    );
    assert_eq!(
        saved["data"],
        api(&app, "GET", &schedule, None, jwt).await.1["data"]
    );
    sqlx::query("UPDATE groups SET status='inactive' WHERE id=?")
        .bind(&group)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(read(&own).await.0, 200);
    sqlx::query("UPDATE personal_keys SET expires_at='2024-01-01T00:00:00Z' WHERE id=?")
        .bind(&own)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(read(&own).await.0, 200);
    form["tests_per_day"] = 1.into();
    form["options"]["reasoning_effort"] = "low".into();
    assert_eq!(
        api(&app, "PUT", &schedule, Some(form.clone()), jwt).await.0,
        200
    );
    form["enabled"] = false.into();
    let (status, disabled) = api(&app, "PUT", &schedule, Some(form), jwt).await;
    assert_eq!(status, 200);
    assert_eq!(disabled["data"]["enabled"], false);
    assert_eq!(api(&app, "GET", &path, None, member_token).await.0, 403);
}

#[tokio::test]
async fn archived_anthropic_fingerprint() {
    archived_probe("apikey").await;
}

#[tokio::test]
async fn archived_bedrock_fingerprint() {
    archived_probe("bedrock").await;
}
async fn archived_probe(kind: &str) {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let field = if kind == "bedrock" {
        "aws_secret_access_key"
    } else {
        "api_key"
    };
    let row = json!({
        "name": "legacy", "platform": "anthropic", "type": kind,
        "credentials": { (field): uuid::Uuid::new_v4(), "base_url": "https://fixture.invalid" }
    });
    let id = account_connection::import_archived_account(&app, &db, jwt, row).await;
    let path = format!("admin/accounts/{id}/model-fingerprint");
    let before: Vec<u8> =
        sqlx::query_scalar("SELECT envelope FROM upstream_account_data WHERE account_id=?")
            .bind(&id)
            .fetch_one(&db)
            .await
            .unwrap();
    for (token, status) in [
        (None, 401),
        (member["access_token"].as_str(), 403),
        (jwt, 404),
    ] {
        let payload =
            json!({"model_id":"legacy","api_key_id":uuid::Uuid::now_v7(),"protocol":"auto"});
        assert_eq!(
            api(&app, "POST", &path, Some(payload), token).await.0,
            status
        );
    }
    let after: Vec<u8> =
        sqlx::query_scalar("SELECT envelope FROM upstream_account_data WHERE account_id=?")
            .bind(&id)
            .fetch_one(&db)
            .await
            .unwrap();
    assert!(before == after);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM message_calls")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
}
