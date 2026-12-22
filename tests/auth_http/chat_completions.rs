use super::*;
use axum::{
    Json,
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
};

#[tokio::test]
async fn raw_chat_aliases_stream_and_settle_once_with_their_own_endpoint() {
    let (dir, _, db) = native_fixture().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    async fn upstream(headers: HeaderMap, Json(body): Json<Value>) -> axum::response::Response {
        assert_eq!(headers["authorization"], "Bearer synthetic-upstream");
        assert!(!headers.contains_key("originator"));
        assert!(!headers.contains_key("x-codex-beta-features"));
        match body["messages"][0]["content"].as_str().unwrap() {
            "empty" => return "".into_response(),
            "text" => return "legacy response".into_response(),
            "cut" => {
                return (
                    [("x-request-id", "synthetic-cut")],
                    "data: {\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n",
                )
                    .into_response();
            }
            "bridge-partial" => {
                let output = json!({"choices":[{"delta":{"content":"partial"}}]});
                let meter = json!({"choices":[],"usage":{"prompt_tokens":7,"completion_tokens":1}});
                return (
                    [("content-type", "text/event-stream")],
                    format!("data: {output}\n\ndata: {meter}\n\n"),
                )
                    .into_response();
            }
            "hello" => (),
            unexpected => panic!("unexpected synthetic input {unexpected}"),
        }
        assert_eq!(body["max_completion_tokens"], 5);
        let usage = json!({"prompt_tokens":10,"completion_tokens":2,"total_tokens":12,"prompt_tokens_details":{"cached_tokens":2}});
        if body["stream"] == true {
            assert_eq!(body["stream_options"]["include_usage"], true);
            assert_eq!(body["stream_options"]["include_obfuscation"], false);
            let delta = json!({"id":"chatcmpl-test","model":body["model"],"choices":[{"delta":{"content":"ok"}}]});
            let partial = json!({"choices":[],"usage":{"prompt_tokens":10,"completion_tokens":1}});
            let end =
                json!({"id":"chatcmpl-test","model":body["model"],"choices":[],"usage":usage});
            return (
                [("content-type", "text/event-stream")],
                format!("data: {delta}\n\ndata: {partial}\n\ndata: [DONE]\n\ndata: {end}\n\n"),
            )
                .into_response();
        }
        Json(json!({"id":"chatcmpl-test","model":body["model"],"object":"chat.completion","choices":[{"message":{"role":"assistant","content":"ok"}}],"usage":usage})).into_response()
    }
    let upstream =
        Router::new().route("/vendor/v4/chat/completions", axum::routing::post(upstream));
    let server = tokio::spawn(async move { axum::serve(listener, upstream).await.unwrap() });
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
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let group = "00000000-0000-7000-8000-000000000001";
    sqlx::raw_sql("UPDATE groups SET platform='openai'; UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='b'").execute(&db).await.unwrap();
    let (s,a)=api(&app,"POST","admin/accounts",Some(json!({"name":"chat","concurrency":2,"platform":"openai","type":"apikey","group_ids":[group],"extra":{"openai_responses_mode":"force_chat_completions"},"credentials":{"base_url":format!("{origin}/vendor/v4"),"api_key":"synthetic-upstream"}})),admin["access_token"].as_str()).await;
    assert_eq!(s, 200, "{a}");
    let (status, updated) = api(
        &app,
        "PUT",
        &format!(
            "admin/accounts/{}/anti-degrade/integrity",
            a["data"]["id"].as_str().unwrap()
        ),
        Some(json!({"mode":"enforce"})),
        admin["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200, "{updated}");
    assert_eq!(
        updated["data"]["extra"]["request_integrity_mode"],
        "enforce"
    );
    let (_, k) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"chat","group_id":group})),
        user["access_token"].as_str(),
    )
    .await;
    let key = k["data"]["key"].as_str().unwrap();
    let send = |path: &str, id: &str, stream: bool, prompt: &str| {
        let mut body = json!({"model":"gpt-4.1-mini","max_completion_tokens":5,"stream":stream,"messages":[{"role":"user","content":prompt}]});
        if stream {
            body["stream_options"] = json!({"include_usage":false,"include_obfuscation":false});
        }
        let request = Request::post(path)
            .header("x-api-key", key)
            .header("idempotency-key", id)
            .header("x-codex-beta-features", "fixture")
            .body(Body::from(body.to_string()))
            .unwrap();
        app.clone().oneshot(request)
    };
    for (path, id, stream) in [
        ("/v1/chat/completions", "sync", false),
        ("/chat/completions", "stream", true),
    ] {
        let res = send(path, id, stream, "hello").await.unwrap();
        assert_eq!(res.status(), 200);
        let rid = res.headers()["x-client-request-id"]
            .to_str()
            .unwrap()
            .to_owned();
        let bytes = to_bytes(res.into_body(), 65536).await.unwrap();
        if stream {
            assert!(
                std::str::from_utf8(&bytes)
                    .unwrap()
                    .contains("data: [DONE]\n\ndata: {")
            );
        } else {
            assert_eq!(
                serde_json::from_slice::<Value>(&bytes).unwrap()["choices"][0]["message"]["content"],
                "ok"
            );
        }
        assert_eq!(
            send("/v1/chat/completions", id, stream, "hello")
                .await
                .unwrap()
                .status(),
            409
        );
        let row:(String,String,String,i64,i64,i64)=sqlx::query_as("SELECT endpoint,upstream_endpoint,actual_cost,input_tokens,cached_input,output_tokens FROM native_usage_history WHERE id=?").bind(&rid).fetch_one(&db).await.unwrap();
        assert_eq!(
            row,
            (
                "/v1/chat/completions".into(),
                "/v1/chat/completions".into(),
                "0.00000660".into(),
                8,
                2,
                2
            )
        );
        let detail = api(
            &app,
            "GET",
            &format!("usage/{rid}"),
            None,
            user["access_token"].as_str(),
        )
        .await
        .1;
        assert_eq!(detail["data"]["inbound_endpoint"], "/v1/chat/completions");
    }
    for (prompt, status) in [("empty", 502), ("text", 200), ("cut", 200)] {
        let response = send("/v1/chat/completions", prompt, true, prompt)
            .await
            .unwrap();
        assert_eq!(response.status(), status);
        let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
        let wire = std::str::from_utf8(&bytes).unwrap();
        match prompt {
            "empty" => assert_eq!(
                serde_json::from_str::<Value>(wire).unwrap()["error"]["message"],
                "Upstream service temporarily unavailable"
            ),
            "text" => assert_eq!(wire, "legacy response"),
            _ => {
                assert!(wire.contains("partial") && wire.contains("upstream_stream_truncated"));
                assert!(!wire.contains("[DONE]"));
            }
        }
    }
    let bridge = || {
        Request::post("/v1/responses")
        .header("x-api-key", key)
        .header("idempotency-key", "synthetic-bridge-cut")
        .body(Body::from(json!({"model":"gpt-4.1-mini","input":"bridge-partial","stream":true,"max_output_tokens":5}).to_string())).unwrap()
    };
    let response = app.clone().oneshot(bridge()).await.unwrap();
    assert_eq!(response.status(), 200);
    let id = response.headers()["x-client-request-id"]
        .to_str()
        .unwrap()
        .to_owned();
    let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
    let wire = std::str::from_utf8(&bytes).unwrap();
    assert!(wire.contains("event: response.failed") && !wire.contains("event: response.completed"));
    assert_eq!(app.clone().oneshot(bridge()).await.unwrap().status(), 409);
    let charges: Vec<(i64, i64)> =
        sqlx::query_as("SELECT input_tokens,output_tokens FROM native_usage_history WHERE id=?")
            .bind(id)
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(charges, vec![(7, 1)]);
    server.abort();
}

#[tokio::test]
async fn unprobed_key_bridges_chat_to_responses_and_returns_chat_in_both_modes() {
    async fn provider(
        axum::extract::State(attempts): axum::extract::State<
            std::sync::Arc<std::sync::atomic::AtomicUsize>,
        >,
        headers: HeaderMap,
        Json(body): Json<Value>,
    ) -> axum::response::Response {
        if body["input"] == "cursor" {
            assert_eq!(body["max_output_tokens"], 2);
            assert_eq!(body["prompt_cache_key"], "body-key");
            assert!(body.get("metadata").is_none() && body.get("stream_options").is_none());
        } else {
            assert_eq!(body["stream"], true);
            assert_eq!(body["store"], false);
            assert_eq!(
                body["prompt_cache_key"],
                if attempts.load(std::sync::atomic::Ordering::Relaxed) == 0 {
                    "fixture-session"
                } else {
                    "fixture-switch"
                }
            );
            assert!(uuid::Uuid::parse_str(headers["session_id"].to_str().unwrap()).is_ok());
            assert_eq!(body["max_output_tokens"], 128);
            assert_eq!(
                body["input"][0],
                json!({"type":"message","role":"developer","content":"Be brief."})
            );
            assert_eq!(body["input"][1], json!({"role":"user","content":"hello"}));
            assert_eq!(
                body["tools"][0],
                json!({"type":"function","name":"lookup","parameters":{"type":"object"},"strict":false})
            );
            assert!(body.get("messages").is_none());
        }
        let response = json!({"id":"resp_bridge","object":"response","status":"completed","model":"gpt-4.1-mini","output":[{"type":"message","content":[{"type":"output_text","text":"ok"}]}],"usage":{"input_tokens":10,"output_tokens":2,"total_tokens":12}});
        let mut wire = String::new();
        for event in [
            json!({"type":"response.created","response":{"id":"resp_bridge"}}),
            json!({"type":"response.output_text.delta","delta":"ok"}),
            json!({"type":"response.completed","response":response}),
        ] {
            wire.push_str(&format!("data: {event}\n\n"));
        }
        ([("content-type", "text/event-stream")], wire).into_response()
    }
    let (dir, _, db) = native_fixture().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let attempts = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let rejected = attempts.clone();
    let routes = Router::new()
        .route(
            "/v1/responses",
            axum::routing::post(provider).with_state(attempts.clone()),
        )
        .route(
            "/v1/chat/completions",
            axum::routing::post(move |Json(body): Json<Value>| async move {
                rejected.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                assert_eq!(body["max_tokens"], 2);
                assert_eq!(body["messages"][1]["content"], "hello");
                axum::http::StatusCode::BAD_GATEWAY
            }),
        );
    let server = tokio::spawn(async move { axum::serve(listener, routes).await.unwrap() });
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
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let group = "00000000-0000-7000-8000-000000000001";
    sqlx::raw_sql("UPDATE groups SET platform='openai'; UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='b'").execute(&db).await.unwrap();
    let (status,account)=api(&app,"POST","admin/accounts",Some(json!({"platform":"openai","type":"apikey","name":"bridge","priority":50,"concurrency":2,"group_ids":[group],"credentials":{"base_url":origin,"api_key":"synthetic-bridge"}})),admin["access_token"].as_str()).await;
    assert_eq!(status, 200, "{account}");
    let integrity = format!(
        "admin/accounts/{}/anti-degrade/integrity",
        account["data"]["id"].as_str().unwrap()
    );
    let (status, updated) = api(
        &app,
        "PUT",
        &integrity,
        Some(json!({"mode":"enforce"})),
        admin["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200, "{updated}");
    assert_eq!(
        updated["data"]["extra"]["request_integrity_mode"],
        "enforce"
    );
    let (_, k) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"bridge","group_id":group})),
        user["access_token"].as_str(),
    )
    .await;
    for (stream, include_usage) in [(false, false), (true, true), (true, false)] {
        let payload = json!({"model":"gpt-4.1-mini","max_tokens":2,"stream":stream,"stream_options":{"include_usage":include_usage},
            "messages":[{"role":"developer","content":"Be brief."},{"role":"user","content":"hello"}],
            "tools":[{"type":"function","function":{"name":"lookup","parameters":{"type":"object"}}}]});
        let request = Request::post("/chat/completions")
            .header("session-id", "fixture-session")
            .header("x-api-key", k["data"]["key"].as_str().unwrap())
            .body(Body::from(payload.to_string()))
            .unwrap();
        let res = app.clone().oneshot(request).await.unwrap();
        assert_eq!(res.status(), 200);
        let id = res.headers()["x-client-request-id"]
            .to_str()
            .unwrap()
            .to_owned();
        let bytes = to_bytes(res.into_body(), 65536).await.unwrap();
        if stream {
            let text = std::str::from_utf8(&bytes).unwrap();
            assert!(text.ends_with("data: [DONE]\n\n"));
            let chunks: Vec<Value> = text
                .lines()
                .filter_map(|s| s.strip_prefix("data: "))
                .filter(|s| *s != "[DONE]")
                .map(|s| serde_json::from_str(s).unwrap())
                .collect();
            assert!(
                chunks
                    .iter()
                    .all(|v| v["object"] == "chat.completion.chunk" && v["id"] == "resp_bridge")
            );
            assert_eq!(chunks[0]["choices"][0]["delta"]["role"], "assistant");
            assert_eq!(chunks[1]["choices"][0]["delta"]["content"], "ok");
            assert_eq!(chunks[2]["choices"][0]["finish_reason"], "stop");
            assert_eq!(
                chunks
                    .iter()
                    .filter(|v| v["usage"]["total_tokens"] == 12)
                    .count(),
                usize::from(include_usage)
            );
        } else {
            let value: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(value["id"], "resp_bridge");
            assert_eq!(value["choices"][0]["message"]["content"], "ok");
            assert_eq!(value["usage"]["completion_tokens"], 2);
        }
        let row: (String, String, String) = sqlx::query_as(
            "SELECT endpoint,upstream_endpoint,actual_cost FROM native_usage_history WHERE id=?",
        )
        .bind(id)
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(
            row,
            (
                "/v1/chat/completions".into(),
                "/v1/responses".into(),
                "0.00000720".into()
            )
        );
    }
    let cursor = json!({"model":"gpt-4.1-mini","stream":false,"input":"cursor","max_output_tokens":2,
        "prompt_cache_key":"body-key","metadata":{"remove":true},"stream_options":{}});
    let request = Request::post("/v1/chat/completions")
        .header("x-api-key", k["data"]["key"].as_str().unwrap())
        .body(Body::from(cursor.to_string()))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), 200);
    let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap()["choices"][0]["message"]["content"],
        "ok"
    );
    let (status,raw)=api(&app,"POST","admin/accounts",Some(json!({"platform":"openai","type":"apikey","name":"raw fallback test","priority":1,"group_ids":[group],
        "extra":{"openai_responses_mode":"force_chat_completions"},"credentials":{"base_url":origin,"api_key":"synthetic-raw"}})),admin["access_token"].as_str()).await;
    assert_eq!(status, 200, "{raw}");
    let payload = json!({"model":"gpt-4.1-mini","max_tokens":2,"messages":[{"role":"developer","content":"Be brief."},{"role":"user","content":"hello"}],
        "tools":[{"type":"function","function":{"name":"lookup","parameters":{"type":"object"}}}]});
    let send = || {
        Request::post("/v1/chat/completions")
            .header("session-id", "fixture-switch")
            .header("idempotency-key", "shared-switch")
            .header("x-api-key", k["data"]["key"].as_str().unwrap())
            .body(Body::from(payload.to_string()))
            .unwrap()
    };
    let response = app.clone().oneshot(send()).await.unwrap();
    assert_eq!(response.status(), 200);
    let id = response.headers()["x-client-request-id"].to_str().unwrap();
    let row:(String,String,i64)=sqlx::query_as("SELECT upstream_endpoint,actual_cost,(SELECT count(*) FROM wallet_usage_debits d WHERE d.key_id=m.key_id AND d.request_tag=m.request_tag) FROM native_usage_history m WHERE id=?")
        .bind(id).fetch_one(&db).await.unwrap();
    assert_eq!(row, ("/v1/responses".into(), "0.00000720".into(), 1));
    assert_eq!(attempts.load(std::sync::atomic::Ordering::Relaxed), 1);
    assert_eq!(app.oneshot(send()).await.unwrap().status(), 409);
    server.abort();
}

#[tokio::test]
async fn openai_group_messages_dispatch_uses_group_for_selection_and_account_for_egress() {
    async fn chat(
        axum::extract::State(failovers): axum::extract::State<
            std::sync::Arc<std::sync::atomic::AtomicUsize>,
        >,
        headers: HeaderMap,
        Json(body): Json<Value>,
    ) -> axum::response::Response {
        if headers["authorization"] == "Bearer synthetic-subscription"
            && body.to_string().contains("switch-fixture")
        {
            failovers.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({"error":{"message":"unavailable"}})),
            )
                .into_response();
        }
        assert_eq!(body["model"], "gpt-4.1");
        assert_eq!(body["reasoning_effort"], "low");
        if body["stream"] == true {
            assert_eq!(body["stream_options"]["include_usage"], true);
            let delta = json!({"id":"chatcmpl-openai","model":body["model"],"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]});
            let usage = json!({"id":"chatcmpl-openai","model":body["model"],"choices":[],"usage":{"prompt_tokens":10,"completion_tokens":2,"total_tokens":12}});
            return (
                [("content-type", "text/event-stream")],
                format!("data: {delta}\n\ndata: {usage}\n\ndata: [DONE]\n\n"),
            )
                .into_response();
        }
        Json(
            json!({"id":"chatcmpl-openai","model":body["model"],"choices":[{"message":{"role":"assistant","content":"ok"},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":2}}),
        ).into_response()
    }
    async fn responses(Json(body): Json<Value>) -> impl IntoResponse {
        assert_eq!(body["model"], "gpt-4.1-mini");
        assert_eq!(body["reasoning"]["effort"], "medium");
        assert_eq!(body["stream"], true);
        let start = json!({"type":"response.created","response":{"id":"resp_openai","model":body["model"]}});
        let text = json!({"type":"response.output_text.delta","delta":"ok","output_index":0});
        let result = json!({"type":"response.completed","response":{"object":"response","id":"resp_openai","status":"completed","model":body["model"],"output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"ok"}]}],"usage":{"input_tokens":10,"output_tokens":2}}});
        (
            [("content-type", "text/event-stream")],
            format!("data: {start}\n\ndata: {text}\n\ndata: {result}\n\n"),
        )
    }
    async fn input_tokens(headers: HeaderMap, Json(body): Json<Value>) -> impl IntoResponse {
        assert_eq!(headers["authorization"], "Bearer synthetic-provider");
        assert!(!headers.contains_key("cookie"));
        assert!(!headers.contains_key("x-api-key"));
        assert_eq!(body["model"], "gpt-4.1");
        assert!(body.get("max_tokens").is_none());
        assert!(body.get("stream").is_none());
        match body["input"][0]["content"][0]["text"].as_str().unwrap() {
            "unsupported" => (
                StatusCode::NOT_FOUND,
                Json(json!({"error":{"message":"input_tokens not found"}})),
            ),
            "missing" => (StatusCode::OK, Json(json!({}))),
            _ => (StatusCode::OK, Json(json!({"input_tokens":19}))),
        }
    }
    let (dir, _, db) = native_fixture().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let failovers = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let upstream_failovers = failovers.clone();
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new()
                .route(
                    "/v1/responses/input_tokens",
                    axum::routing::post(input_tokens),
                )
                .route("/v1/chat/completions", axum::routing::post(chat))
                .route("/v1/responses", axum::routing::post(responses))
                .with_state(upstream_failovers),
        )
        .await
        .unwrap()
    });
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let app = easyapi::router_with_transports(
        store,
        chrono_tz::UTC,
        None,
        "0.000001",
        true,
        easyapi::OpenAiWsConfig::new(false, 2, Some(&origin)).unwrap(),
    )
    .unwrap();
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let group = "00000000-0000-7000-8000-000000000001";
    sqlx::query("UPDATE groups SET platform='openai' WHERE id=?")
        .bind(group)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    let token = admin["access_token"].as_str();
    let (status, key) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"group_id":group,"name":"dispatch"})),
        member["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200);
    let send = |model: &str, effort: Option<&str>, stream: bool| {
        let mut body = json!({"model":model,"stream":stream,"max_tokens":16,"messages":[{"role":"user","content":"hello"}]});
        if let Some(value) = effort {
            body["output_config"] = json!({"effort":value});
        }
        Request::post("/v1/messages")
            .header("x-api-key", key["data"]["key"].as_str().unwrap())
            .header("idempotency-key", format!("{model}-{stream}"))
            .body(Body::from(body.to_string()))
            .unwrap()
    };
    assert_eq!(
        app.clone()
            .oneshot(send("claude-opus-custom", None, false))
            .await
            .unwrap()
            .status(),
        403
    );
    let malformed = Request::post("/v1/messages")
        .header("x-api-key", key["data"]["key"].as_str().unwrap())
        .body(Body::from("{"))
        .unwrap();
    assert_eq!(app.clone().oneshot(malformed).await.unwrap().status(), 403);
    let count_key = key["data"]["key"].as_str().unwrap();
    assert_eq!(count_tokens::count(&app, count_key, "{").await.0, 403);
    let cfg = json!({"allow_messages_dispatch":true,"messages_dispatch_model_config":{"opus_mapped_model":"gpt-4.1-mini","exact_model_mappings":{"claude-opus-custom":"gpt-4.1"}}});
    let (status, result) = api(
        &app,
        "PUT",
        &format!("admin/groups/{group}"),
        Some(cfg),
        token,
    )
    .await;
    assert_eq!(status, 200, "{result}");
    for (name, mode, rules) in [
        (
            "chat",
            "force_chat_completions",
            json!({"gpt-4.1":"gpt-4.1-mini","claude-opus-custom":"gpt-4.1"}),
        ),
        (
            "responses",
            "force_responses",
            json!({"gpt-4.1-mini":"gpt-4.1"}),
        ),
    ] {
        let (status,result)=api(&app,"POST","admin/accounts",Some(json!({"platform":"openai","type":"apikey","name":name,"group_ids":[group],"extra":{"openai_responses_mode":mode},"credentials":{"base_url":origin,"api_key":"synthetic-provider","model_mapping":rules}})),token).await;
        assert_eq!(status, 200, "{result}");
    }
    for (text, status) in [("hello", 200), ("missing", 502), ("unsupported", 404)] {
        let body = json!({"model":"claude-opus-custom","max_tokens":100,"messages":[{"role":"user","content":text}]});
        let (actual, value) = count_tokens::count(&app, count_key, &body.to_string()).await;
        assert_eq!(actual, status, "{value}");
        if actual == 200 {
            assert_eq!(value, json!({"input_tokens":19}));
        }
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM message_calls")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    let retired = app
        .clone()
        .oneshot(send("gpt-5.5", None, false))
        .await
        .unwrap();
    assert_eq!(retired.status(), 400);
    let reason: Value =
        serde_json::from_slice(&to_bytes(retired.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(reason["error"]["type"], "invalid_request_error");
    assert_eq!(
        app.clone()
            .oneshot(send("unsupported-name", None, false))
            .await
            .unwrap()
            .status(),
        404
    );
    for (model, endpoint, effort) in [
        ("claude-opus-custom", "/v1/chat/completions", Some("low")),
        ("claude-opus-other", "/v1/responses", None),
    ] {
        for stream in [false, true] {
            let res = app
                .clone()
                .oneshot(send(model, effort, stream))
                .await
                .unwrap();
            assert_eq!(res.status(), 200);
            let id = res.headers()["x-client-request-id"]
                .to_str()
                .unwrap()
                .to_owned();
            let bytes = to_bytes(res.into_body(), 65536).await.unwrap();
            if stream {
                let frames: Vec<Value> = std::str::from_utf8(&bytes)
                    .unwrap()
                    .lines()
                    .filter_map(|v| v.strip_prefix("data: "))
                    .map(|v| serde_json::from_str(v).unwrap())
                    .collect();
                assert_eq!(frames[0]["message"]["model"], model);
                assert!(frames.iter().any(|e| e["delta"]["text"] == "ok"));
                assert_eq!(frames.last().unwrap()["type"], "message_stop");
            } else {
                let payload: Value = serde_json::from_slice(&bytes).unwrap();
                assert_eq!(payload["model"], model);
                assert_eq!(payload["content"][0]["text"], "ok");
            }
            let paths:(String,String)=sqlx::query_as("SELECT endpoint,upstream_endpoint FROM native_usage_history WHERE id=? AND provider_messages=1 AND chat_platform IS NULL").bind(id).fetch_one(&db).await.unwrap();
            assert_eq!(paths, ("/v1/messages".into(), endpoint.into()));
            assert_eq!(
                app.clone()
                    .oneshot(send(model, effort, stream))
                    .await
                    .unwrap()
                    .status(),
                409
            );
        }
    }
    // The primary group grants access. The selected account and its eligible billing group price the turn.
    let secondary = uuid::Uuid::now_v7().to_string();
    sqlx::query(
        "INSERT INTO groups(id,name,platform,subscription_type,rate_units,config,admin_config)
        SELECT ?,'Messages subscription','openai','subscription',5000,
          json_set(config,'$.daily_limit_usd',1),admin_config FROM groups WHERE id=?",
    )
    .bind(&secondary)
    .bind(group)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO user_subscriptions(id,user_id,group_id,starts_at_us,expires_at_us,daily_usage)
        VALUES('compat-sub','b',?,unixepoch()*1000000,(unixepoch()+86400)*1000000,'0')",
    )
    .bind(&secondary)
    .execute(&db)
    .await
    .unwrap();
    let path = format!("admin/api-keys/{}", key["data"]["id"].as_str().unwrap());
    assert_eq!(
        api(
            &app,
            "PUT",
            &path,
            Some(json!({"group_ids":[group,secondary]})),
            token
        )
        .await
        .0,
        200
    );
    sqlx::query("UPDATE upstream_account_data SET schedulable=0")
        .execute(&db)
        .await
        .unwrap();
    for (name, pool, credential) in [
        ("wallet", group, "synthetic-wallet"),
        ("subscription", &secondary, "synthetic-subscription"),
    ] {
        assert_eq!(api(&app,"POST","admin/accounts",Some(json!({"platform":"openai","type":"apikey","name":name,"group_ids":[pool],
            "extra":{"openai_responses_mode":"force_chat_completions"},"credentials":{"base_url":origin,"api_key":credential}})),token).await.0,200);
    }
    for (id, expected_group, sub, rate) in [
        (
            "single-binding",
            secondary.as_str(),
            Some("compat-sub"),
            50_000_000_i64,
        ),
        (
            "ranked-fixture",
            secondary.as_str(),
            Some("compat-sub"),
            50_000_000_i64,
        ),
        (
            "cross-platform",
            secondary.as_str(),
            Some("compat-sub"),
            50_000_000,
        ),
        ("switch-fixture", group, None, 100_000_000),
        ("expired-fixture", group, None, 100_000_000),
    ] {
        if matches!(id, "single-binding" | "ranked-fixture") {
            let bindings = if id == "single-binding" {
                json!([secondary])
            } else {
                json!([group, secondary])
            };
            sqlx::query("UPDATE personal_keys SET group_id=?,ordered_groups=? WHERE id=?")
                .bind(group)
                .bind(bindings.to_string())
                .bind(key["data"]["id"].as_str().unwrap())
                .execute(&db)
                .await
                .unwrap();
        }
        if id == "cross-platform" || id == "switch-fixture" {
            sqlx::query("UPDATE groups SET platform=? WHERE id=?")
                .bind(if id == "cross-platform" {
                    "kimi"
                } else {
                    "openai"
                })
                .bind(group)
                .execute(&db)
                .await
                .unwrap();
        }
        if id == "expired-fixture" {
            sqlx::query("UPDATE user_subscriptions SET expires_at_us=unixepoch()*1000000 WHERE id='compat-sub'").execute(&db).await.unwrap();
        }
        let chat_path = if id == "single-binding" {
            "/chat/completions"
        } else {
            "/v1/chat/completions"
        };
        for path in ["/v1/responses", chat_path, "/v1/messages"] {
            let is_messages = path == "/v1/messages";
            let body = if is_messages {
                json!({"model":"gpt-4.1","max_tokens":16,"messages":[{"role":"user","content":id}],
                    "output_config":{"effort":"low"}})
            } else if path == chat_path {
                json!({"model":"gpt-4.1","max_tokens":16,"messages":[{"role":"user","content":id}],
                    "reasoning_effort":"low"})
            } else {
                json!({"model":"gpt-4.1","max_output_tokens":16,"input":id,
                    "reasoning":{"effort":"low"}})
            };
            let request = || {
                Request::post(path)
                    .header("x-api-key", count_key)
                    .header(
                        "idempotency-key",
                        format!("{id}-{}", path.rsplit('/').next().unwrap()),
                    )
                    .body(Body::from(body.to_string()))
                    .unwrap()
            };
            let ledger_counts = || {
                sqlx::query_as::<_, (i64, i64, i64)>(
                    "SELECT (SELECT count(*) FROM wallet_usage_debits),
                        (SELECT count(*) FROM subscription_usage_charges),
                        (SELECT count(*) FROM native_usage_history)",
                )
                .fetch_one(&db)
            };
            let before = if id == "cross-platform" {
                Some(ledger_counts().await.unwrap())
            } else {
                None
            };
            let res = app.clone().oneshot(request()).await.unwrap();
            if let Some(before) = before {
                assert_eq!(res.status(), 403, "{path}");
                assert_eq!(ledger_counts().await.unwrap(), before, "{path}");
                continue;
            }
            assert_eq!(res.status(), 200, "{id}");
            let receipt = res.headers()["x-client-request-id"].to_str().unwrap();
            let (actual_group, subscription, multiplier, account, charges, debits): (String, Option<String>, i64, String, i64, i64) = sqlx::query_as(
                "SELECT m.group_id,m.subscription_id,m.rate_e8,a.name,
                 (SELECT count(*) FROM subscription_usage_charges WHERE receipt_id=m.id),
                 (SELECT count(*) FROM wallet_usage_debits d WHERE d.key_id=m.key_id AND d.request_tag=m.request_tag)
                 FROM native_usage_history m JOIN upstream_accounts a ON a.id=m.account_id
                 WHERE m.id=? AND m.provider_messages=?",
            ).bind(receipt).bind(is_messages).fetch_one(&db).await.unwrap();
            assert_eq!(
                (actual_group.as_str(), subscription.as_deref(), multiplier),
                (expected_group, sub, rate)
            );
            assert_eq!(
                account,
                if sub.is_some() {
                    "subscription"
                } else {
                    "wallet"
                }
            );
            assert_eq!(
                (charges, debits),
                if sub.is_some() { (1, 0) } else { (0, 1) }
            );
            assert_eq!(app.clone().oneshot(request()).await.unwrap().status(), 409);
        }
    }
    assert!(failovers.load(std::sync::atomic::Ordering::Relaxed) > 0);
    server.abort();
}

#[tokio::test]
async fn messages_session_recovers_once_and_keeps_one_debit_per_turn() {
    exercise_messages_session(false).await;
}

#[tokio::test]
async fn messages_digest_recovers_long_history_and_keeps_one_debit_per_turn() {
    exercise_messages_session(true).await;
}

async fn exercise_messages_session(inferred: bool) {
    use std::sync::{Arc, Mutex};
    let (dir, _, db) = native_fixture().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let requests = seen.clone();
    let handler = move |headers: HeaderMap, Json(body): Json<Value>| {
        let requests = requests.clone();
        async move {
            let mut calls = requests.lock().unwrap();
            calls.push((headers["session_id"].clone(), body.clone()));
            let n = calls.len();
            if !inferred && (n == 5 || n == 6) {
                assert_eq!(headers.get("conversation_id"), headers.get("session_id"));
            } else {
                assert!(headers.get("conversation_id").is_none());
            }
            if n == 3 || n == 5 {
                let (code, msg) = if n == 3 {
                    (404, "previous_response_not_found")
                } else {
                    (400, "unsupported parameter previous_response_id")
                };
                return (
                    axum::http::StatusCode::from_u16(code).unwrap(),
                    Json(json!({"error":{"message":msg}})),
                )
                    .into_response();
            }
            let end = json!({"type":"response.completed","response":{"id":format!("resp_turn{n}"),"object":"response","model":body["model"],"status":"completed","output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"ok"}]}],"usage":{"input_tokens":10,"output_tokens":2}}});
            (
                [("content-type", "text/event-stream")],
                format!("data: {end}\n\n"),
            )
                .into_response()
        }
    };
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new().route("/v1/responses", axum::routing::post(handler)),
        )
        .await
        .unwrap()
    });
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let app = easyapi::router_with_transports(
        store,
        chrono_tz::UTC,
        None,
        "0.000001",
        true,
        easyapi::OpenAiWsConfig::new(false, 2, Some(&origin)).unwrap(),
    )
    .unwrap();
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let group = "00000000-0000-7000-8000-000000000001";
    sqlx::query("UPDATE groups SET platform='openai' WHERE id=?")
        .bind(group)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    let (status,result)=api(&app,"PUT",&format!("admin/groups/{group}"),Some(json!({"allow_messages_dispatch":true,"messages_dispatch_model_config":{"opus_mapped_model":"gpt-5.6-sol"}})),admin["access_token"].as_str()).await;
    assert_eq!(status, 200, "{result}");
    let (status,result)=api(&app,"POST","admin/accounts",Some(json!({"platform":"openai","type":"apikey","name":"session","group_ids":[group],"extra":{"openai_responses_mode":"force_responses"},"credentials":{"base_url":origin,"api_key":"synthetic-session-upstream"}})),admin["access_token"].as_str()).await;
    assert_eq!(status, 200, "{result}");
    let mut keys = Vec::new();
    for name in ["first", "second"] {
        let (status, key) = api(
            &app,
            "POST",
            "keys",
            Some(json!({"name":name,"group_id":group})),
            member["access_token"].as_str(),
        )
        .await;
        assert_eq!(status, 200, "{key}");
        keys.push(key["data"]["key"].as_str().unwrap().to_owned());
    }
    let mut history = Vec::new();
    if inferred {
        for i in 0..7 {
            history.push(json!({"role":"user","content":format!("earlier {i}")}));
            history.push(json!({"role":"assistant","content":format!("ack {i}")}));
        }
    }
    for n in 0..6 {
        history.push(json!({"role":"user","content":format!("turn {n}")}));
        let mut body = json!({"model":"claude-opus-custom","max_tokens":16,"stream":n%2==1,"messages":history});
        if !inferred {
            body["prompt_cache_key"] = "synthetic-session".into();
        }
        let mut req = Request::post("/v1/messages")
            .header("x-api-key", &keys[usize::from(n == 5)])
            .header("idempotency-key", format!("session-{n}"));
        if !inferred && n == 3 {
            req = req
                .header("session-id", "synthetic-session")
                .header("conversation_id", "lower-priority");
        }
        let req = req.body(Body::from(body.to_string())).unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status(), 200);
        let id = res.headers()["x-client-request-id"]
            .to_str()
            .unwrap()
            .to_owned();
        let bytes = to_bytes(res.into_body(), 65536).await.unwrap();
        if n % 2 == 1 {
            assert!(
                std::str::from_utf8(&bytes)
                    .unwrap()
                    .contains("message_stop")
            );
        } else {
            let reply: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(reply["content"][0]["text"], "ok");
        }
        let count:i64=sqlx::query_scalar("SELECT count(*) FROM native_usage_history u JOIN wallet_usage_debits d ON u.key_id=d.key_id AND u.request_tag=d.request_tag WHERE u.id=?").bind(id).fetch_one(&db).await.unwrap();
        assert_eq!(count, 1);
        history.push(json!({"role":"assistant","content":"ok"}));
    }
    let calls = seen.lock().unwrap();
    assert_eq!(calls.len(), 8);
    let lengths = if inferred {
        [12, 1, 1, 12, 1, 21, 23, 12]
    } else {
        [1, 1, 1, 5, 1, 7, 9, 11]
    };
    let ids = [
        None,
        Some("resp_turn1"),
        Some("resp_turn2"),
        None,
        Some("resp_turn4"),
        None,
        None,
        None,
    ];
    for (i, (_, b)) in calls.iter().enumerate() {
        let seed = b["prompt_cache_key"].as_str().unwrap();
        if inferred {
            assert!(seed.starts_with("anthropic-digest-"));
            assert_eq!(
                seed == calls[0].1["prompt_cache_key"].as_str().unwrap(),
                i != 7
            );
        } else {
            assert_eq!(seed, "synthetic-session");
        }
        assert_eq!(b["previous_response_id"].as_str(), ids[i]);
        let items = b["input"].as_array().unwrap();
        assert_eq!(items.len(), lengths[i] + 1);
        let user_turn = [0, 1, 2, 2, 3, 3, 4, 5][i];
        assert_eq!(
            items.last().unwrap()["content"][0]["text"],
            format!("turn {user_turn}")
        );
        if inferred {
            let first = [
                "ack 1",
                "turn 1",
                "turn 2",
                "ack 3",
                "turn 3",
                "earlier 0",
                "earlier 0",
                "ack 6",
            ][i];
            assert_eq!(items[1]["content"][0]["text"], first);
        }
        assert_eq!(items[0]["role"], "developer");
        assert!(
            items[0]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("<sub2api-claude-code-todo-guard>")
        );
    }
    assert!(calls[..7].iter().all(|c| c.0 == calls[0].0));
    assert_ne!(calls[7].0, calls[0].0);
    server.abort();
}

#[tokio::test]
async fn openai_count_messages_chat_and_responses_share_affinity_and_paid_calls_use_token_cost() {
    const GROUP: &str = "00000000-0000-7000-8000-000000000001";
    const MODEL: &str = "gpt-4.1-mini";
    async fn count(headers: HeaderMap) -> Json<Value> {
        let n = match headers["authorization"].to_str().unwrap() {
            "Bearer synthetic-first" => 13,
            "Bearer synthetic-cheap" => 17,
            _ => panic!("unexpected fixture account"),
        };
        Json(json!({"input_tokens":n}))
    }
    async fn chat(Json(body): Json<Value>) -> axum::response::Response {
        let usage = json!({"prompt_tokens":10,"completion_tokens":2,"total_tokens":12});
        if body["stream"] == true {
            let delta = json!({"id":"chatcmpl-schedule","model":MODEL,"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]});
            let end = json!({"id":"chatcmpl-schedule","model":MODEL,"choices":[],"usage":usage});
            return (
                [("content-type", "text/event-stream")],
                format!("data: {delta}\n\ndata: {end}\n\ndata: [DONE]\n\n"),
            )
                .into_response();
        }
        Json(
            json!({"id":"chatcmpl-schedule","model":MODEL,"object":"chat.completion",
            "choices":[{"message":{"role":"assistant","content":"ok"},"finish_reason":"stop"}],
            "usage":usage}),
        )
        .into_response()
    }
    let (dir, _, db) = native_fixture().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let upstream = Router::new()
        .route("/v1/chat/completions", axum::routing::post(chat))
        .route("/v1/responses/input_tokens", axum::routing::post(count));
    let server = tokio::spawn(async move { axum::serve(listener, upstream).await.unwrap() });
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let app = easyapi::router_with_transports(
        store,
        chrono_tz::UTC,
        None,
        "0.000001",
        true,
        easyapi::OpenAiWsConfig::new(false, 2, Some(&origin)).unwrap(),
    )
    .unwrap();
    sqlx::raw_sql("UPDATE groups SET platform='openai',config=json_set(config,'$.allow_messages_dispatch',json('true'));
        UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='b'").execute(&db).await.unwrap();
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    for (name, priority, rate) in [("first", 1, 2.0), ("cheap", 20, 0.1)] {
        let (status, account) = api(&app, "POST", "admin/accounts", Some(json!({
            "name":name,"platform":"openai","type":"apikey","concurrency":2,"priority":priority,
            "rate_multiplier":rate,"group_ids":[GROUP],"extra":{"openai_responses_mode":"force_chat_completions",
                "privacy_mode":if name == "cheap" { "training_off" } else { "unset" }},
            "credentials":{"api_key":format!("synthetic-{name}"),"base_url":origin}
        })), admin["access_token"].as_str()).await;
        assert_eq!(status, 200, "{account}");
    }
    let (status, settings) = api(&app,"PUT","admin/settings",Some(json!({
        "openai_advanced_scheduler_enabled":true,"openai_advanced_scheduler_lb_top_k":"1",
        "openai_advanced_scheduler_weight_upstream_cost":"20","openai_advanced_scheduler_weight_priority":"1",
        "openai_advanced_scheduler_weight_error_rate":"0","openai_advanced_scheduler_weight_ttft":"0"
    })),admin["access_token"].as_str()).await;
    assert_eq!(status, 200, "{settings}");
    let (status, key) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"fixture","group_id":GROUP})),
        member["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200);
    let key = key["data"]["key"].as_str().unwrap();
    let first = json!({"role":"user","content":"first synthetic prompt"});
    let count_body = json!({"model":MODEL,"messages":[first],"max_tokens":8});
    assert_eq!(
        count_tokens::count(&app, key, &count_body.to_string()).await,
        (200, json!({"input_tokens":13}))
    );
    let chat_body = json!({"model":MODEL,"messages":[first,{"role":"assistant","content":"ok"},
        {"role":"user","content":"follow-up"}],"max_completion_tokens":8});
    let mut costs = Vec::new();
    for (path, id, expected) in [
        ("/v1/messages", "messages-follow", "first"),
        ("/v1/chat/completions", "follow", "first"),
        ("/v1/messages", "messages-fresh", "cheap"),
        ("/chat/completions", "fresh", "cheap"),
        ("/responses", "responses-follow", "first"),
        ("/v1/responses", "responses-fresh", "cheap"),
    ] {
        let mut req = Request::post(path)
            .header("x-api-key", key)
            .header("idempotency-key", id);
        if id.ends_with("fresh") {
            req = req.header("x-session-id", format!("fixture-{id}"));
        }
        let mut body = chat_body.clone();
        if path.ends_with("/responses") {
            body = json!({"model":MODEL,"input":chat_body["messages"],"max_output_tokens":8});
        } else if path == "/v1/messages" {
            body.as_object_mut()
                .unwrap()
                .remove("max_completion_tokens");
            body["max_tokens"] = 8.into();
        }
        let response = app
            .clone()
            .oneshot(req.body(Body::from(body.to_string())).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), 200, "{id}");
        let receipt = response.headers()["x-client-request-id"].to_str().unwrap();
        let (name, cost): (String, String) = sqlx::query_as(
            "SELECT a.name,h.actual_cost FROM native_usage_history h
            JOIN upstream_accounts a ON a.id=h.account_id WHERE h.id=? AND h.state='settled'",
        )
        .bind(receipt)
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(name, expected);
        costs.push(cost);
    }
    assert!(costs.iter().all(|cost| cost == &costs[0]));
    // The content-derived session belongs to "first". Mark its two deadlines
    // so a replacement that silently renews either is observable.
    let (tag, priority, expiry): (Vec<u8>, i64, i64) = sqlx::query_as(
        "UPDATE openai_search_sessions SET priority_until=unixepoch()+900,expires_at=unixepoch()+1000
         WHERE group_id=? AND account_id=(SELECT id FROM upstream_accounts WHERE name='first')
         RETURNING session_tag,priority_until,expires_at",
    )
    .bind(GROUP)
    .fetch_one(&db)
    .await
    .unwrap();
    sqlx::query("UPDATE groups SET rate_units=10000,admin_config=json_set(admin_config,
        '$.profit_control_enabled',json('true'),'$.profit_min_margin',0,'$.profit_safety_buffer',0) WHERE id=?")
        .bind(GROUP).execute(&db).await.unwrap();
    for (request, first_rate, expected) in [
        ("over-ceiling", 20000, "cheap"),
        ("price-recovered", 2000, "first"),
        ("binding-expired", 20000, "cheap"),
        ("bound-disabled", 2000, "first"),
    ] {
        if request == "binding-expired" {
            sqlx::query("UPDATE openai_search_sessions SET priority_until=0,expires_at=0 WHERE group_id=? AND session_tag=?")
                .bind(GROUP).bind(&tag).execute(&db).await.unwrap();
        }
        if request == "bound-disabled" {
            sqlx::query("UPDATE upstream_account_data SET schedulable=0 WHERE account_id=(SELECT id FROM upstream_accounts WHERE name='cheap')")
                .execute(&db).await.unwrap();
        }
        sqlx::query("UPDATE upstream_account_data SET rate_units=? WHERE account_id=(SELECT id FROM upstream_accounts WHERE name='first')")
            .bind(first_rate).execute(&db).await.unwrap();
        let response = app
            .clone()
            .oneshot(
                Request::post("/v1/chat/completions")
                    .header("x-api-key", key)
                    .header("idempotency-key", request)
                    .body(Body::from(chat_body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        let receipt = response.headers()["x-client-request-id"].to_str().unwrap();
        let (served, debits): (String, i64) = sqlx::query_as(
            "SELECT a.name,(SELECT count(*) FROM wallet_usage_debits d WHERE d.key_id=h.key_id
             AND d.request_tag=h.request_tag AND d.amount='-'||h.actual_cost)
             FROM native_usage_history h JOIN upstream_accounts a ON a.id=h.account_id
             WHERE h.id=? AND h.state='settled'",
        )
        .bind(receipt)
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!((served.as_str(), debits), (expected, 1));
        let (bound, short, long): (String, i64, i64) = sqlx::query_as(
            "SELECT a.name,s.priority_until,s.expires_at FROM openai_search_sessions s
             JOIN upstream_accounts a ON a.id=s.account_id WHERE group_id=? AND session_tag=?",
        )
        .bind(GROUP)
        .bind(&tag)
        .fetch_one(&db)
        .await
        .unwrap();
        if request == "over-ceiling" {
            assert_eq!((bound.as_str(), short, long), ("first", priority, expiry));
        } else {
            assert_eq!(bound, expected);
            assert!(short > priority && long > expiry);
        }
    }
    sqlx::query("UPDATE upstream_account_data SET schedulable=1 WHERE account_id=(SELECT id FROM upstream_accounts WHERE name='cheap')")
        .execute(&db).await.unwrap();
    let mut body = count_body;
    body["prompt_cache_key"] = "fixture-fresh".into();
    assert_eq!(
        count_tokens::count(&app, key, &body.to_string()).await,
        (200, json!({"input_tokens":17}))
    );
    sqlx::query(
        "UPDATE groups SET config=json_set(config,'$.require_privacy_set',json('true')) WHERE id=?",
    )
    .bind(GROUP)
    .execute(&db)
    .await
    .unwrap();
    body.as_object_mut().unwrap().remove("prompt_cache_key");
    assert_eq!(
        count_tokens::count(&app, key, &body.to_string()).await,
        (200, json!({"input_tokens":17}))
    );
    let counts: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM message_calls),
        (SELECT count(*) FROM openai_search_sessions WHERE group_id=?)",
    )
    .bind(GROUP)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(counts, (10, 4));
    server.abort();
}

#[tokio::test]
async fn archived_deepseek_chat() {
    crate::archived_gateway::denied(
        "deepseek",
        "/v1/chat/completions",
        json!({"model": "alias", "messages": [{"role": "user", "content": "test"}]}),
    )
    .await;
}

#[tokio::test]
async fn archived_opencode_go_chat() {
    crate::archived_gateway::denied(
        "opencode_go",
        "/v1/chat/completions",
        json!({"model": "alias", "messages": [{"role": "user", "content": "test"}]}),
    )
    .await;
}

#[tokio::test]
async fn archived_kimi_chat() {
    crate::archived_gateway::denied(
        "kimi",
        "/v1/chat/completions",
        json!({"model": "alias", "messages": [{"role": "user", "content": "test"}]}),
    )
    .await;
}

#[tokio::test]
async fn archived_minimax_stream() {
    crate::archived_gateway::denied("minimax","/v1/messages",json!({"model": "MiniMax-M3", "messages": [{"role": "user", "content": "test"}], "max_tokens": 8, "stream": true})).await;
}

#[tokio::test]
async fn archived_zhipu_tools() {
    crate::archived_gateway::denied("zhipu","/v1/messages",json!({"model": "glm-5", "messages": [{"role": "user", "content": "test"}], "max_tokens": 8, "tools": [{"name": "echo", "input_schema": {"type": "object"}}]})).await;
}

#[tokio::test]
async fn archived_opencode_messages() {
    crate::archived_gateway::denied("opencode_go","/v1/messages",json!({"model": "alias", "messages": [{"role": "user", "content": "test"}], "max_tokens": 8})).await;
}

#[tokio::test]
async fn retired_group_effort_rules_neither_reject_nor_rewrite_requests() {
    let (dir, _, db) = native_fixture().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    async fn upstream(Json(body): Json<Value>) -> Json<Value> {
        assert_eq!(body["reasoning"]["effort"], "high");
        Json(
            json!({"id":"resp_effort","object":"response","status":"completed",
            "model":body["model"],"usage":{"input_tokens":10,"output_tokens":2},"output":[]}),
        )
    }
    let upstream = Router::new().route("/v1/responses", axum::routing::post(upstream));
    let server = tokio::spawn(async move { axum::serve(listener, upstream).await.unwrap() });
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
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let group = "00000000-0000-7000-8000-000000000001";
    sqlx::raw_sql("UPDATE groups SET platform='openai'; UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='b'").execute(&db).await.unwrap();

    let account = json!({"name":"effort","platform":"openai","type":"apikey","group_ids":[group],
        "extra":{"openai_responses_mode":"force_responses"},
        "credentials":{"base_url":origin,"api_key":"synthetic-effort"}});
    let (status, _) = api(
        &app,
        "POST",
        "admin/accounts",
        Some(account),
        admin["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200);
    let (_, k) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"chat","group_id":group})),
        user["access_token"].as_str(),
    )
    .await;
    let key = k["data"]["key"].as_str().unwrap();

    for mode in ["deny", "downgrade"] {
        let legacy = json!({"max_reasoning_effort":"low","max_reasoning_effort_over_limit":mode,
            "reasoning_effort_mappings":[{"from":"high","to":"medium"}]});
        sqlx::query("UPDATE groups SET config=json_patch(config,?) WHERE id=?")
            .bind(legacy.to_string())
            .bind(group)
            .execute(&db)
            .await
            .unwrap();
        let body = json!({"model":"gpt-4.1-mini","input":"hello","max_output_tokens":32,
            "reasoning":{"effort":"high"}});
        let request = Request::post("/v1/responses")
            .header("x-api-key", key)
            .header("idempotency-key", mode)
            .body(Body::from(body.to_string()))
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), 200);
    }
    server.abort();
}
