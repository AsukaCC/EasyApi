use super::*;

const MODEL: &str = "claude-haiku-4-5-20251001";
pub(super) async fn post(app: &Router, key: &str, id: &str, body: &Value) -> (u16, Value) {
    let request = Request::post("/v1/messages")
        .header("x-api-key", key)
        .header("idempotency-key", id)
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app.clone().oneshot(request).await.unwrap();
    let status = res.status().as_u16();
    (
        status,
        serde_json::from_slice(&to_bytes(res.into_body(), 32768).await.unwrap())
            .unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn daily_key_usage_checks_owner_days_and_empty_window() {
    let (_dir, app, _db) = fixture().await;
    let member = login(&app, "b").await;
    let admin = login(&app, "a").await;
    let jwt = member["access_token"].as_str();
    let (status, key) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"daily test"})),
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    let daily = format!(
        "user/api-keys/{}/usage/daily",
        key["data"]["id"].as_str().unwrap()
    );
    assert_eq!(api(&app, "GET", &daily, None, None).await.0, 401);
    let denied = api(&app, "GET", &daily, None, admin["access_token"].as_str()).await;
    assert_eq!(denied.0, 403);
    assert_eq!(
        denied.1["message"],
        "Not authorized to access this API key's usage"
    );
    for days in ["0", "91", "%201", "1%20", "x"] {
        assert_eq!(
            api(&app, "GET", &format!("{daily}?days={days}"), None, jwt)
                .await
                .0,
            400
        );
    }
    assert_eq!(
        api(
            &app,
            "GET",
            "user/api-keys/bad/usage/daily?days=bad",
            None,
            jwt
        )
        .await
        .1["message"],
        "Invalid API key ID"
    );
    assert_eq!(api(&app, "GET", &daily, None, jwt).await.0, 503);
    let install =
        json!({"admin":{"email":"installer@example.test","password":"test-password-only"}});
    let installed = app
        .clone()
        .oneshot(
            Request::post("/setup/install")
                .header("content-type", "application/json")
                .body(Body::from(install.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(installed.status(), 200);
    // Installation over pre-existing users cannot certify a complete usage history.
    assert_eq!(api(&app, "GET", &daily, None, jwt).await.0, 503);
    let (_native, app, _) = native_fixture().await;
    let member = login(&app, "b").await;
    let jwt = member["access_token"].as_str();
    let (status, key) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"native daily"})),
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    let daily = format!(
        "user/api-keys/{}/usage/daily",
        key["data"]["id"].as_str().unwrap()
    );
    for (input, expected) in [("%20", 30), ("90", 90), ("%2B1", 1)] {
        let (status, response) =
            api(&app, "GET", &format!("{daily}?days={input}"), None, jwt).await;
        assert_eq!(status, 200);
        assert_eq!(response["data"]["days"], expected);
        assert_eq!(response["data"]["items"], json!([]));
    }
}

#[tokio::test]
async fn ops_empty_pool_filter_respects_the_response_of_each_endpoint() {
    let (dir, _, db) = native_fixture().await;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let app =
        easyapi::router_with_paid_gateway(store, chrono_tz::UTC, None, "0.000001", true).unwrap();
    sqlx::query(
        "UPDATE groups SET config=json_set(config,'$.allow_messages_dispatch',json('true'))",
    )
    .execute(&db)
    .await
    .unwrap();
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    sqlx::query("UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    let (_, key) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"empty","group_id":"00000000-0000-7000-8000-000000000001"})),
        user["access_token"].as_str(),
    )
    .await;
    let key = key["data"]["key"].as_str().unwrap();
    let body = json!({"model":"gpt-4.1-mini","max_tokens":8,"messages":[{"role":"user","content":"fixture"}]});
    let paid = async || post(&app, key, "empty", &body).await;
    let control = paid().await;
    assert_eq!(control.0, 503);
    assert_eq!(
        control.1["error"]["message"],
        "Service temporarily unavailable"
    );
    assert_eq!(api(&app,"PUT","admin/ops/advanced-settings",Some(json!({"ignore_no_available_accounts":true,"ignore_count_tokens_errors":false,"auto_refresh_interval_seconds":30})),admin["access_token"].as_str()).await.0,200);
    assert_eq!(paid().await, control);
    assert_eq!(
        count_tokens::count(&app, key, &body.to_string()).await.1["error"]["message"],
        "Service temporarily unavailable"
    );
    let rows: Vec<String> =
        sqlx::query_scalar("SELECT endpoint FROM user_error_events ORDER BY endpoint")
            .fetch_all(&db)
            .await
            .unwrap();
    // The filter matches the emitted error text, not the scheduler's private reason.
    // Neither OpenAI endpoint discloses "no available accounts" in this response.
    assert_eq!(
        rows,
        ["/v1/messages", "/v1/messages", "/v1/messages/count_tokens"]
    );
    sqlx::query("CREATE TRIGGER fail_diagnostic BEFORE INSERT ON user_error_events BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    assert_eq!(
        count_tokens::count(&app, key, &body.to_string()).await.0,
        503
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM message_calls")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn simple_openai_messages_embeddings_and_search_recovery() {
    simple_mode_recovery("messages::simple_openai_messages_embeddings_and_search_recovery").await;
}

async fn simple_mode_recovery(test_name: &str) {
    const CASE: &str = "EASYAPI_SIMPLE_MESSAGES_FIXTURE";
    let Ok(setting) = std::env::var(CASE) else {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config.yaml");
        std::fs::write(&config, "run_mode: simple\n").unwrap();
        for setting in ["true", "false"] {
            assert!(
                std::process::Command::new(std::env::current_exe().unwrap())
                    .args(["--exact", test_name])
                    .env(CASE, setting)
                    .env("CONFIG_FILE", &config)
                    .env_remove("RUN_MODE")
                    .env("SIMPLE_MODE_KEY_RATE_LIMIT_ENABLED", setting)
                    .status()
                    .unwrap()
                    .success()
            );
        }
        return;
    };
    let (dir, app, db) = fixture().await;
    assert_eq!(count_tokens::api_setup(&app).await, 200);
    let database = dir.path().join("app.sqlite");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let provider = Router::new().route("/v1/messages", axum::routing::post(|| async {
        axum::Json(json!({"id":"msg_example","type":"message","role":"assistant","model":MODEL,"content":[],
            "usage":{"input_tokens":3,"output_tokens":2}}))
    }));
    let provider = provider.route(
        "/v1/responses",
        axum::routing::post(|axum::Json(body): axum::Json<Value>| async move {
            let model = body["model"].as_str().unwrap();
            assert!(matches!(model, "gpt-4.1" | "gpt-4.1-mini-2025-04-14"));
            let response = json!({"id":"resp_fixture","object":"response","status":"completed",
                "model":model,"output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"fixture"}]}],
                "usage":{"input_tokens":4,"output_tokens":2}});
            if body["stream"] == true {
                let delta = json!({"type":"response.output_text.delta","delta":"fixture","output_index":0});
                let end = json!({"type":"response.completed","response":response});
                return axum::response::IntoResponse::into_response((
                    [("content-type","text/event-stream")],format!("data: {delta}\n\ndata: {end}\n\n")
                ));
            }
            axum::response::IntoResponse::into_response(axum::Json(response))
        }),
    );
    let provider = provider.route(
        "/v1/responses/compact",
        axum::routing::post(|| async {
            axum::Json(json!({"object":"response.compaction","id":"cmp_fixture",
                "output":[{"type":"compaction","encrypted_content":"synthetic-result"}],
                "usage":{"input_tokens":10,"output_tokens":4}}))
        }),
    );
    let provider = provider.route(
        "/v1/embeddings",
        axum::routing::post(|| async {
            axum::Json(json!({"data":[],"usage":{"prompt_tokens":1000,"total_tokens":1000}}))
        }),
    );
    let provider = provider.route(
        "/v1/alpha/search",
        axum::routing::post(|| async { axum::Json(json!({"output":"synthetic result"})) }),
    );
    let server = tokio::spawn(async move { axum::serve(listener, provider).await.unwrap() });
    let store = easyapi::Store::open(&database)
        .await
        .unwrap()
        .with_legacy_gemini_config()
        .unwrap();
    let gateway = easyapi::router_with_transports(
        store,
        chrono_tz::UTC,
        Some(&origin),
        "1",
        true,
        easyapi::OpenAiWsConfig::new(false, 2, Some(&origin)).unwrap(),
    )
    .unwrap();
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let group = "00000000-0000-7000-8000-000000000001";
    let (status, k) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"text","group_id":group,"quota":1,"rate_limit_5h":1})),
        member["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200);
    let key = k["data"]["key"].as_str().unwrap();
    sqlx::query("UPDATE wallet_balances SET recharge_balance='0.00000000',bonus_balance='0.00000000' WHERE user_id='b'").execute(&db).await.unwrap();
    // The compatibility account belongs only to another group. Billing follows the requesting Key.
    sqlx::query("UPDATE groups SET platform='openai',config=json_set(config,'$.allow_messages_dispatch',json('true')) WHERE id=?")
        .bind(group).execute(&db).await.unwrap();
    let other = "00000000-0000-7000-8000-000000000050";
    sqlx::query("INSERT INTO groups(id,name,platform) VALUES(?,'Provider pool','openai')")
        .bind(other)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app,"POST","admin/accounts",Some(json!({"name":"compat","platform":"openai","type":"apikey",
        "group_ids":[other],
        "credentials":{"base_url":origin,"api_key":"synthetic-provider","model_mapping":{"gpt-4.1":"gpt-4.1"}}})),
        admin["access_token"].as_str()).await.0,200);
    sqlx::query("UPDATE personal_keys SET usage_5h='0.00000000' WHERE id=?")
        .bind(k["data"]["id"].as_str().unwrap())
        .execute(&db)
        .await
        .unwrap();
    let compat =
        json!({"model":"gpt-4.1","max_tokens":8,"messages":[{"role":"user","content":"fixture"}]});
    let (status, reply) = post(&gateway, key, "compat", &compat).await;
    assert_eq!(status, 200, "{reply}");
    let history: (String, String, String, bool) = sqlx::query_as(
        "SELECT m.group_id,ag.group_id,m.state,m.meter_windows FROM message_calls m
         JOIN upstream_account_groups ag ON ag.account_id=m.account_id
         WHERE m.provider_messages=1 AND m.messages_simple=1 AND m.input_tokens=4",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(
        history,
        (
            group.to_owned(),
            other.to_owned(),
            "settled".to_owned(),
            setting == "true"
        )
    );
    assert_eq!(api(&app,"POST","admin/accounts",Some(json!({"name":"responses","platform":"openai","type":"apikey",
        "group_ids":[other],
        "credentials":{"base_url":origin,"api_key":"synthetic-responses","model_mapping":{"gpt-4.1-mini-2025-04-14":"gpt-4.1-mini-2025-04-14"}}})),
        admin["access_token"].as_str()).await.0,200);
    assert_eq!(api(&app,"POST","admin/accounts",Some(json!({"name":"vectors","platform":"openai","type":"apikey",
        "group_ids":[other],"credentials":{"base_url":origin,"api_key":"synthetic-vector","openai_capabilities":["embeddings","alpha_search"]}})),
        admin["access_token"].as_str()).await.0,200);
    for (path, version, payload) in [
        (
            "/v1/responses",
            "gpt-4.1-mini-2025-04-14-v1",
            json!({"model":"gpt-4.1-mini-2025-04-14","input":"fixture","max_output_tokens":8}),
        ),
        (
            "/chat/completions",
            "gpt-4.1-v1",
            json!({"model":"gpt-4.1","messages":[{"role":"user","content":"fixture"}],"max_tokens":8}),
        ),
        (
            "/v1/responses/compact",
            "gpt-4.1-mini-2025-04-14-v1",
            json!({"model":"gpt-4.1-mini-2025-04-14","input":[{"role":"user","content":"fixture"}]}),
        ),
        (
            "/embeddings",
            "embeddings-v1",
            json!({"model":"doubao-embedding-vision","input":"fixture"}),
        ),
        (
            "/alpha/search",
            "alpha-search-v1",
            json!({"model":"search-fixture","commands":[{"q":"example"}]}),
        ),
    ] {
        sqlx::query("UPDATE personal_keys SET usage_5h='0.00000000' WHERE id=?")
            .bind(k["data"]["id"].as_str().unwrap())
            .execute(&db)
            .await
            .unwrap();
        sqlx::query("CREATE TRIGGER interrupt_standalone BEFORE INSERT ON usage_cost_events BEGIN SELECT RAISE(ABORT,'fixture'); END")
        .execute(&db).await.unwrap();
        let request = Request::post(path)
            .header("x-api-key", key)
            .body(Body::from(payload.to_string()))
            .unwrap();
        assert_eq!(
            gateway.clone().oneshot(request).await.unwrap().status(),
            500
        );
        let (receipt, state, reservations): (String, String, i64) = sqlx::query_as(
            "SELECT id,state,(SELECT count(*) FROM pending_wallet_estimates WHERE user_id='b')
             FROM message_calls WHERE price_version=? AND state='metered' AND
             (responses_simple=1 OR chat_simple=1 OR embeddings_simple=1 OR alpha_search_simple=1) AND responses_simple=?"
        ).bind(version).bind(path.starts_with("/v1/responses")).fetch_one(&db).await.unwrap();
        assert_eq!((state.as_str(), reservations), ("metered", 0));
        sqlx::query("DROP TRIGGER interrupt_standalone")
            .execute(&db)
            .await
            .unwrap();
        let reopened = easyapi::Store::open(&database).await.unwrap();
        for _ in 0..2 {
            easyapi::recover_message_charges(&reopened).await.unwrap();
        }
        let (cost, window, debits, events): (String, String, i64, i64) = sqlx::query_as(
            "SELECT m.actual_cost,k.usage_5h,(SELECT count(*) FROM wallet_usage_debits),
        (SELECT count(*) FROM usage_cost_events WHERE id=m.id) FROM message_calls m
        JOIN personal_keys k ON k.id=m.key_id WHERE m.id=? AND m.state='settled'",
        )
        .bind(&receipt)
        .fetch_one(&db)
        .await
        .unwrap();
        let cost = easyapi::usage_cost_e10(&cost).unwrap();
        assert!(cost > 0);
        assert_eq!(
            easyapi::usage_cost_e10(&window),
            Some(if setting == "true" { cost } else { 0 })
        );
        assert_eq!((debits, events), (0, 1));
    }
    sqlx::query("UPDATE groups SET subscription_type='subscription' WHERE id=?")
        .bind(group)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(post(&gateway, key, "no-subscription", &compat).await.0, 403);
    sqlx::query("UPDATE groups SET subscription_type='standard', config=json_set(config,'$.allow_messages_dispatch',json('false')) WHERE id=?")
        .bind(group).execute(&db).await.unwrap();
    assert_eq!(post(&gateway, key, "revoked", &compat).await.0, 403);
    server.abort();
}

#[tokio::test]
async fn archived_messages_text() {
    crate::archived_gateway::denied("anthropic","/v1/messages",json!({"model": "claude-haiku-4-5", "messages": [{"role": "user", "content": "test"}], "max_tokens": 8})).await;
}

#[tokio::test]
async fn archived_messages_stream() {
    crate::archived_gateway::denied("anthropic","/v1/messages",json!({"model": "claude-haiku-4-5", "messages": [{"role": "user", "content": "test"}], "max_tokens": 8, "stream": true})).await;
}

#[tokio::test]
async fn archived_messages_mapped() {
    crate::archived_gateway::denied("anthropic","/v1/messages",json!({"model": "alias", "messages": [{"role": "user", "content": "test"}], "max_tokens": 8})).await;
}

#[tokio::test]
async fn archived_anthropic_tools() {
    crate::archived_gateway::denied("anthropic","/v1/messages",json!({"model": "claude-haiku-4-5", "messages": [{"role": "user", "content": "test"}], "max_tokens": 8, "tools": [{"name": "echo", "input_schema": {"type": "object"}}]})).await;
}

#[tokio::test]
async fn archived_messages_thinking() {
    crate::archived_gateway::denied("anthropic","/v1/messages",json!({"model": "claude-haiku-4-5", "messages": [{"role": "user", "content": "test"}], "max_tokens": 8, "thinking": {"type": "enabled", "budget_tokens": 2}})).await;
}

#[tokio::test]
async fn archived_antigravity_messages() {
    crate::archived_gateway::denied("antigravity","/v1/messages",json!({"model": "claude-haiku-4-5", "messages": [{"role": "user", "content": "test"}], "max_tokens": 8})).await;
}

#[tokio::test]
async fn archived_gemini_messages() {
    crate::archived_gateway::denied("gemini","/v1/messages",json!({"model": "gemini-2.5-pro", "messages": [{"role": "user", "content": "test"}], "max_tokens": 8})).await;
}

#[tokio::test]
async fn archived_deepseek_messages() {
    crate::archived_gateway::denied("deepseek","/v1/messages",json!({"model": "deepseek-v4-flash", "messages": [{"role": "user", "content": "test"}], "max_tokens": 8})).await;
}

#[tokio::test]
async fn archived_kimi_messages() {
    crate::archived_gateway::denied("kimi","/v1/messages",json!({"model": "kimi-k3", "messages": [{"role": "user", "content": "test"}], "max_tokens": 8})).await;
}

#[tokio::test]
async fn archived_grok_messages() {
    crate::archived_gateway::denied("grok","/v1/messages",json!({"model": "grok", "messages": [{"role": "user", "content": "test"}], "max_tokens": 8})).await;
}

#[tokio::test]
async fn archived_ollama_messages() {
    crate::archived_gateway::denied("ollama_cloud","/v1/messages",json!({"model": "alias", "messages": [{"role": "user", "content": "test"}], "max_tokens": 8})).await;
}

#[tokio::test]
async fn archived_typesafe_messages() {
    crate::archived_gateway::denied("typesafe","/v1/messages",json!({"model": "alias", "messages": [{"role": "user", "content": "test"}], "max_tokens": 8})).await;
}

#[tokio::test]
async fn archived_minimax_messages() {
    crate::archived_gateway::denied("minimax","/v1/messages",json!({"model": "MiniMax-M3", "messages": [{"role": "user", "content": "test"}], "max_tokens": 8})).await;
}
