use super::*;
use axum::http::StatusCode;
use axum::response::IntoResponse;

#[tokio::test]
async fn responses_rejections_update_the_account_and_admin_recovery_controls() {
    let (dir, _, db) = native_fixture().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let provider = |axum::Json(v): axum::Json<Value>| async move {
        match v["input"].as_str().unwrap() {
            "missing" => (StatusCode::UNAUTHORIZED,axum::Json(json!({"error":{"code":"model_not_found"}}))).into_response(),
            "unavailable" => (StatusCode::BAD_GATEWAY,"provider temporarily unavailable").into_response(),
            "billing" => (StatusCode::PAYMENT_REQUIRED,axum::Json(json!({"detail":{"code":"deactivated_workspace"}}))).into_response(),
            "invalid" => (StatusCode::UNAUTHORIZED,"invalid credentials").into_response(),
            "html" => (StatusCode::FORBIDDEN,"<!DOCTYPE HTML><title>Forbidden</title>").into_response(),
            "blocked" => (StatusCode::FORBIDDEN,"error code: 1010").into_response(),
            "forbidden" => (StatusCode::FORBIDDEN,"permission denied").into_response(),
            "quota" => (StatusCode::TOO_MANY_REQUESTS,[("x-codex-primary-window-minutes","300"),("x-codex-primary-used-percent","100"),("x-codex-primary-reset-after-seconds","32"),
                ("x-codex-secondary-window-minutes","10080"),("x-codex-secondary-used-percent","100"),("x-codex-secondary-reset-after-seconds","7200")],
                axum::Json(json!({"error":{"type":"usage_limit_reached","resets_in_seconds":17,"plan_type":" Team "}}))).into_response(),
            "echo-plan" => (StatusCode::TOO_MANY_REQUESTS,axum::Json(json!({"error":{
                "type":"usage_limit_reached","plan_type":"synthetic-state","resets_in_seconds":11
            }}))).into_response(),
            "go-quota" => (StatusCode::TOO_MANY_REQUESTS,[("anthropic-ratelimit-unified-reset","")],
                axum::Json(json!({"error":{"type":"GoUsageLimitError","message":"Weekly usage limit reached. Resets in 2 days 1.5 hours."}}))).into_response(),
            "ok" => axum::Json(json!({"model":v["model"],"id":"resp_fixture","object":"response","status":"completed","usage":{"input_tokens":10,"output_tokens":1}})).into_response(),
            _ => panic!("unexpected upstream request")
        }
    };
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new().route("/v1/responses", axum::routing::post(provider)),
        )
        .await
        .unwrap();
    });
    let app = easyapi::router_with_transports(
        easyapi::Store::open(&dir.path().join("app.sqlite"))
            .await
            .unwrap(),
        chrono_tz::UTC,
        None,
        "0.000001",
        false,
        easyapi::OpenAiWsConfig::new(false, 2, Some(&origin)).unwrap(),
    )
    .unwrap();
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let user = login(&app, "b").await;
    let group = "00000000-0000-7000-8000-000000000001";
    sqlx::raw_sql("UPDATE groups SET platform='openai'; UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='b'").execute(&db).await.unwrap();
    let (s,a)=api(&app,"POST","admin/accounts",Some(json!({"name":"state","platform":"openai","type":"apikey","credentials":{"api_key":"synthetic-state","base_url":origin},"group_ids":[group]})),jwt).await;
    assert_eq!(s, 200);
    let path = format!("admin/accounts/{}", a["data"]["id"].as_str().unwrap());
    let (_, k) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"state","group_id":group})),
        user["access_token"].as_str(),
    )
    .await;
    let key = k["data"]["key"].as_str().unwrap();
    let send = async |input: &str, model: &str| {
        app.clone()
            .oneshot(
                Request::post("/responses")
                    .header("x-api-key", key)
                    .body(Body::from(
                        json!({"model":model,"input":input,"max_output_tokens":4}).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap()
            .status()
            .as_u16()
    };
    let detail = async || api(&app, "GET", &path, None, jwt).await.1["data"].clone();
    let clear = async |method: &str, action: &str| {
        assert_eq!(
            api(&app, method, &format!("{path}/{action}"), None, jwt)
                .await
                .0,
            200
        )
    };
    let model = "gpt-4.1-mini";
    assert_eq!(send("missing", model).await, 502);
    let d = detail().await;
    assert_eq!(d["status"], "active");
    assert!(d["extra"]["model_rate_limits"][model]["rate_limit_reset_at"].is_string());
    assert_eq!(send("ok", model).await, 503);
    assert_eq!(send("ok", "gpt-4.1-mini-2025-04-14").await, 200);
    clear("POST", "clear-rate-limit").await;
    for signal in ["html", "blocked"] {
        assert_eq!(send(signal, model).await, 502);
    }
    let hits = || {
        sqlx::query_scalar::<_, i64>("SELECT coalesce(max(hits),0) FROM openai_forbidden_counts")
            .fetch_one(&db)
    };
    assert_eq!(hits().await.unwrap(), 0);
    assert_eq!(send("forbidden", model).await, 502);
    assert_eq!(hits().await.unwrap(), 1);
    clear("DELETE", "temp-unschedulable").await;
    assert_eq!(send("ok", model).await, 200);
    assert_eq!(hits().await.unwrap(), 0);
    assert_eq!(send("forbidden", model).await, 502);
    clear("DELETE", "temp-unschedulable").await;
    sqlx::query("UPDATE openai_forbidden_counts SET expires_at=unixepoch()-1")
        .execute(&db)
        .await
        .unwrap();
    let mut fixed_expiry = None;
    for i in 1..=3 {
        assert_eq!(send("forbidden", model).await, 502);
        assert_eq!(hits().await.unwrap(), i);
        if i == 1 {
            // Preserve a distinctive live deadline, even if the second hit lands in the same second.
            fixed_expiry = Some(sqlx::query_scalar::<_,i64>(
                "UPDATE openai_forbidden_counts SET expires_at=expires_at-30 RETURNING expires_at"
            ).fetch_one(&db).await.unwrap());
        } else {
            let expiry =
                sqlx::query_scalar::<_, i64>("SELECT expires_at FROM openai_forbidden_counts")
                    .fetch_one(&db)
                    .await
                    .unwrap();
            assert_eq!(Some(expiry), fixed_expiry);
        }
        if i < 3 {
            assert_eq!(send("ok", model).await, 503);
            clear("DELETE", "temp-unschedulable").await;
        }
    }
    for cause in ["forbidden", "invalid", "billing"] {
        if cause != "forbidden" {
            assert_eq!(send(cause, model).await, 502);
        }
        let d = detail().await;
        assert_eq!(d["status"], "error");
        assert_eq!(d["schedulable"], false);
        clear("POST", "clear-error").await;
        assert_eq!(hits().await.unwrap(), 0);
        assert_eq!(send("ok", model).await, 503);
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
    assert_eq!(send("echo-plan", model).await, 429);
    assert!(detail().await["credentials"]["plan_type"].is_null());
    clear("POST", "clear-rate-limit").await;
    assert_eq!(send("go-quota", model).await, 429);
    let go_remaining: i64 =
        sqlx::query_scalar("SELECT rate_limit_reset_at-unixepoch() FROM upstream_account_data")
            .fetch_one(&db)
            .await
            .unwrap();
    assert!((178190..=178201).contains(&go_remaining));
    clear("POST", "clear-rate-limit").await;
    assert_eq!(send("quota", model).await, 429);
    let account = detail().await;
    assert_eq!(account["credentials"]["plan_type"], "team");
    assert_eq!(account["subscription_tier"], "team");
    let (status, filtered) = api(
        &app,
        "GET",
        "admin/accounts?subscription_tier=team",
        None,
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    assert!(
        filtered["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == account["id"])
    );
    assert_eq!(account["extra"]["codex_7d_used_percent"], 100.0);
    assert_eq!(account["extra"]["codex_5h_window_minutes"], 300);
    let mut stale = account["extra"].clone();
    stale["codex_7d_used_percent"] = json!(5);
    let (status, _) = api(&app, "PUT", &path, Some(json!({"extra":stale})), jwt).await;
    assert_eq!(status, 200);
    assert_eq!(detail().await["extra"]["codex_7d_used_percent"], 100.0);
    let remaining: i64 =
        sqlx::query_scalar("SELECT rate_limit_reset_at-unixepoch() FROM upstream_account_data")
            .fetch_one(&db)
            .await
            .unwrap();
    assert!((7190..=7201).contains(&remaining));
    assert_eq!(send("ok", model).await, 503);
    clear("POST", "clear-rate-limit").await;
    assert_eq!(send("ok", model).await, 200);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM wallet_usage_debits")
            .fetch_one(&db)
            .await
            .unwrap(),
        3
    );
    // A successful turn breaks the streak. The next two failures cool only this target.
    assert_eq!(send("unavailable", model).await, 502);
    assert_eq!(send("ok", model).await, 200);
    for _ in 0..2 {
        assert_eq!(send("unavailable", model).await, 502);
    }
    assert_eq!(send("ok", model).await, 503);
    assert_eq!(send("ok", "gpt-4.1-mini-2025-04-14").await, 200);
    assert_eq!(detail().await["status"], "active");
    server.abort();
}
