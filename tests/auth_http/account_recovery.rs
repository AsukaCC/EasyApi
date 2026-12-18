use super::*;

const ROUTES: [(&str, &str); 5] = [
    ("GET", "temp-unschedulable"),
    ("DELETE", "temp-unschedulable"),
    ("POST", "recover-state"),
    ("POST", "clear-rate-limit"),
    ("POST", "clear-error"),
];

#[tokio::test]
async fn account_recovery_permissions_and_uuid_errors() {
    let (_dir, app, _) = fixture().await;
    let auth = login_only(&app, "a").await;
    let member = login(&app, "b").await;
    let jwt = auth["access_token"].as_str();
    let absent = uuid::Uuid::now_v7().simple().to_string();
    for (method, route) in ROUTES {
        let path = format!("admin/accounts/{absent}/{route}");
        for (token, code) in [
            (None, 401),
            (member["access_token"].as_str(), 403),
            (jwt, 423),
        ] {
            assert_eq!(api(&app, method, &path, None, token).await.0, code);
        }
    }
    admin_compliance::acknowledge_fixture(&app, jwt).await;
    for (method, route) in ROUTES {
        let invalid = api(
            &app,
            method,
            &format!("admin/accounts/bad/{route}"),
            None,
            jwt,
        )
        .await;
        assert_eq!(invalid.0, 400);
        assert_eq!(invalid.1["message"], "Invalid account ID");
        let missing = api(
            &app,
            method,
            &format!("admin/accounts/{absent}/{route}"),
            None,
            jwt,
        )
        .await;
        if method == "DELETE" {
            assert_eq!(missing.0, 200);
            assert_eq!(
                missing.1["data"]["message"],
                "Temp unschedulable cleared successfully"
            );
        } else {
            assert_eq!(missing.0, 404);
            assert_eq!(missing.1["reason"], "ACCOUNT_NOT_FOUND");
        }
    }
}

#[tokio::test]
async fn account_recovery_clears_only_requested_state_and_commits_atomically() {
    let (_dir, app, db) = fixture().await;
    let auth = login(&app, "a").await;
    let jwt = auth["access_token"].as_str();
    let accounts:Vec<_>=["A","B"].iter().map(|name|json!({"name":name,"platform":"openai","type":"apikey",
        "credentials":{"api_key":uuid::Uuid::now_v7()},"extra":{"model_rate_limits":{"m":{"rate_limit_reset_at":"2030-01-01T00:00:00Z"}},"tag":"preserve"} })).collect();
    let receipt = api(
        &app,
        "POST",
        "admin/accounts/data",
        Some(json!({"data":{"proxies":[],"accounts":accounts}})),
        jwt,
    )
    .await;
    assert_eq!(receipt.1["data"]["account_created"], 2);
    sqlx::query("DELETE FROM account_scheduler_events WHERE event_type='account_changed'")
        .execute(&db)
        .await
        .unwrap();
    let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM upstream_accounts ORDER BY name")
        .fetch_all(&db)
        .await
        .unwrap();
    let id = &ids[0];
    let path = format!("admin/accounts/{id}");
    let get = |id: &str| format!("admin/accounts/{id}/temp-unschedulable");
    let recovery = format!("{path}/recover-state");
    let temp = get(id);
    let export_path = format!("admin/accounts/data?ids={id}");
    let original = api(&app, "GET", &export_path, None, jwt).await;
    assert_eq!(original.0, 200);
    let mut expected = original.1["data"]["accounts"][0]["extra"].clone();
    assert_eq!(expected["tag"], "preserve");
    assert!(expected["anti_degrade"].is_object() || expected["anti_degradation"].is_object());
    assert!(
        expected
            .as_object_mut()
            .unwrap()
            .remove("model_rate_limits")
            .is_some()
    );
    assert_eq!(
        api(&app, "GET", &temp, None, jwt).await.1["data"],
        json!({"active":false})
    );
    sqlx::query("UPDATE upstream_account_data SET status='error',schedulable=0,rate_limited_at=1,rate_limit_reset_at=unixepoch()+300,overload_until=unixepoch()+600,temp_unschedulable_until=unixepoch()+900,fable_limit_until=unixepoch()+300").execute(&db).await.unwrap();
    let other = api(&app, "GET", &get(&ids[1]), None, jwt).await.1;
    let before = api(&app, "GET", &path, None, jwt).await.1;
    let state = api(&app, "GET", &temp, None, jwt).await.1;
    assert_eq!(state["data"]["active"], true);
    assert_eq!(
        state["data"]["state"]["until_unix"],
        chrono::DateTime::parse_from_rfc3339(
            before["data"]["temp_unschedulable_until"].as_str().unwrap()
        )
        .unwrap()
        .timestamp()
    );
    assert_eq!(state["data"]["state"]["error_message"], "");
    sqlx::query("CREATE TRIGGER fail_recovery BEFORE INSERT ON account_scheduler_events BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    assert_eq!(api(&app, "POST", &recovery, None, jwt).await.0, 503);
    assert_eq!(api(&app, "GET", &path, None, jwt).await.1, before);
    sqlx::query("DROP TRIGGER fail_recovery")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(&app, "DELETE", &temp, None, jwt).await.1["data"],
        json!({"message":"Temp unschedulable cleared successfully"})
    );
    let partial = api(&app, "GET", &path, None, jwt).await.1;
    assert!(partial["data"]["temp_unschedulable_until"].is_null());
    for k in [
        "status",
        "schedulable",
        "rate_limit_reset_at",
        "overload_until",
        "rate_limited_at",
    ] {
        assert_eq!(partial["data"][k], before["data"][k]);
    }
    let (limit, proj): (Option<i64>, String) = sqlx::query_as(
        "SELECT fable_limit_until,quota_projection FROM upstream_account_data WHERE account_id=?",
    )
    .bind(id)
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(limit.is_none());
    assert_eq!(
        serde_json::from_str::<Value>(&proj).unwrap()["model_resets"],
        json!([])
    );
    let clear = format!("{path}/clear-rate-limit");
    let rates = api(&app, "POST", &clear, None, jwt).await.1;
    assert_eq!(rates["data"]["status"], "error");
    for field in ["rate_limited_at", "rate_limit_reset_at", "overload_until"] {
        assert_eq!(rates["data"][field], Value::Null);
    }
    let (a, b) = tokio::join!(
        api(&app, "POST", &recovery, None, jwt),
        api(&app, "POST", &recovery, None, jwt)
    );
    assert_eq!(a, b);
    assert_eq!(a.0, 200);
    assert_eq!(a.1["data"]["status"], "active");
    assert_eq!(a.1["data"]["current_concurrency"], 0);
    assert_eq!(a.1["data"]["schedulable"], false);
    assert_eq!(a.1, api(&app, "GET", &path, None, jwt).await.1);
    assert_eq!(api(&app, "GET", &get(&ids[1]), None, jwt).await.1, other);
    let events: Vec<String> = sqlx::query_scalar("SELECT account_id FROM account_scheduler_events")
        .fetch_all(&db)
        .await
        .unwrap();
    assert_eq!(events, [id.to_owned()]);
    let export = api(&app, "GET", &export_path, None, jwt).await;
    assert_eq!(export.0, 200);
    assert!(export.1["data"]["accounts"][0]["extra"] == expected);
    sqlx::query("UPDATE upstream_account_data SET status='inactive',temp_unschedulable_until=unixepoch() WHERE account_id=?").bind(id).execute(&db).await.unwrap();
    assert_eq!(
        api(&app, "GET", &temp, None, jwt).await.1["data"],
        json!({"active":false})
    );
    assert_eq!(
        api(&app, "POST", &recovery, None, jwt).await.1["data"]["status"],
        "inactive"
    );
    assert_eq!(
        api(&app, "POST", &format!("{path}/clear-error"), None, jwt)
            .await
            .1["data"]["status"],
        "active"
    );
    sqlx::query("UPDATE upstream_accounts SET deleted_at='archived' WHERE id=?")
        .bind(id)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "POST", &recovery, None, jwt).await.0, 404);
    assert_eq!(api(&app, "DELETE", &temp, None, jwt).await.0, 200);
}

#[tokio::test]
async fn real_upstream_rule_trigger_model_isolation_and_admin_recovery() {
    use axum::{Json, http::StatusCode, routing::post};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let (dir, _, db) = native_fixture().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let hits = Arc::new(AtomicUsize::new(0));
    let sequence = hits.clone();
    let mock = Router::new().route(
        "/v1/responses/input_tokens",
        post(move || {
            let index = sequence.fetch_add(1, Ordering::SeqCst);
            async move {
                match index {
                    0 => (
                        StatusCode::TOO_MANY_REQUESTS,
                        Json(json!({"error":{"message":"busy-Account synthetic-private-marker"}})),
                    ),
                    2 => (
                        StatusCode::SERVICE_UNAVAILABLE,
                        Json(json!({"error":{"message":"MODEL busy synthetic-private-marker"}})),
                    ),
                    5 => (StatusCode::UNAUTHORIZED,Json(json!({"error":{"message":"synthetic-private-marker"}}))),
                    6 => (StatusCode::BAD_REQUEST,Json(json!({"error":{"message":"{\"error\":{\"message\":\"Credit balance exhausted synthetic-private-marker\"}}"}}))),
                    7 => (StatusCode::BAD_REQUEST,Json(json!({"detail":"Organization has been disabled"}))),
                    8 => (StatusCode::BAD_REQUEST,Json(json!({"message":"Identity verification is required"}))),
                    9 => (StatusCode::BAD_REQUEST,Json(json!({"unrelated":"credit balance","error":{"message":"invalid argument"}}))),
                    _ => (StatusCode::OK, Json(json!({"input_tokens":23}))),
                }
            }
        }),
    );
    let server = tokio::spawn(async move { axum::serve(listener, mock).await.unwrap() });
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let app = easyapi::router_with_transports(
        store,
        chrono_tz::UTC,
        None,
        "0.000001",
        false,
        easyapi::OpenAiWsConfig::new(false, 2, Some(&origin)).unwrap(),
    )
    .unwrap();
    sqlx::query(
        "UPDATE groups SET config=json_set(config,'$.allow_messages_dispatch',json('true'))",
    )
    .execute(&db)
    .await
    .unwrap();
    let auth = login(&app, "a").await;
    let jwt = auth["access_token"].as_str();
    let key = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"route","group_id":"00000000-0000-7000-8000-000000000001"})),
        jwt,
    )
    .await
    .1;
    let creds = json!({"api_key":uuid::Uuid::now_v7(),"base_url":origin,"temp_unschedulable_enabled":true,"model_mapping":{"alias":"claude-a","alias-b":"claude-b"},
        "temp_unschedulable_rules":[{"error_code":429,"duration_minutes":"10","keywords":["busy-account"],"scope":"account"},
          {"error_code":503,"duration_minutes":10,"keywords":["model busy"]}]});
    let file = json!({"data":{"accounts":[{"name":"rules","platform":"openai","type":"apikey","credentials":creds}],"proxies":[]}});
    assert_eq!(
        api(&app, "POST", "admin/accounts/data", Some(file), jwt)
            .await
            .1["data"]["account_created"],
        1
    );
    let id: String = sqlx::query_scalar("SELECT id FROM upstream_accounts")
        .fetch_one(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO upstream_account_groups(account_id,group_id) VALUES(?,'00000000-0000-7000-8000-000000000001')").bind(&id).execute(&db).await.unwrap();
    sqlx::query("UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='a'")
        .execute(&db)
        .await
        .unwrap();
    let request = async |model: &str| {
        count_tokens::count(
            &app,
            key["data"]["key"].as_str().unwrap(),
            &json!({"model":model,"messages":[{"role":"user","content":"fixture"}]}).to_string(),
        )
        .await
        .0
    };
    let temp = format!("admin/accounts/{id}/temp-unschedulable");
    let recover = format!("admin/accounts/{id}/recover-state");
    assert_eq!(request("alias").await, 429);
    assert_eq!(request("alias-b").await, 503);
    let status = api(&app, "GET", &temp, None, jwt).await.1;
    let s = &status["data"]["state"];
    assert_eq!(s["scope"], "account");
    assert_eq!(s["status_code"], 429);
    assert_eq!(s["rule_index"], 0);
    assert_eq!(s["matched_keyword"], "busy-account");
    assert!(!status.to_string().contains("synthetic-private-marker"));
    assert_eq!(
        s["until_unix"].as_i64().unwrap() - s["triggered_at_unix"].as_i64().unwrap(),
        600
    );
    assert_eq!(
        api(&app, "POST", &recover, None, jwt).await.1["data"]["temp_unschedulable_reason"],
        ""
    );
    assert_eq!(request("alias").await, 200);
    assert_eq!(request("alias").await, 503);
    assert_eq!(
        api(&app, "GET", &temp, None, jwt).await.1["data"],
        json!({"active":false})
    );
    assert_eq!(request("alias").await, 503);
    assert_eq!(request("alias-b").await, 200);
    assert_eq!(hits.load(Ordering::SeqCst), 4);
    let file = api(
        &app,
        "GET",
        &format!("admin/accounts/data?ids={id}"),
        None,
        jwt,
    )
    .await
    .1;
    assert!(
        file["data"]["accounts"][0]["extra"]["model_rate_limits"]["claude-a"]["reason"]
            .as_str()
            .unwrap()
            .contains("model busy")
    );
    assert!(!file.to_string().contains("synthetic-private-marker"));
    assert_eq!(api(&app, "DELETE", &temp, None, jwt).await.0, 200);
    assert_eq!(request("alias").await, 200);
    for (index, code) in [401, 400, 400, 400].into_iter().enumerate() {
        assert_eq!(request("alias").await, code);
        let path = format!("admin/accounts/{id}");
        let row = api(&app, "GET", &path, None, jwt).await.1;
        assert!(!row.to_string().contains("synthetic-private-marker"));
        // v0.0.103 only disables Anthropic accounts for a credit balance error.
        if index == 1 {
            assert_eq!(row["data"]["status"], "active");
            assert_eq!(row["data"]["schedulable"], true);
            continue;
        }
        assert_eq!(row["data"]["status"], "error", "rejection {index}");
        assert_eq!(row["data"]["schedulable"], false);
        let cleared = api(
            &app,
            "POST",
            "admin/accounts/batch-clear-error",
            Some(json!({"account_ids":[id]})),
            jwt,
        )
        .await;
        assert_eq!(cleared.1["data"]["success"], 1);
        assert_eq!(request("alias").await, 503);
        assert_eq!(
            api(
                &app,
                "POST",
                &format!("{path}/schedulable"),
                Some(json!({"schedulable":true})),
                jwt
            )
            .await
            .0,
            200
        );
    }
    assert_eq!(request("alias").await, 400);
    assert_eq!(request("alias").await, 200);
    server.abort();
}
