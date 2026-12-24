use super::*;
use axum::response::IntoResponse;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[tokio::test]
async fn responses_http_accounts_for_unary_and_stream_without_enabling_ws() {
    let (dir, _, db) = native_fixture().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let primary_started = Arc::new(tokio::sync::Notify::new());
    let release_primary = Arc::new(tokio::sync::Notify::new());
    let backup_started = Arc::new(tokio::sync::Notify::new());
    let release_backup = Arc::new(tokio::sync::Notify::new());
    let calls = Arc::new(AtomicUsize::new(0));
    let upstream = {
        let primary_started = primary_started.clone();
        let release_primary = release_primary.clone();
        let backup_started = backup_started.clone();
        let release_backup = release_backup.clone();
        let calls = calls.clone();
        move |headers: axum::http::HeaderMap, axum::Json(req): axum::Json<Value>| {
            let primary_started = primary_started.clone();
            let release_primary = release_primary.clone();
            let backup_started = backup_started.clone();
            let release_backup = release_backup.clone();
            let calls = calls.clone();
            async move {
                calls.fetch_add(1, Ordering::SeqCst);
                let primary = headers["authorization"] == "Bearer synthetic-responses";
                if !primary {
                    assert_eq!(headers["authorization"], "Bearer secondary-responses");
                }
                if let Some(declared) = req["input"]
                    .as_str()
                    .and_then(|s| s.strip_prefix("declares-"))
                {
                    return axum::Json(json!({"id":"resp_declares","object":"response","status":"completed","model":declared,
                        "usage":{"input_tokens":10,"output_tokens":2},"output":[]})).into_response();
                }
                if matches!(
                    req["input"].as_str(),
                    Some(
                        "buffered"
                            | "buffered-switch"
                            | "buffered-invalid"
                            | "buffered-billed"
                            | "buffered-cut"
                            | "buffered-mismatch"
                            | "buffered-canceled"
                    )
                ) {
                    let input = req["input"].as_str().unwrap();
                    if input == "buffered-billed" {
                        let failed = json!({"type":"response.failed","response":{
                            "id":"resp_billed","object":"response","status":"failed","model":"gpt-4.1-mini",
                            "error":{"type":"server_error","message":"temporary failure"},
                            "usage":{"input_tokens":10,"output_tokens":1}
                        }});
                        return (
                            [("content-type", "text/event-stream")],
                            format!("data: {failed}\n\n"),
                        )
                            .into_response();
                    }
                    if input == "buffered-invalid" || input == "buffered-switch" && primary {
                        let err = if input == "buffered-invalid" {
                            json!({"code":"invalid_request","type":"invalid_request_error","message":"unknown field"})
                        } else {
                            json!({"type":"server_error","message":"temporary failure"})
                        };
                        let frame = json!({"type":"response.failed","response":{"error":err}});
                        return (
                            [("content-type", "text/event-stream")],
                            format!("data: {frame}\n\n"),
                        )
                            .into_response();
                    }
                    let delta = json!({"type":"response.output_text.delta","delta":"hello"});
                    let (kind, status) = match input {
                        "buffered-mismatch" => ("response.done", "incomplete"),
                        "buffered-canceled" => ("response.cancelled", "canceled"),
                        _ => ("response.completed", "completed"),
                    };
                    let terminal = json!({"type":kind,"response":{"id":"resp_buffered","object":"response","status":status,"model":"gpt-4.1-mini","output":[],"usage":{"input_tokens":10,"output_tokens":2}}});
                    let wire = if input == "buffered-cut" {
                        format!("data: {delta}\n\n")
                    } else {
                        format!("data: {delta}\r\ndata: {terminal}\r\n\r\ndata: [DONE]\n\n")
                    };
                    return (
                        [("content-type", "text/plain"), ("etag", "source-digest")],
                        wire,
                    )
                        .into_response();
                }
                if req["input"] == "transfer-fault" && primary {
                    // Exercise the receipt trigger independently of repeated model failures.
                    return (axum::http::StatusCode::NOT_IMPLEMENTED, "try another")
                        .into_response();
                }
                if primary && req["input"] == "heartbeat-switch" {
                    let release = release_backup.clone();
                    let body = futures_util::stream::once(async move {
                        release.notified().await;
                        Ok::<_, std::io::Error>(
                            "data: {\"type\":\"response.failed\",\"response\":{\"error\":{\"type\":\"server_error\"}}}\n\n",
                        )
                    });
                    return (
                        [
                            ("content-type", "text/event-stream"),
                            ("x-request-id", "heartbeat-primary"),
                        ],
                        Body::from_stream(body),
                    )
                        .into_response();
                }
                if matches!(
                    req["input"].as_str(),
                    Some("stream-policy" | "stream-billed-policy")
                ) {
                    let mut failed = json!({"type":"response.failed","response":{"error":{"type":"invalid_request_error","code":"context_length_exceeded","message":"context window exceeded"}}});
                    if req["input"] == "stream-billed-policy" {
                        let response = &mut failed["response"];
                        response["model"] = req["model"].clone();
                        response["object"] = json!("response");
                        response["status"] = json!("failed");
                        response["id"] = json!("resp_billed_policy");
                        response["usage"] = json!({"input_tokens":10,"output_tokens":0});
                    }
                    return (
                        [("content-type", "text/event-stream")],
                        format!("data: {failed}\n\n"),
                    )
                        .into_response();
                }
                if req["input"] == "stream-output" {
                    let created = json!({"type":"response.created","response":{"id":"resp_output","created_at":1700000002,"model":"fixture-earlier"}});
                    let text = json!({"type":"response.output_text.delta","delta":"hello"});
                    let done = json!({"type":"response.done","response":{"id":"resp_output","object":"response","status":"completed","model":req["model"],
                        "output":[],"created_at":null,"usage":{"input_tokens":4,"output_tokens":1}}});
                    return ([("content-type","text/event-stream")],format!(
                        "data: {created}\r\ndata: {text}\r\nid: seq3\r\nevent: response.done\r\ndata: {done}\r\ndata: [DONE]\r\n\r\n"
                    )).into_response();
                }
                if req["input"] == "stream-late" {
                    let delta = json!({"type":"response.output_text.delta","delta":"shown","response_id":"resp_late"});
                    let error = json!({"code":"slow_down","message":"Servers are overloaded"});
                    let bare = json!({"type":"error","error":error});
                    let end = json!({"type":"response.failed","response":{"id":"resp_late","object":"response","status":"failed","model":req["model"],
                         "error":error,"instructions":"fixture-private","metadata":{"extra":"fixture-private"},"output":[],
                         "usage":{"input_tokens":10,"output_tokens":1}}});
                    return (
                        [("content-type", "text/event-stream")],
                        format!("data: {delta}\n\ndata: {bare}\n\ndata: {end}\n\n"),
                    )
                        .into_response();
                }
                if primary
                    && matches!(
                        req["input"].as_str(),
                        Some("stream-switch" | "stream-empty")
                    )
                {
                    let end = if req["input"] == "stream-empty" {
                        json!({"type":"response.completed","response":{"id":"resp_hidden","object":"response","status":"completed","output":[]}})
                    } else {
                        json!({"type":"response.failed","response":{"id":"resp_hidden","error":{"type":"server_error","message":"temporarily unavailable"}}})
                    };
                    let start = json!({"type":"response.created","response":{"id":"resp_hidden"}});
                    let item = json!({"type":"response.output_item.added","item":{"type":"message","content":[]}});
                    return (
                        [
                            ("content-type", "text/event-stream"),
                            ("x-request-id", "discarded-attempt"),
                        ],
                        format!("data: {start}\n\ndata: {item}\n\ndata: {end}\n\n"),
                    )
                        .into_response();
                }
                if req["input"] == "switch" && primary {
                    primary_started.notify_one();
                    tokio::time::timeout(
                        std::time::Duration::from_secs(10),
                        release_primary.notified(),
                    )
                    .await
                    .unwrap();
                    return (axum::http::StatusCode::BAD_GATEWAY, "try another").into_response();
                }
                if req["input"] == "switch" && !primary {
                    backup_started.notify_one();
                    tokio::time::timeout(
                        std::time::Duration::from_secs(10),
                        release_backup.notified(),
                    )
                    .await
                    .unwrap();
                }
                if req["input"] == "bad-param" {
                    assert!(primary);
                    return (axum::http::StatusCode::BAD_REQUEST, axum::Json(json!({"error":{
                        "message":"Invalid effort for https://fixture.invalid/?key=sensitive","code":"bad_argument","param":"reasoning.effort","type":"invalid_request_error"},
                        "echoed_input":"server_is_overloaded"}))).into_response();
                }
                if req["input"] == "capacity" {
                    return (
                        axum::http::StatusCode::TOO_MANY_REQUESTS,
                        axum::Json(json!({"error":{
                        "code":"slow_down","message":"Servers are overloaded"}})),
                    )
                        .into_response();
                }
                if req["input"] == "context" {
                    assert!(primary);
                    return (
                        axum::http::StatusCode::PAYLOAD_TOO_LARGE,
                        axum::Json(json!({"error":{"code":"context_length_exceeded"}})),
                    )
                        .into_response();
                }
                assert!(!headers.contains_key("x-api-key") && !headers.contains_key("cookie"));
                assert_eq!(
                    req["model"],
                    if req["input"] == "recover" {
                        "gpt-4.1-nano"
                    } else {
                        "gpt-4.1-mini"
                    }
                );
                match req["input"].as_str() {
                    Some("overloaded") => {
                        return (
                            axum::http::StatusCode::from_u16(529).unwrap(),
                            [("retry-after", "5")],
                            "ignored",
                        )
                            .into_response();
                    }
                    Some("interrupted") => {
                        return ([("content-type","text/event-stream")], "event: response.created\ndata: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_fixture\",\"created_at\":1700000001}}\n\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"started\"}\n\n").into_response();
                    }
                    Some(
                        "hello" | "recover" | "switch" | "ttft" | "stream-switch" | "stream-empty"
                        | "heartbeat-switch",
                    ) => (),
                    _ => panic!("unexpected upstream input"),
                }
                assert!(req.get("type").is_none());
                let mut body = json!({"object":"response","id":"resp_fixture","status":"completed","model":"gpt-4.1-mini",
                    "output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"hello"}]}],
                    "usage":{"input_tokens":100,"output_tokens":10,"input_tokens_details":{"cached_tokens":20},"total_tokens":110}});
                if req["input"] == "recover" {
                    body["model"] = json!("gpt-4.1-nano-2025-04-14");
                    body["usage"]["input_tokens_details"]["cached_tokens"] = json!(21);
                }
                if req["input"] == "ttft" {
                    body["output"] = json!([]);
                }
                if req["stream"] == true {
                    let event = json!({"type":"response.completed","response":body});
                    return (
                        [
                            ("content-type", "text/event-stream"),
                            ("x-trace-id", "test-trace"),
                        ],
                        format!("event: response.completed\ndata: {event}\n\ndata: [DONE]\n\n"),
                    )
                        .into_response();
                }
                ([("x-trace-id", "test-trace")], axum::Json(body)).into_response()
            }
        }
    };
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new().route("/v1/responses", axum::routing::post(upstream)),
        )
        .await
        .unwrap();
    });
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
    sqlx::raw_sql("UPDATE groups SET platform='openai'; UPDATE users SET concurrency=5 WHERE id='b'; UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='b'").execute(&db).await.unwrap();
    let (status, _) = api(
        &app,
        "POST",
        "admin/accounts",
        Some(
            json!({"name":"OpenAI HTTP","concurrency":5,"type":"apikey","platform":"openai","group_ids":[group],
        "extra":{"upstream_request_id_header":"x-trace-id","openai_compact_mode":"auto"},"credentials":{"api_key":"synthetic-responses","base_url":origin}}),
        ),
        admin["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200);
    let (_, key) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"responses","group_id":group})),
        user["access_token"].as_str(),
    )
    .await;
    let key = key["data"]["key"].as_str().unwrap();
    let send = |path: &str, id: &str, body: Value| {
        app.clone().oneshot(
            Request::post(path)
                .header("x-api-key", key)
                .header("cookie", "synthetic")
                .header("idempotency-key", id)
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
    };
    for (stream, path) in [
        (false, "/responses"),
        (true, "/backend-api/codex/responses"),
    ] {
        let body =
            json!({"model":"gpt-4.1-mini","max_output_tokens":16,"input":"hello","stream":stream});
        let reply = send(path, path, body.clone()).await.unwrap();
        assert_eq!(reply.status(), 200);
        let id = reply.headers()["x-client-request-id"]
            .to_str()
            .unwrap()
            .to_owned();
        let wire = to_bytes(reply.into_body(), 65536).await.unwrap();
        if stream {
            let event = std::str::from_utf8(&wire)
                .unwrap()
                .lines()
                .filter_map(|line| line.strip_prefix("data: "))
                .find_map(|data| serde_json::from_str::<Value>(data).ok())
                .unwrap();
            assert_eq!(event["type"], "response.completed");
            assert!(event["response"]["created_at"].as_i64().unwrap() > 0);
        } else {
            assert_eq!(
                serde_json::from_slice::<Value>(&wire).unwrap()["output"][0]["content"][0]["text"],
                "hello"
            );
        }
        assert_eq!(
            send("/v1/responses", path, body).await.unwrap().status(),
            409
        );
        let (kind, cost, trace): (String, String, String) = sqlx::query_as(
            "SELECT kind,actual_cost,upstream_request_id FROM native_usage_history WHERE id=?",
        )
        .bind(&id)
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(
            (kind.as_str(), cost.as_str()),
            (if stream { "stream" } else { "sync" }, "0.00005000")
        );
        assert_eq!(trace, "test-trace");
        let measured: Option<i64> =
            sqlx::query_scalar("SELECT first_token_ms FROM message_calls WHERE id=?")
                .bind(&id)
                .fetch_one(&db)
                .await
                .unwrap();
        assert_eq!(measured.is_some(), stream); // This fixture first exposes visible text in the completion event.

        let (status, list) = api(
            &app,
            "GET",
            &format!("usage?request_type={kind}"),
            None,
            user["access_token"].as_str(),
        )
        .await;
        assert_eq!(status, 200);
        let row = &list["data"]["items"][0];
        assert_eq!(row["first_token_ms"].as_i64(), measured);
        assert_eq!(row["openai_ws_mode"], false);
        assert_eq!(row["stream"], stream);
        assert_eq!(row["inbound_endpoint"], "/v1/responses");
        let (status, list) = api(
            &app,
            "GET",
            &format!("admin/usage?request_type={kind}"),
            None,
            admin["access_token"].as_str(),
        )
        .await;
        assert_eq!(status, 200);
        let record = &list["data"]["items"][0];
        assert_eq!(record["id"], id);
        assert_eq!(record["upstream_endpoint"], "/v1/responses");
        assert_eq!(record["upstream_request_id"], "test-trace");
    }
    for (index, intent) in [
        json!({"model":"gpt-image-1"}),
        json!({"tools":[{"type":"image_generation"}]}),
        json!({"tool_choice":{"tool":{"function":{"namespace":"image_gen","name":"imagegen"}}}}),
    ]
    .into_iter()
    .enumerate()
    {
        let mut body = json!({"model":"gpt-4.1-mini","input":"fixture"});
        body.as_object_mut()
            .unwrap()
            .extend(intent.as_object().unwrap().clone());
        let reply = send("/v1/responses", &format!("image-denied-{index}"), body)
            .await
            .unwrap();
        assert_eq!(reply.status(), 403);
        let data: Value =
            serde_json::from_slice(&to_bytes(reply.into_body(), 2048).await.unwrap()).unwrap();
        assert_eq!(
            data,
            json!({"error":{"type":"permission_error","message":"Image generation is not enabled for this group"}})
        );
    }
    for (field, value, msg) in [
        ("stream", json!("true"), "invalid stream field type"),
        (
            "previous_response_id",
            json!("msg_fixture"),
            "previous_response_id must be a response.id (resp_*), not a message id",
        ),
        (
            "previous_response_id",
            json!("resp_fixture"),
            "previous_response_id is only supported on Responses WebSocket v2",
        ),
    ] {
        let mut body = json!({"model":"gpt-4.1-mini","input":"hello"});
        body[field] = value;
        let reply = send("/v1/responses", field, body).await.unwrap();
        assert_eq!(reply.status(), 400);
        let doc: Value =
            serde_json::from_slice(&to_bytes(reply.into_body(), 2048).await.unwrap()).unwrap();
        assert_eq!(
            doc,
            json!({"error":{"type":"invalid_request_error","message":msg}})
        );
    }
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM wallet_usage_debits")
            .fetch_one(&db)
            .await
            .unwrap(),
        2
    );
    let payload = |input: &str, stream: bool| json!({"model":"gpt-4.1-mini","input":input,"max_output_tokens":16,"stream":stream});
    let rejected = send("/responses", "rejected", payload("overloaded", false))
        .await
        .unwrap();
    assert_eq!(rejected.status(), 503);
    assert_eq!(rejected.headers()["retry-after"], "5");
    let error: Value =
        serde_json::from_slice(&to_bytes(rejected.into_body(), 2048).await.unwrap()).unwrap();
    assert_eq!(error["error"]["type"], "upstream_error");
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM message_calls")
            .fetch_one(&db)
            .await
            .unwrap(),
        2
    );

    let (account_id, cooldown): (String, bool) =
        sqlx::query_as("SELECT account_id,overload_until>unixepoch() FROM upstream_account_data")
            .fetch_one(&db)
            .await
            .unwrap();
    assert!(cooldown);
    assert_eq!(
        api(
            &app,
            "POST",
            &format!("admin/accounts/{account_id}/clear-rate-limit"),
            None,
            admin["access_token"].as_str()
        )
        .await
        .0,
        200
    );
    sqlx::query("CREATE TRIGGER reject_responses_debit BEFORE INSERT ON wallet_usage_debits BEGIN SELECT RAISE(ABORT,'fixture'); END")
        .execute(&db).await.unwrap();
    let mut recover = payload("recover", false);
    recover["model"] = json!("gpt-4.1-nano");
    let failed = send("/responses", "recover", recover.clone())
        .await
        .unwrap();
    assert_eq!(failed.status(), 500);
    assert_eq!(
        send("/v1/responses", "recover", recover)
            .await
            .unwrap()
            .status(),
        409
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM message_calls WHERE state='metered' AND responses_http_stream=0"
        )
        .fetch_one(&db)
        .await
        .unwrap(),
        1
    );
    sqlx::query("DROP TRIGGER reject_responses_debit")
        .execute(&db)
        .await
        .unwrap();
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    assert!(
        sqlx::query("UPDATE message_calls SET price_version=NULL WHERE state='metered'")
            .execute(&db)
            .await
            .is_err()
    );
    let (first, second) = tokio::join!(
        easyapi::recover_message_charges(&store),
        easyapi::recover_message_charges(&store)
    );
    first.unwrap();
    second.unwrap();
    easyapi::recover_message_charges(&store).await.unwrap();
    let totals: (i64,i64,String) = sqlx::query_as("SELECT (SELECT count(*) FROM wallet_usage_debits),
        (SELECT count(*) FROM native_usage_history),recharge_balance FROM wallet_balances WHERE user_id='b'")
        .fetch_one(&db).await.unwrap();
    assert_eq!(totals, (3, 3, "0.99988757".to_owned()));
    let recovered: (String, String) = sqlx::query_as(
        "SELECT id,price_version FROM message_calls WHERE model='gpt-4.1-nano' AND state='settled'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(recovered.1, "gpt-4.1-nano-v1");
    let (status, detail) = api(
        &app,
        "GET",
        &format!("usage/{}", recovered.0),
        None,
        user["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        easyapi::usage_cost_e10(&detail["data"]["cache_read_cost"].to_string()),
        Some(5250)
    );
    assert_eq!(
        easyapi::usage_cost_e10(&detail["data"]["actual_cost"].to_string()),
        Some(124300)
    );

    let (status, _) = api(
        &app,
        "POST",
        "admin/accounts",
        Some(json!({"name":"OpenAI HTTP backup","concurrency":5,
        "platform":"openai","type":"apikey","priority":90,"group_ids":[group],
        "credentials":{"base_url":origin,"api_key":"secondary-responses"}})),
        admin["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200);
    sqlx::query("UPDATE upstream_account_data SET priority=1 WHERE account_id=(SELECT id FROM upstream_accounts WHERE name='OpenAI HTTP')").execute(&db).await.unwrap();
    let context = send("/responses", "context", payload("context", false))
        .await
        .unwrap();
    assert_eq!(context.status(), 502);
    assert_eq!(calls.load(Ordering::SeqCst), 5);
    let bad = send("/responses", "bad", payload("bad-param", false))
        .await
        .unwrap();
    assert_eq!(bad.status(), 400);
    let error: Value =
        serde_json::from_slice(&to_bytes(bad.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(
        error,
        json!({"error":{"type":"invalid_request_error","code":"bad_argument","param":"reasoning.effort","message":"Invalid effort for https://fixture.invalid/?key=***"}})
    );
    assert_eq!(calls.load(Ordering::SeqCst), 6);
    sqlx::raw_sql("DELETE FROM gateway_rpm; UPDATE users SET rpm_limit=1 WHERE id='b'")
        .execute(&db)
        .await
        .unwrap();
    let jwt = admin["access_token"].as_str();
    let backup: String =
        sqlx::query_scalar("SELECT id FROM upstream_accounts WHERE name='OpenAI HTTP backup'")
            .fetch_one(&db)
            .await
            .unwrap();
    let (s,channel)=api(&app,"POST","admin/channels",Some(json!({"name":"switch price","billing_model_source":"requested","group_ids":[group],"model_mapping":{"openai":{"switch-alias":"gpt-4.1-mini"}},
        "account_stats_pricing_rules":[
          {"account_ids":[backup],"pricing":[{"models":["GPT-4.1-MINI"],"billing_mode":"per_request","per_request_price":0.125}]},
          {"group_ids":[group],"pricing":[{"platform":"openai","models":["gpt-*"],"billing_mode":"per_request","per_request_price":0.25}]}],
        "model_pricing":[{"platform":"openai","models":["switch-alias"],"billing_mode":"per_request","per_request_price":0.00007},{"platform":"openai","models":["gpt-4.1-mini"],"billing_mode":"per_request","per_request_price":0.002}]})),jwt).await;
    assert_eq!(s, 200, "{channel}");
    let channel_id = channel["data"]["id"].as_str().unwrap();
    let mut switch_payload = payload("switch", true);
    switch_payload["model"] = json!("switch-alias");
    let switching = tokio::spawn(send("/v1/responses", "switch", switch_payload));
    tokio::time::timeout(
        std::time::Duration::from_secs(10),
        primary_started.notified(),
    )
    .await
    .unwrap();
    assert_eq!(
        api(
            &app,
            "DELETE",
            &format!("admin/channels/{channel_id}"),
            None,
            jwt
        )
        .await
        .0,
        200
    );
    release_primary.notify_one();
    tokio::time::timeout(
        std::time::Duration::from_secs(10),
        backup_started.notified(),
    )
    .await
    .unwrap();
    let inflight: String = sqlx::query_scalar("SELECT id FROM message_calls WHERE state='sending'")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT max(requests) FROM gateway_rpm WHERE user_id='b'")
            .fetch_one(&db)
            .await
            .unwrap(),
        1
    );
    sqlx::query("UPDATE users SET rpm_limit=0 WHERE id='b'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        send("/responses", "switch", payload("switch", true))
            .await
            .unwrap()
            .status(),
        409
    );
    release_backup.notify_one();
    let switched = switching.await.unwrap().unwrap();
    assert_eq!(switched.status(), 200);
    let id = switched.headers()["x-client-request-id"]
        .to_str()
        .unwrap()
        .to_owned();
    assert_eq!(id, inflight);
    let body = to_bytes(switched.into_body(), 16384).await.unwrap();
    assert!(
        std::str::from_utf8(&body)
            .unwrap()
            .contains("response.completed")
    );
    assert_eq!(calls.load(Ordering::SeqCst), 8);
    let bill: (String, String, String, i64) = sqlx::query_as(
        "SELECT a.name,m.actual_cost,m.account_stats_cost,(SELECT count(*) FROM wallet_usage_debits)
        FROM native_usage_history m JOIN upstream_accounts a ON a.id=m.account_id WHERE m.id=?",
    )
    .bind(id)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(
        bill,
        (
            "OpenAI HTTP backup".into(),
            "0.00007000".into(),
            "0.125".into(),
            4
        )
    );
    sqlx::query("UPDATE users SET rpm_limit=0 WHERE id='b'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        send("/responses", "switch", payload("switch", true))
            .await
            .unwrap()
            .status(),
        409
    );
    assert_eq!(calls.load(Ordering::SeqCst), 8);
    sqlx::query(
        "CREATE TRIGGER reject_backup_receipt BEFORE INSERT ON message_calls
        WHEN NEW.account_id=(SELECT id FROM upstream_accounts WHERE name='OpenAI HTTP backup')
        BEGIN SELECT RAISE(ABORT,'fixture'); END",
    )
    .execute(&db)
    .await
    .unwrap();
    let failed = send(
        "/responses",
        "transfer-fault",
        payload("transfer-fault", false),
    )
    .await
    .unwrap();
    assert_eq!(failed.status(), 500);
    sqlx::query("DROP TRIGGER reject_backup_receipt")
        .execute(&db)
        .await
        .unwrap();
    let totals: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM message_calls WHERE state<>'settled'),
        (SELECT count(*) FROM wallet_usage_debits)",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(totals, (0, 4));
    assert_eq!(calls.load(Ordering::SeqCst), 9);
    // Leave just the primary eligible so a capacity shed exercises the single extra attempt.
    sqlx::query("UPDATE upstream_account_data SET schedulable=0 WHERE account_id=(SELECT id FROM upstream_accounts WHERE name='OpenAI HTTP backup')").execute(&db).await.unwrap();
    let limited = send("/responses", "capacity", payload("capacity", false))
        .await
        .unwrap();
    assert_eq!(limited.status(), 503);
    let err: Value =
        serde_json::from_slice(&to_bytes(limited.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(err["error"]["type"], "server_error");
    assert_eq!(calls.load(Ordering::SeqCst), 11);
    let record: String = sqlx::query_scalar(
        "SELECT record FROM ops_readable_errors WHERE client_status=503 AND record->>'$.request_path'='/responses' ORDER BY created_us DESC LIMIT 1",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    let record: Value = serde_json::from_str(&record).unwrap();
    for stage in [
        "auth_latency_ms",
        "routing_latency_ms",
        "upstream_latency_ms",
        "response_latency_ms",
    ] {
        assert!(record[stage].is_u64(), "{stage}");
    }
    assert!(record["time_to_first_token_ms"].is_null());

    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM upstream_account_data WHERE overload_until>unixepoch()"
        )
        .fetch_one(&db)
        .await
        .unwrap(),
        0
    );
    // Both streams have billable usage and only a completion event with empty output.
    for mode in ["visible", "semantic"] {
        let (status, settings) = api(
            &app,
            "PUT",
            "admin/settings",
            Some(json!({"openai_ttft_mode":mode})),
            admin["access_token"].as_str(),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(settings["data"]["openai_ttft_mode"], mode);
        let res = send("/responses", mode, payload("ttft", true))
            .await
            .unwrap();
        assert_eq!(res.status(), 200);
        let id = res.headers()["x-client-request-id"]
            .to_str()
            .unwrap()
            .to_owned();
        to_bytes(res.into_body(), 65536).await.unwrap();
        let first: Option<i64> = sqlx::query_scalar(
            "SELECT first_token_ms FROM message_calls WHERE id=? AND state='settled'",
        )
        .bind(id)
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(first.is_some(), mode == "semantic");
    }
    sqlx::query("UPDATE upstream_account_data SET schedulable=1 WHERE account_id=(SELECT id FROM upstream_accounts WHERE name='OpenAI HTTP backup')").execute(&db).await.unwrap();
    for input in ["stream-switch", "stream-empty"] {
        let res = send("/responses", input, payload(input, true))
            .await
            .unwrap();
        assert_eq!(res.status(), 200);
        assert_ne!(
            res.headers()
                .get("x-request-id")
                .and_then(|h| h.to_str().ok()),
            Some("discarded-attempt")
        );
        let id = res.headers()["x-client-request-id"]
            .to_str()
            .unwrap()
            .to_owned();
        let bytes = to_bytes(res.into_body(), 65536).await.unwrap();
        let wire = std::str::from_utf8(&bytes).unwrap();
        assert!(!wire.contains("resp_hidden") && wire.contains("response.completed"));
        let bill:(String,i64) = sqlx::query_as("SELECT a.name,(SELECT count(*) FROM wallet_usage_debits d WHERE d.key_id=m.key_id AND d.request_tag=m.request_tag) FROM message_calls m JOIN upstream_accounts a ON m.account_id=a.id WHERE m.state='settled' AND m.id=?").bind(id).fetch_one(&db).await.unwrap();
        assert_eq!(bill, ("OpenAI HTTP backup".into(), 1));
    }
    let heartbeat = tokio::time::timeout(
        std::time::Duration::from_secs(20),
        send(
            "/responses",
            "heartbeat-switch",
            payload("heartbeat-switch", true),
        ),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(heartbeat.status(), 200);
    assert!(uuid::Uuid::parse_str(heartbeat.headers()["x-request-id"].to_str().unwrap()).is_ok());
    release_backup.notify_one();
    let bytes = to_bytes(heartbeat.into_body(), 65536).await.unwrap();
    let wire = std::str::from_utf8(&bytes).unwrap();
    assert!(wire.starts_with(":\n\n") && wire.contains("response.completed"));
    assert!(!wire.contains("response.failed"));
    let policy = send(
        "/responses",
        "stream-policy",
        payload("stream-policy", true),
    )
    .await
    .unwrap();
    assert_eq!(policy.status(), 422);
    let error: Value =
        serde_json::from_slice(&to_bytes(policy.into_body(), 8192).await.unwrap()).unwrap();
    assert_eq!(error["error"]["message"], "Check the effort");
    let billed = send(
        "/responses",
        "stream-billed-policy",
        payload("stream-billed-policy", true),
    )
    .await
    .unwrap();
    assert_eq!(billed.status(), 422);
    let id = billed.headers()["x-client-request-id"].to_str().unwrap();
    let charged: (i64, i64) = sqlx::query_as(
        "SELECT input_tokens,output_tokens FROM message_calls WHERE id=? AND state='settled'",
    )
    .bind(id)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(charged, (10, 0));
    let late = send("/responses", "stream-late", payload("stream-late", true))
        .await
        .unwrap();
    assert_eq!(late.status(), 200);
    let id = late.headers()["x-client-request-id"]
        .to_str()
        .unwrap()
        .to_owned();
    let bytes = to_bytes(late.into_body(), 65536).await.unwrap();
    let wire = std::str::from_utf8(&bytes).unwrap();
    assert!(!wire.contains("fixture-private") && !wire.contains("slow_down"));
    let events = wire
        .lines()
        .filter_map(|l| l.strip_prefix("data: "))
        .map(|s| serde_json::from_str::<Value>(s).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(events.len(), 3);
    assert_eq!(events[1]["error"]["code"], "server_error");
    assert_eq!(events[2]["response"]["error"]["code"], "server_error");
    assert!(events[2]["response"].get("usage").is_none());
    let late_bill: (i64, i64) = sqlx::query_as(
        "SELECT input_tokens,output_tokens FROM message_calls WHERE id=? AND state='settled'",
    )
    .bind(id)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(late_bill, (10, 1));
    for (input, account) in [
        ("buffered", "OpenAI HTTP"),
        ("buffered-canceled", "OpenAI HTTP"),
        ("buffered-switch", "OpenAI HTTP backup"),
    ] {
        let res = send("/responses", input, payload(input, false))
            .await
            .unwrap();
        assert_eq!(res.status(), 200);
        assert_eq!(
            res.headers()["content-type"],
            "application/json; charset=utf-8"
        );
        assert!(!res.headers().contains_key("etag"));
        let id = res.headers()["x-client-request-id"]
            .to_str()
            .unwrap()
            .to_owned();
        let body: Value =
            serde_json::from_slice(&to_bytes(res.into_body(), 65536).await.unwrap()).unwrap();
        assert_eq!(
            body["status"],
            if input == "buffered-canceled" {
                "canceled"
            } else {
                "completed"
            }
        );
        assert_eq!(body["output"][0]["content"][0]["text"], "hello");
        assert!(body["created_at"].as_i64().unwrap() > 0);
        let record:(String,String,i64,i64)=sqlx::query_as("SELECT a.name,h.kind,h.input_tokens,h.output_tokens FROM native_usage_history h JOIN upstream_accounts a ON a.id=h.account_id WHERE h.id=?").bind(id).fetch_one(&db).await.unwrap();
        assert_eq!(record, (account.into(), "sync".into(), 10, 2));
    }
    let res = send(
        "/responses",
        "buffered-invalid",
        payload("buffered-invalid", false),
    )
    .await
    .unwrap();
    assert_eq!(res.status(), 502);
    let body: Value =
        serde_json::from_slice(&to_bytes(res.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(body["error"]["message"], "unknown field");
    let billed = payload("buffered-billed", false);
    let res = send("/responses", "buffered-billed", billed.clone())
        .await
        .unwrap();
    assert_eq!(res.status(), 502);
    let id = res.headers()["x-client-request-id"].to_str().unwrap();
    let measured: (String, i64, i64) =
        sqlx::query_as("SELECT state,input_tokens,output_tokens FROM message_calls WHERE id=?")
            .bind(id)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(measured, ("settled".to_owned(), 10, 1));
    assert_eq!(
        send("/responses", "buffered-billed", billed)
            .await
            .unwrap()
            .status(),
        409
    );
    let res = send(
        "/responses",
        "stream-output",
        payload("stream-output", true),
    )
    .await
    .unwrap();
    assert_eq!(res.status(), 200);
    let id = res.headers()["x-client-request-id"]
        .to_str()
        .unwrap()
        .to_owned();
    let wire = to_bytes(res.into_body(), 65536).await.unwrap();
    let text = std::str::from_utf8(&wire).unwrap();
    assert!(text.lines().any(|line| line == "id: seq3"));
    let frames = text.replace("\r\n", "\n");
    let payloads: Vec<_> = frames
        .split("\n\n")
        .filter_map(|block| block.lines().find_map(|line| line.strip_prefix("data: ")))
        .collect();
    assert_eq!(payloads.len(), 4);
    assert_eq!(payloads[3], "[DONE]");
    let done: Value = text
        .lines()
        .filter_map(|line| line.strip_prefix("data: "))
        .filter_map(|payload| serde_json::from_str::<Value>(payload).ok())
        .find(|e| e["type"] == "response.done")
        .unwrap();
    assert_eq!(done["response"]["created_at"], 1_700_000_002);
    assert_eq!(done["response"]["output"][0]["content"][0]["text"], "hello");
    let evidence:(String,String,bool,bool)=sqlx::query_as("SELECT response_model,metered_response_model,response_model_conflict,response_model_mismatch FROM message_calls WHERE id=?")
        .bind(&id).fetch_one(&db).await.unwrap();
    assert_eq!(
        evidence,
        ("gpt-4.1-mini".into(), "gpt-4.1-mini".into(), true, false)
    );
    let usage: (String, i64, i64) = sqlx::query_as(
        "SELECT kind,input_tokens,output_tokens FROM native_usage_history WHERE id=?",
    )
    .bind(id)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(usage, ("stream".into(), 4, 1));
    let interrupted = payload("interrupted", true);
    let reply = send("/responses", "interrupted", interrupted.clone())
        .await
        .unwrap();
    assert_eq!(reply.status(), 200);
    let wire = to_bytes(reply.into_body(), 16384).await.unwrap();
    let text = std::str::from_utf8(&wire).unwrap();
    let failed: Value = text
        .lines()
        .filter_map(|s| s.strip_prefix("data: "))
        .filter_map(|s| serde_json::from_str(s).ok())
        .find(|v: &Value| v["type"] == "response.failed")
        .unwrap();
    assert_eq!(failed["response"]["created_at"], 1_700_000_001);
    assert_eq!(failed["response"]["output"], json!([]));
    assert_eq!(failed["response"]["model"], "gpt-4.1-mini");
    assert_eq!(
        send("/v1/responses", "interrupted", interrupted)
            .await
            .unwrap()
            .status(),
        409
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM message_calls WHERE state='sending' AND responses_http_stream=1"
        )
        .fetch_one(&db)
        .await
        .unwrap(),
        1
    );
    let cut = send("/responses", "buffered-cut", payload("buffered-cut", false))
        .await
        .unwrap();
    assert_eq!(cut.status(), 200);
    assert_eq!(cut.headers()["content-type"], "text/plain");
    let id = cut.headers()["x-client-request-id"]
        .to_str()
        .unwrap()
        .to_owned();
    assert!(
        std::str::from_utf8(&to_bytes(cut.into_body(), 65536).await.unwrap())
            .unwrap()
            .contains("response.output_text.delta")
    );
    let state: String = sqlx::query_scalar("SELECT state FROM message_calls WHERE id=?")
        .bind(id)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(state, "sending");
    let mismatch = payload("buffered-mismatch", false);
    let res = send("/responses", "buffered-mismatch", mismatch.clone())
        .await
        .unwrap();
    assert_eq!(res.status(), 502);
    let id = res.headers()["x-client-request-id"].to_str().unwrap();
    let ledger: (String,i64,i64) = sqlx::query_as(
        "SELECT m.state,(SELECT count(*) FROM native_usage_history h WHERE h.id=m.id),
         (SELECT count(*) FROM wallet_usage_debits d WHERE d.key_id=m.key_id AND d.request_tag=m.request_tag)
         FROM message_calls m WHERE m.id=?"
    ).bind(id).fetch_one(&db).await.unwrap();
    assert_eq!(ledger, ("sending".into(), 0, 0));
    assert_eq!(
        send("/responses", "buffered-mismatch", mismatch)
            .await
            .unwrap()
            .status(),
        409
    );
    assert_eq!(calls.load(Ordering::SeqCst), 32);
    let (status, configured) = api(&app,"POST","admin/channels",Some(json!({"name":"response catalog",
        "billing_model_source":"response_model","group_ids":[group],"apply_pricing_to_account_stats":true})),jwt).await;
    assert_eq!(status, 200, "{configured}");
    for (declared, costs, adopted) in [
        ("gpt-4.1-nano", &["0.00000180"][..], true),
        ("deepseek-v4-flash", &["0.00000352", "0.00000704"][..], true),
        ("unlisted-haiku", &["0.00000720"][..], false),
        ("deepseek-unlisted-fixture", &["0.00000720"][..], false),
    ] {
        let label = format!("declares-{declared}");
        let res = send("/responses", &label, payload(&label, false))
            .await
            .unwrap();
        assert_eq!(res.status(), 200);
        let id = res.headers()["x-client-request-id"].to_str().unwrap();
        let row:(String,bool,bool,String)=sqlx::query_as("SELECT response_model,response_price_quote IS NOT NULL,metered_response_model IS NULL,actual_cost FROM native_usage_history WHERE id=?")
            .bind(id).fetch_one(&db).await.unwrap();
        assert_eq!((&*row.0, row.1, row.2), (declared, adopted, true));
        assert!(costs.contains(&row.3.as_str()), "{declared}: {}", row.3);
    }
    let channel_path = format!(
        "admin/channels/{}",
        configured["data"]["id"].as_str().unwrap()
    );
    let (status, channel) = api(&app, "PUT", &channel_path, Some(json!({
        "model_pricing":[{"platform":"openai","models":["deepseek-unlisted-fixture"],"output_price":0.000001}]
    })), jwt).await;
    assert_eq!(status, 200, "{channel}");
    let label = "declares-deepseek-unlisted-fixture";
    let response = send("/responses", "configured-deepseek", payload(label, false))
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    let id = response.headers()["x-client-request-id"].to_str().unwrap();
    let price: (String, bool) = sqlx::query_as(
        "SELECT actual_cost,response_price_quote IS NOT NULL FROM native_usage_history WHERE id=?",
    )
    .bind(id)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(price, ("0.00000420".into(), true));
    let alias = "deepseek-v4-flash";
    let (status, channel) = api(
        &app,
        "PUT",
        &channel_path,
        Some(json!({
            "billing_model_source":"requested", "model_mapping":{"openai":{(alias):"gpt-4.1-mini"}},
            "model_pricing":[]
        })),
        jwt,
    )
    .await;
    assert_eq!(status, 200, "{channel}");
    let mut request = payload("declares-gpt-4.1-mini", false);
    request["model"] = json!(alias);
    let response = send("/responses", "requested-deepseek", request)
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    let id = response.headers()["x-client-request-id"].to_str().unwrap();
    let row: (String, String, String, bool) = sqlx::query_as("SELECT requested_model,model,actual_cost,response_price_quote IS NULL FROM native_usage_history WHERE id=?")
        .bind(id).fetch_one(&db).await.unwrap();
    assert_eq!((&*row.0, &*row.1, row.3), (alias, "gpt-4.1-mini", true));
    assert!(matches!(row.2.as_str(), "0.00000352" | "0.00000704"));
    let fable = "claude-fable-5-1";
    let (status, channel) = api(
        &app,
        "PUT",
        &channel_path,
        Some(json!({
            "model_mapping":{"openai":{(fable):"gpt-4.1-mini"}}
        })),
        jwt,
    )
    .await;
    assert_eq!(status, 200, "{channel}");
    let mut request = payload("declares-gpt-4.1-mini", false);
    request["model"] = json!(fable);
    request["reasoning"] = json!({"effort":"max"});
    let response = send("/responses", "requested-fable", request)
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    let id = response.headers()["x-client-request-id"].to_str().unwrap();
    let row: (String,String,String,String) = sqlx::query_as("SELECT requested_model,model,reasoning_effort,actual_cost FROM native_usage_history WHERE id=?")
        .bind(id).fetch_one(&db).await.unwrap();
    assert_eq!(
        row,
        (
            fable.into(),
            "gpt-4.1-mini".into(),
            "max".into(),
            "0.00060000".into()
        )
    );
    sqlx::query("UPDATE groups SET subscription_type='subscription' WHERE id=?")
        .bind(group)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO user_subscriptions(id,user_id,group_id,starts_at_us,expires_at_us)
        VALUES('http-sub','b',?,unixepoch()*1000000,(unixepoch()+86400)*1000000)",
    )
    .bind(group)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("UPDATE wallet_balances SET recharge_balance='0.00000000',bonus_balance='0.00000000' WHERE user_id='b'").execute(&db).await.unwrap();
    groups::discount(&db, group, "0.25").await;
    for (label, stream) in [("sub-sync", false), ("sub-stream", true)] {
        let mut request = payload(
            if stream {
                "stream-output"
            } else {
                "declares-gpt-4.1-mini"
            },
            stream,
        );
        request["model"] = json!(fable);
        request["reasoning"] = json!({"effort":"max"});
        let response = send("/v1/responses", label, request).await.unwrap();
        assert_eq!(response.status(), 200);
        let id = response.headers()["x-client-request-id"]
            .to_str()
            .unwrap()
            .to_owned();
        let _ = to_bytes(response.into_body(), 65536).await.unwrap();
        let receipt:(String,i64,String,bool)=sqlx::query_as("SELECT m.kind,m.billing_type,c.subscription_id,
            m.actual_cost=c.actual_cost AND m.final_rate_e4=10000 AND NOT EXISTS(SELECT 1 FROM user_dynamic_rate_usage WHERE group_id=m.group_id) AND NOT EXISTS(SELECT 1 FROM wallet_usage_debits w WHERE w.key_id=m.key_id AND w.request_tag=m.request_tag)
            FROM native_usage_history m JOIN subscription_usage_charges c ON c.receipt_id=m.id WHERE m.id=?")
            .bind(&id).fetch_one(&db).await.unwrap();
        assert_eq!(
            receipt,
            (
                (if stream { "stream" } else { "sync" }).into(),
                1,
                "http-sub".into(),
                true
            )
        );
    }
    server.abort();
}

#[tokio::test]
async fn rejected_fields_retry_one_receipt_and_charge_the_actual_output() {
    let (dir, _, db) = fixture().await;
    let attempts = Arc::new(std::sync::Mutex::new(Vec::<Value>::new()));
    let observed = attempts.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let upstream = move |axum::Json(req): axum::Json<Value>| {
            observed.lock().unwrap().push(req.clone());
            async move {
                if req["input"].as_array().is_some_and(|items| {
                    items
                        .iter()
                        .any(|v| v["encrypted_content"] == "fixture-old")
                }) {
                    return (
                        axum::http::StatusCode::BAD_REQUEST,
                        axum::Json(json!({"error":{"code":"invalid_encrypted_content"}})),
                    )
                        .into_response();
                }
                let rejected = if req.get("max_output_tokens").is_some() {
                    Some("max_output_tokens")
                } else if req["input"][1].get("namespace").is_some() {
                    Some("input[1].namespace")
                } else {
                    None
                };
                if let Some(param) = rejected {
                    return (axum::http::StatusCode::BAD_REQUEST, axum::Json(json!({"error":{
                        "code":"unsupported_parameter","message":format!("Unsupported parameter: '{param}'.")
                    }}))).into_response();
                }
                if req["input"].to_string().contains("lower-priced-tier") {
                    return axum::Json(json!({"object":"response","id":"resp_lower","status":"completed","model":req["model"],
                        "service_tier":"default","output":[],"usage":{"input_tokens":10,"output_tokens":5}})).into_response();
                }
                axum::Json(json!({"object":"response","id":"resp_repaired","status":"completed","model":req["model"],
                    "output":[],"usage":{"input_tokens":10,"output_tokens":5}})).into_response()
            }
        };
        axum::serve(
            listener,
            Router::new().route("/v1/responses", axum::routing::post(upstream)),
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
    // fixture() precreates its own users. This isolated test models a native installation.
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let group = "00000000-0000-7000-8000-000000000001";
    sqlx::raw_sql(
        "UPDATE groups SET platform='openai';
        UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='b'",
    )
    .execute(&db)
    .await
    .unwrap();
    let (status, account) = api(
        &app,
        "POST",
        "admin/accounts",
        Some(
            json!({"name":"repair","type":"apikey","platform":"openai","group_ids":[group],
            "credentials":{"api_key":"synthetic-repair","base_url":origin}}),
        ),
        admin["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200, "{account}");
    let (_, key) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"repairs","group_id":group})),
        user["access_token"].as_str(),
    )
    .await;
    let settings = async |policy: Value| {
        api(
            &app,
            "PUT",
            "admin/settings",
            Some(json!({"openai_fast_policy_settings": policy})),
            admin["access_token"].as_str(),
        )
        .await
    };
    let global = json!({"service_tier":"priority","scope":"all","action":"block","error_message":"Priority restricted"});
    let personal = json!({"service_tier":" PRIORITY ","scope":"apikey","user_ids":["b"],
        "action":"filter","model_whitelist":[" gpt-4.1* "],"fallback_action":"block"});
    assert_eq!(settings(json!({"rules":[global]})).await.0, 200);
    let blocked = app
        .clone()
        .oneshot(
            Request::post("/v1/responses")
                .header("x-api-key", key["data"]["key"].as_str().unwrap())
                .body(Body::from(
                    json!({"model":"gpt-4.1-mini","input":"hello","service_tier":"fast"})
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = blocked.status();
    let denied: Value =
        serde_json::from_slice(&to_bytes(blocked.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(
        status, 403,
        "gateway error type {}",
        denied["error"]["type"]
    );
    assert_eq!(denied["error"]["message"], "Priority restricted");
    assert!(attempts.lock().unwrap().is_empty());
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM message_calls")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    let (status, saved) = settings(json!({"rules":[global,personal]})).await;
    assert_eq!(status, 200);
    assert_eq!(
        saved["data"]["openai_fast_policy_settings"]["rules"][1]["model_whitelist"],
        json!(["gpt-4.1*"])
    );
    assert_eq!(
        settings(json!({"rules":[{"action":"pass","scope":"all","user_ids":["b","b"]}]}))
            .await
            .0,
        400
    );
    let payload = json!({"model":"gpt-4.1-mini","service_tier":" FaSt ","max_tokens":1,"prompt_cache_options":{"enabled":true},"text":{"verbosity":"low","format":{"type":"text"}},"input":[
        {"type":"message","role":"user","namespace":"residual","content":[{"type":"input_text","text":"hello","namespace":"nested"},{"type":"input_image","image_url":"data:image/png;base64,  "}]},
        {"type":"function_call","name":"first","arguments":"{}","namespace":"rejected"},
        {"type":"custom_tool_call","name":"second","input":"text","namespace":"kept"}
    ]});
    let send = |id| {
        app.clone().oneshot(
            Request::post("/v1/responses")
                .header("x-api-key", key["data"]["key"].as_str().unwrap())
                .header("idempotency-key", id)
                .body(Body::from(payload.to_string()))
                .unwrap(),
        )
    };
    sqlx::query("UPDATE upstream_account_data SET overload_until=unixepoch()+900")
        .execute(&db)
        .await
        .unwrap();
    let cooling = send("cooling").await.unwrap();
    assert_eq!(cooling.status(), 503);
    assert_eq!(cooling.headers()["retry-after"], "300");
    assert!(attempts.lock().unwrap().is_empty());
    sqlx::query("UPDATE upstream_account_data SET overload_until=NULL")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE users SET rpm_limit=1 WHERE id='b'")
        .execute(&db)
        .await
        .unwrap();
    let res = send("field-repair").await.unwrap();
    assert_eq!(res.status(), 200);
    let id = res.headers()["x-client-request-id"].to_str().unwrap();
    let row: (i64,String,String,i64,i64) = sqlx::query_as("SELECT output_tokens,actual_cost,state,
        (SELECT count(*) FROM wallet_usage_debits),(SELECT max(requests) FROM gateway_rpm WHERE user_id='b')
        FROM message_calls WHERE id=?").bind(id).fetch_one(&db).await.unwrap();
    assert_eq!(row, (5, "0.00001200".into(), "settled".into(), 1, 1));
    {
        let bodies = attempts.lock().unwrap();
        assert_eq!(bodies.len(), 3);
        for b in bodies.iter() {
            assert!(b.get("service_tier").is_none());
            assert!(b.get("max_tokens").is_none() && b.get("prompt_cache_options").is_none());
            assert_eq!(b["text"], json!({"format":{"type":"text"}}));
            assert!(b["input"][0].get("namespace").is_none());
            assert_eq!(b["input"][0]["content"][0]["namespace"], "nested");
            assert_eq!(b["input"][0]["content"].as_array().unwrap().len(), 1);
            assert_eq!(b["input"][2], payload["input"][2]);
        }
        assert_eq!(bodies[0]["max_output_tokens"], 1);
        assert!(bodies[1].get("max_output_tokens").is_none());
        assert_eq!(bodies[1]["input"][1]["namespace"], "rejected");
        assert!(bodies[2]["input"][1].get("namespace").is_none());
    }
    sqlx::raw_sql("UPDATE users SET rpm_limit=0 WHERE id='b';
        UPDATE wallet_balances SET recharge_balance='0.00100000',bonus_balance='0.00000000' WHERE user_id='b'")
        .execute(&db).await.unwrap();
    assert_eq!(send("field-repair").await.unwrap().status(), 409);
    assert_eq!(send("small-wallet").await.unwrap().status(), 400);
    assert_eq!(attempts.lock().unwrap().len(), 4);
    let counts: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM message_calls),
        (SELECT count(*) FROM wallet_usage_debits)",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(counts, (1, 1));
    let replay = |id, session, add_new: bool| {
        let mut input = vec![
            json!({"type":"reasoning","id":"r1","encrypted_content":"fixture-old","content":null,"summary":[]}),
            json!({"role":"user","content":"hello"}),
        ];
        if add_new {
            input.push(json!({"type":"compaction","encrypted_content":"fixture-new"}));
        }
        let body = json!({"model":"gpt-4.1-mini","input":input});
        app.clone().oneshot(
            Request::post("/responses")
                .header("x-api-key", key["data"]["key"].as_str().unwrap())
                .header("session-id", session)
                .header("idempotency-key", id)
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
    };
    assert_eq!(
        replay("encrypted-first", "left", false)
            .await
            .unwrap()
            .status(),
        200
    );
    assert_eq!(
        replay("encrypted-replay", "left", true)
            .await
            .unwrap()
            .status(),
        200
    );
    assert_eq!(
        replay("encrypted-separate", "right", false)
            .await
            .unwrap()
            .status(),
        200
    );
    {
        let bodies = attempts.lock().unwrap();
        assert_eq!(bodies.len(), 9);
        assert_eq!(bodies[4]["input"][0]["encrypted_content"], "fixture-old");
        assert_eq!(
            bodies[5]["input"][0],
            json!({"type":"reasoning","id":"r1","summary":[]})
        );
        assert_eq!(bodies[6]["input"][0], bodies[5]["input"][0]);
        assert_eq!(bodies[6]["input"][2]["encrypted_content"], "fixture-new");
        assert_eq!(bodies[7]["input"][0]["encrypted_content"], "fixture-old");
        assert_eq!(bodies[8]["input"], bodies[5]["input"]);
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM wallet_usage_debits")
            .fetch_one(&db)
            .await
            .unwrap(),
        4
    );
    // This upstream ignores the legacy cap and reports five output tokens.
    let path = format!("admin/accounts/{}", account["data"]["id"].as_str().unwrap());
    let (status, saved) = api(
        &app,
        "PUT",
        &path,
        Some(json!({"extra":{"codex_image_generation_explicit_tool_policy":"strip"}})),
        admin["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200, "{saved}");
    assert_eq!(
        saved["data"]["extra"]["codex_image_generation_explicit_tool_policy"],
        "strip"
    );
    let codex = json!({"model":"gpt-4.1-mini","input":"hello","max_tokens":1,"tools":[{"type":"namespace","name":"image_gen"}],
        "text":{"verbosity":"low","format":{"type":"text"}},"prompt_cache_options":{}});
    let reply = app
        .clone()
        .oneshot(
            Request::post("/v1/responses")
                .header("originator", "codex-tui")
                .header("x-api-key", key["data"]["key"].as_str().unwrap())
                .header("idempotency-key", "codex-format")
                .body(Body::from(codex.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(reply.status(), 200);
    let codex_call = reply.headers()["x-client-request-id"].to_str().unwrap();
    let metered: (i64, String) = sqlx::query_as(
        "SELECT output_tokens,actual_cost FROM message_calls WHERE id=? AND state='settled'",
    )
    .bind(codex_call)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(metered, (5, "0.00001200".into()));
    {
        let bodies = attempts.lock().unwrap();
        assert_eq!(bodies.len(), 10);
        let last = bodies.last().unwrap();
        assert!(last.get("tools").is_none());
        assert_eq!(last["max_tokens"], 1);
        assert_eq!(last["prompt_cache_options"], json!({}));
        assert_eq!(last["text"], json!({"format":{"type":"text"}}));
        assert!(last.get("max_output_tokens").is_none());
    }
    // An operator can change policy while a measured request awaits settlement.
    // Recovery must use the exact tier sent before the change.
    assert_eq!(
        settings(json!({"rules":[{"scope":"all","action":"force_priority"}]}))
            .await
            .0,
        200
    );
    sqlx::raw_sql("UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='b';
        CREATE TRIGGER stop_tier_charge BEFORE INSERT ON wallet_usage_debits BEGIN SELECT RAISE(ABORT,'fixture'); END;").execute(&db).await.unwrap();
    let res = app
        .clone()
        .oneshot(
            Request::post("/v1/responses")
                .header("x-api-key", key["data"]["key"].as_str().unwrap())
                .body(Body::from(
                    json!({"model":"gpt-4.1-mini","input":"tier","service_tier":"flex"})
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), 500);
    assert_eq!(
        attempts.lock().unwrap().last().unwrap()["service_tier"],
        "priority"
    );
    let (id,cost):(String,String)=sqlx::query_as("SELECT id,actual_cost FROM message_calls WHERE state='metered' AND responses_service_tier='priority'").fetch_one(&db).await.unwrap();
    assert_eq!(cost, "0.00002100");
    assert_eq!(settings(json!({"rules":[]})).await.0, 200);
    assert!(
        sqlx::query("UPDATE message_calls SET responses_service_tier=NULL WHERE id=?")
            .bind(&id)
            .execute(&db)
            .await
            .is_err()
    );
    sqlx::query("DROP TRIGGER stop_tier_charge")
        .execute(&db)
        .await
        .unwrap();
    let reopened = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    easyapi::recover_message_charges(&reopened).await.unwrap();
    easyapi::recover_message_charges(&reopened).await.unwrap();
    let (status, entry) = api(
        &app,
        "GET",
        &format!("usage/{id}"),
        None,
        user["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(entry["data"]["service_tier"], "priority");
    assert_eq!(
        easyapi::usage_cost_e10(&entry["data"]["input_cost"].to_string()),
        Some(70000)
    );
    assert_eq!(
        easyapi::usage_cost_e10(&entry["data"]["output_cost"].to_string()),
        Some(140000)
    );
    // Freeze both the group discount and the forced wire tier before wallet settlement.
    let group_path = format!("admin/groups/{group}");
    let edit_group = async |enabled| {
        api(
            &app,
            "PUT",
            &group_path,
            Some(json!({"force_openai_fast":enabled,"free_openai_fast":enabled})),
            admin["access_token"].as_str(),
        )
        .await
    };
    assert_eq!(edit_group(true).await.0, 200);
    groups::discount(&db, group, "0.5").await;
    sqlx::query("CREATE TRIGGER stop_free_fast BEFORE INSERT ON wallet_usage_debits BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    let res = app
        .clone()
        .oneshot(
            Request::post("/v1/responses")
                .header("x-api-key", key["data"]["key"].as_str().unwrap())
                .body(Body::from(
                    json!({"model":"gpt-4.1-mini","input":"group free fast"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), 500);
    assert_eq!(
        attempts.lock().unwrap().last().unwrap()["service_tier"],
        "priority"
    );
    let (rid,base,actual):(String,String,String)=sqlx::query_as("SELECT id,base_cost,actual_cost FROM message_calls WHERE state='metered' AND priority_at_standard=1").fetch_one(&db).await.unwrap();
    assert_eq!((base, actual), ("0.00002100".into(), "0.00001200".into()));
    sqlx::query("UPDATE groups SET config=json_remove(config,'$.dynamic_rate_rules') WHERE id=?")
        .bind(group)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(edit_group(false).await.0, 200);
    sqlx::query("DROP TRIGGER stop_free_fast")
        .execute(&db)
        .await
        .unwrap();
    let (first, second) = tokio::join!(
        easyapi::recover_message_charges(&reopened),
        easyapi::recover_message_charges(&reopened)
    );
    first.unwrap();
    second.unwrap();
    let debits: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT d.amount,d.recharge_before,d.recharge_after FROM wallet_usage_debits d
         JOIN message_calls m USING(key_id,request_tag) WHERE m.id=? AND m.state='settled'",
    )
    .bind(&rid)
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(
        debits,
        [(
            "-0.00000600".into(),
            "0.99997900".into(),
            "0.99997300".into()
        )]
    );
    let entry = api(
        &app,
        "GET",
        &format!("usage/{rid}"),
        None,
        user["access_token"].as_str(),
    )
    .await
    .1;
    for (field, n) in [
        ("total_cost", 210000),
        ("actual_cost", 60000),
        ("account_billed_points", 210000),
    ] {
        assert_eq!(
            easyapi::usage_cost_e10(&entry["data"][field].to_string()),
            Some(n),
            "{field}"
        );
    }
    // v0.0.99: preserve the wire tier, freeze the cheaper quote and recover only one debit.
    sqlx::query("CREATE TRIGGER stop_lower BEFORE INSERT ON wallet_usage_debits BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    let res = app.clone().oneshot(Request::post("/v1/responses")
        .header("x-api-key", key["data"]["key"].as_str().unwrap())
        .body(Body::from(json!({"model":"gpt-4.1-mini","input":"lower-priced-tier","service_tier":"priority"}).to_string())).unwrap()).await.unwrap();
    assert_eq!(res.status(), 500);
    let lowered: (String,String) = sqlx::query_as("SELECT id,actual_cost FROM message_calls WHERE state='metered' AND responses_service_tier='priority' AND observed_service_tier='default' AND settled_service_tier='default' AND tier_price_quote IS NOT NULL").fetch_one(&db).await.unwrap();
    assert_eq!(lowered.1, "0.00001200");
    assert!(sqlx::query("UPDATE message_calls SET observed_service_tier=NULL,settled_service_tier=NULL,tier_price_quote=NULL WHERE id=?").bind(&lowered.0).execute(&db).await.is_err());
    sqlx::query("DROP TRIGGER stop_lower")
        .execute(&db)
        .await
        .unwrap();
    let restarted = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let (one, two) = tokio::join!(
        easyapi::recover_message_charges(&restarted),
        easyapi::recover_message_charges(&restarted)
    );
    one.unwrap();
    two.unwrap();
    let debits: Vec<String> = sqlx::query_scalar("SELECT d.amount FROM wallet_usage_debits d JOIN message_calls m USING(key_id,request_tag) WHERE m.id=? AND m.state='settled'").bind(&lowered.0).fetch_all(&db).await.unwrap();
    assert_eq!(debits, ["-0.00001200"]);
    let entry = api(
        &app,
        "GET",
        &format!("usage/{}", lowered.0),
        None,
        user["access_token"].as_str(),
    )
    .await
    .1;
    assert_eq!(entry["data"]["service_tier"], "default");
    assert_eq!(entry["data"]["requested_service_tier"], "priority");
    assert_eq!(entry["data"]["upstream_response_service_tier"], "default");
    server.abort();
}

#[tokio::test]
async fn responses_http_uses_the_saved_proxy_after_password_rotation() {
    use base64::Engine;
    const MODE: &str = "EASYAPI_RESPONSES_DESTINATION_FIXTURE";
    let Ok(mode) = std::env::var(MODE) else {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config.yaml");
        std::fs::write(&config,"security:\n  url_allowlist:\n    enabled: true\n    upstream_hosts: ['127.0.0.1:1']\n    allow_private_hosts: true\n    allow_insecure_http: true\n").unwrap();
        for mode in [
            "pinned",
            "allowlisted",
            "private-denied",
            "host-denied",
            "pin-mismatch",
        ] {
            let mut command = std::process::Command::new(std::env::current_exe().unwrap());
            command
                .args([
                    "--exact",
                    "responses_http::responses_http_uses_the_saved_proxy_after_password_rotation",
                ])
                .env(MODE, mode)
                .env("CONFIG_FILE", &config);
            for key in [
                "SECURITY_URL_ALLOWLIST_ENABLED",
                "SECURITY_URL_ALLOWLIST_UPSTREAM_HOSTS",
                "SECURITY_URL_ALLOWLIST_ALLOW_INSECURE_HTTP",
                "SECURITY_URL_ALLOWLIST_ALLOW_PRIVATE_HOSTS",
            ] {
                command.env_remove(key);
            }
            if mode == "host-denied" {
                command.env("SECURITY_URL_ALLOWLIST_UPSTREAM_HOSTS", "example.invalid");
            }
            if mode == "private-denied" {
                command.env("SECURITY_URL_ALLOWLIST_ALLOW_PRIVATE_HOSTS", "false");
            }
            let output = command.output().unwrap();
            assert!(output.status.success(), "destination case {mode}");
            assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed; 0 failed"));
        }
        return;
    };
    let (dir, _, db) = native_fixture().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let proxy_port = listener.local_addr().unwrap().port();
    let received = Arc::new(AtomicUsize::new(0));
    let seen = received.clone();
    let proxy = tokio::spawn(async move {
        let upstream = move |uri: axum::http::Uri,
                             headers: axum::http::HeaderMap,
                             axum::Json(doc): axum::Json<Value>| {
            let i = seen.fetch_add(1, Ordering::SeqCst);
            async move {
                assert_eq!(
                    uri.to_string(),
                    "http://127.0.0.1:1/team/v2beta/responses?tenant=one&tenant=two&key=fixture%2Fquery"
                );
                let pass = if i == 0 {
                    "fixture-first"
                } else {
                    "fixture-second"
                };
                let basic =
                    base64::engine::general_purpose::STANDARD.encode(format!("fixture:{pass}"));
                assert!(
                    headers["proxy-authorization"].as_bytes()
                        == format!("Basic {basic}").as_bytes()
                );
                assert!(headers["authorization"] == "Bearer fixture-upstream");
                let value = json!({"id":"resp_proxy","object":"response","status":"completed","model":doc["model"],"output":[],"usage":{"input_tokens":1,"output_tokens":1}});
                let mut reply = if doc["stream"] == true {
                    let e = json!({"type":"response.completed","response":value});
                    (
                        [("content-type", "text/event-stream")],
                        format!("data: {e}\n\n"),
                    )
                        .into_response()
                } else {
                    axum::Json(value).into_response()
                };
                reply.headers_mut().insert(
                    "x-ratelimit-limit-requests",
                    headers["authorization"].clone(),
                );
                reply
                    .headers_mut()
                    .insert("x-trace-id", pass.parse().unwrap());
                reply
                    .headers_mut()
                    .insert("x-request-id", "fixture/query".parse().unwrap());
                reply
            }
        };
        axum::serve(
            listener,
            Router::new().route("/team/v2beta/responses", axum::routing::post(upstream)),
        )
        .await
        .unwrap();
    });
    let origin = "http://127.0.0.1:1";
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap()
        .with_legacy_gemini_config()
        .unwrap();
    let app = easyapi::router_with_transports(
        store,
        chrono_tz::UTC,
        None,
        "0.000001",
        false,
        easyapi::OpenAiWsConfig::new(
            false,
            2,
            match mode.as_str() {
                "pinned" => Some(origin),
                "pin-mismatch" => Some("http://127.0.0.1:2"),
                _ => None,
            },
        )
        .unwrap(),
    )
    .unwrap();
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let user = login(&app, "b").await;
    let group = "00000000-0000-7000-8000-000000000001";
    sqlx::raw_sql("UPDATE groups SET platform='openai'; UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='b'").execute(&db).await.unwrap();
    let bundle = json!({"data":{
        "proxies":[{"name":"fixture proxy","protocol":"http","host":"127.0.0.1","port":proxy_port,
            "username":"fixture","password":"fixture-first","proxy_key":"fixture-link"}],
        "accounts":[{"name":"proxied","platform":"openai","type":"apikey","proxy_key":"fixture-link",
            "extra":{"upstream_request_id_header":"x-trace-id"},
            "credentials":{"api_key":"fixture-upstream","base_url":format!("{origin}/team/v2beta/?tenant=one&tenant=two&key=fixture%2Fquery#discard")}}]
    }});
    for _ in 0..2 {
        let (status, receipt) = api(
            &app,
            "POST",
            "admin/accounts/data",
            Some(bundle.clone()),
            jwt,
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(receipt["data"]["account_created"], 1);
    }
    let list = api(&app, "GET", "admin/accounts?search=proxied", None, jwt)
        .await
        .1;
    let items = list["data"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    let account_id = items[0]["id"].as_str().unwrap();
    let proxy_id = items[0]["proxy_id"].as_str().unwrap();
    let path = format!("admin/accounts/{account_id}");
    assert_eq!(
        api(&app, "PUT", &path, Some(json!({"group_ids":[group]})), jwt)
            .await
            .0,
        200
    );
    let (_, key) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"proxy fixture","group_id":group})),
        user["access_token"].as_str(),
    )
    .await;
    for stream in [false, true] {
        if stream {
            assert_eq!(
                api(
                    &app,
                    "PUT",
                    &format!("admin/proxies/{proxy_id}"),
                    Some(json!({"password":"fixture-second"})),
                    jwt
                )
                .await
                .0,
                200
            );
        }
        let request=Request::post("/v1/responses").header("x-api-key",key["data"]["key"].as_str().unwrap())
            .body(Body::from(json!({"model":"gpt-4.1-mini","max_output_tokens":4,"input":"hello","stream":stream}).to_string())).unwrap();
        let reply = app.clone().oneshot(request).await.unwrap();
        if matches!(
            mode.as_str(),
            "host-denied" | "private-denied" | "pin-mismatch"
        ) {
            assert_eq!(reply.status(), 503);
            let counts: (i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM message_calls),(SELECT count(*) FROM wallet_usage_debits)")
                .fetch_one(&db).await.unwrap();
            assert_eq!(counts, (0, 0));
            assert_eq!(received.load(Ordering::SeqCst), 0);
            proxy.abort();
            return;
        }
        assert_eq!(reply.status(), 200);
        assert!(!reply.headers().contains_key("x-ratelimit-limit-requests"));
        // The access middleware must generate its own ID, never echo the proxy value.
        assert!(uuid::Uuid::parse_str(reply.headers()["x-request-id"].to_str().unwrap()).is_ok());
        let id = reply.headers()["x-client-request-id"]
            .to_str()
            .unwrap()
            .to_owned();
        assert!(!to_bytes(reply.into_body(), 8192).await.unwrap().is_empty());
        let (owner, trace, kind): (String, Option<String>, String) = sqlx::query_as(
            "SELECT account_id,upstream_request_id,kind FROM native_usage_history WHERE id=?",
        )
        .bind(id)
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(owner, account_id);
        assert!(trace.as_deref().unwrap_or("").is_empty());
        assert_eq!(kind, if stream { "stream" } else { "sync" });
    }
    sqlx::query("UPDATE upstream_proxies SET auth_sealed=zeroblob(64) WHERE id=?")
        .bind(proxy_id)
        .execute(&db)
        .await
        .unwrap();
    let request = Request::post("/v1/responses")
        .header("x-api-key", key["data"]["key"].as_str().unwrap())
        .body(Body::from(
            json!({"model":"gpt-4.1-mini","max_output_tokens":4,"input":"hello"}).to_string(),
        ))
        .unwrap();
    let failed = app.clone().oneshot(request).await.unwrap();
    assert_eq!(failed.status(), 500);
    assert!(
        uuid::Uuid::parse_str(failed.headers()["x-client-request-id"].to_str().unwrap()).is_ok()
    );
    let ledger: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM message_calls),(SELECT count(*) FROM wallet_usage_debits)",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(ledger, (2, 2));
    assert_eq!(received.load(Ordering::SeqCst), 2);
    proxy.abort();
}

#[tokio::test]
async fn streaming_compaction_uses_responses_and_marks_only_triggered_calls() {
    let (dir, _, db) = native_fixture().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let upstream = |headers: axum::http::HeaderMap, axum::Json(body): axum::Json<Value>| async move {
        let features: Vec<_> = headers
            .get_all("x-codex-beta-features")
            .iter()
            .map(|v| v.to_str().unwrap())
            .collect();
        match body["instructions"].as_str().unwrap() {
            "missing" => assert_eq!(features, ["remote_compaction_v2"]),
            "append" => assert_eq!(features, ["one,two,remote_compaction_v2"]),
            "present" => assert_eq!(features, ["one , remote_compaction_v2", "two"]),
            "history" => assert_eq!(features, ["one"]),
            "ordinary" => assert!(features.is_empty()),
            _ => unreachable!(),
        }
        assert_eq!(body["stream"], true);
        assert_eq!(body["model"], "gpt-4.1-mini");
        let output =
            json!({"type":"compaction","id":"cmp_fixture","encrypted_content":"synthetic-output"});
        let item = json!({"type":"response.output_item.done","item":output});
        let end = json!({"type":"response.completed","response":{"object":"response","id":"resp_compaction",
            "model":"gpt-4.1-mini","status":"completed","output":[output],"usage":{"input_tokens":10,"output_tokens":2}}});
        (
            [("content-type", "text/event-stream")],
            format!("data: {item}\n\ndata: {end}\n\ndata: [DONE]\n\n"),
        )
    };
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new().route("/v1/responses", axum::routing::post(upstream)),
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
    let user = login(&app, "b").await;
    let group = "00000000-0000-7000-8000-000000000001";
    sqlx::raw_sql("UPDATE groups SET platform='openai'; UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='b'")
        .execute(&db).await.unwrap();
    assert_eq!(api(&app,"POST","admin/accounts",Some(json!({"name":"native","type":"apikey","platform":"openai",
        "extra":{"openai_compact_mode":"force_off"},"group_ids":[group],"credentials":{"api_key":"synthetic-native","base_url":origin,"compact_model_mapping":{"gpt-4.1-mini":"compact-only"}}})),
        admin["access_token"].as_str()).await.0,200);
    let (_, key) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"native","group_id":group})),
        user["access_token"].as_str(),
    )
    .await;
    for (case, features, native) in [
        ("missing", vec![], true),
        ("append", vec!["one, ", "two"], true),
        ("present", vec!["one , remote_compaction_v2", "two"], true),
        ("history", vec!["one"], false),
        ("ordinary", vec![], false),
    ] {
        let mut input = vec![json!({"type":"compaction","encrypted_content":"synthetic-history"})];
        if native {
            input.push(json!({"type":"compaction_trigger"}));
        }
        let body = json!({"model":"gpt-4.1-mini","stream":true,"instructions":case,
            "input":if case=="ordinary"{json!("hello")}else{json!(input)},"max_output_tokens":16});
        let send = || {
            let mut req = Request::post("/backend-api/codex/responses")
                .header("x-api-key", key["data"]["key"].as_str().unwrap())
                .header("idempotency-key", case);
            for value in &features {
                req = req.header("x-codex-beta-features", *value);
            }
            app.clone()
                .oneshot(req.body(Body::from(body.to_string())).unwrap())
        };
        let res = send().await.unwrap();
        assert_eq!(res.status(), 200, "{case}");
        let id = res.headers()["x-client-request-id"]
            .to_str()
            .unwrap()
            .to_owned();
        let wire = to_bytes(res.into_body(), 65536).await.unwrap();
        assert!(
            std::str::from_utf8(&wire)
                .unwrap()
                .contains("synthetic-output")
        );
        assert_eq!(send().await.unwrap().status(), 409);
        let (status, detail) = api(
            &app,
            "GET",
            &format!("usage/{id}"),
            None,
            user["access_token"].as_str(),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(detail["data"]["native_compaction_v2"], native);
        assert_eq!(detail["data"]["inbound_endpoint"], "/v1/responses");
        assert_eq!(detail["data"]["request_type"], "stream");
    }
    for (prefix, actor) in [("usage", &user), ("admin/usage", &admin)] {
        for (flag, total) in [(true, 3), (false, 2)] {
            let (status, list) = api(
                &app,
                "GET",
                &format!("{prefix}?native_compaction_v2={flag}"),
                None,
                actor["access_token"].as_str(),
            )
            .await;
            assert_eq!(status, 200);
            assert_eq!(list["data"]["total"], total);
            assert!(
                list["data"]["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|row| row["native_compaction_v2"] == flag)
            );
        }
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM wallet_usage_debits")
            .fetch_one(&db)
            .await
            .unwrap(),
        5
    );
    server.abort();
}

#[tokio::test]
async fn legacy_compact_routes_accounts_normalizes_body_and_preserves_usage_endpoints() {
    let (dir, _, db) = native_fixture().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let hits = Arc::new(AtomicUsize::new(0));
    let observed = hits.clone();
    let release_bridge = Arc::new(tokio::sync::Notify::new());
    let release = release_bridge.clone();
    let upstream = move |uri: axum::http::Uri,
                         headers: axum::http::HeaderMap,
                         axum::Json(body): axum::Json<Value>| {
        observed.fetch_add(1, Ordering::SeqCst);
        let release = release.clone();
        async move {
            assert_eq!(uri.query(), Some("tenant=test"));
            assert_eq!(headers["authorization"], "Bearer synthetic-known");
            assert_eq!(headers.get_all("accept").iter().count(), 1);
            assert_eq!(headers["accept"], "application/json");
            assert!(!headers.contains_key("x-codex-beta-features"));
            assert_eq!(body["model"], "gpt-4.1-2025-04-14");
            assert!(body["input"].is_array());
            assert!(
                body.as_object()
                    .unwrap()
                    .keys()
                    .all(|k| matches!(k.as_str(), "model" | "input" | "instructions"))
            );
            let mut compact = json!({"object":"response.compaction","id":"cmp_fixture","output":[{"type":"compaction","encrypted_content":"synthetic-result"}],
                "usage":{"input_tokens":10,"output_tokens":4}});
            if body["instructions"] == "bridge" {
                release.notified().await;
            }
            if body["instructions"] == "incomplete-meter" {
                compact.as_object_mut().unwrap().remove("usage");
            }
            axum::Json(compact)
        }
    };
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new()
                .route(
                    "/v1/responses/compact",
                    axum::routing::post(upstream.clone()),
                )
                .route(
                    "/v1/responses/compact/detail",
                    axum::routing::post(upstream),
                ),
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
    let user = login(&app, "b").await;
    let group = "00000000-0000-7000-8000-000000000001";
    sqlx::raw_sql("UPDATE groups SET platform='openai'; UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='b'")
        .execute(&db).await.unwrap();
    assert_eq!(
        api(
            &app,
            "PUT",
            "admin/settings",
            Some(json!({"openai_low_upstream_rate_priority_enabled":true,
                "openai_advanced_scheduler_enabled":true,"openai_advanced_scheduler_lb_top_k":"1"})),
            admin["access_token"].as_str()
        )
        .await
        .0,
        200
    );
    let mut account_ids = Vec::new();
    for (priority, name, mode) in [
        (1, "off", "force_off"),
        (2, "unknown", "auto"),
        (3, "known", "force_on"),
    ] {
        let mut account = json!({"name":name,"platform":"openai","type":"apikey","priority":priority,"group_ids":[group],
            "credentials":{"api_key":format!("synthetic-{name}"),"base_url":format!("{origin}/v1?tenant=test"),
                "compact_model_mapping":{"gpt-4.1-mini":"gpt-4.1-2025-04-14"}},"extra":{"openai_compact_mode":mode,"openai_responses_mode":"force_responses"}});
        account["rate_multiplier"] = json!(if name == "known" { 2 } else { 0 });
        if name == "known" {
            account["extra"]["openai_compact_supported"] = json!(false);
            account["extra"]["openai_compact_checked_at"] = json!("2026-01-06T10:00:00Z");
            account["extra"]["openai_compact_last_status"] = json!(404);
            account["extra"]["openai_compact_last_error"] = json!("synthetic probe outcome");
        }
        let (s, v) = api(
            &app,
            "POST",
            "admin/accounts",
            Some(account),
            admin["access_token"].as_str(),
        )
        .await;
        assert_eq!(s, 200);
        account_ids.push(v["data"]["id"].as_str().unwrap().to_owned());
    }
    let (_, key) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"compact","group_id":group})),
        user["access_token"].as_str(),
    )
    .await;
    let send = |path: &str, id: &str, stream: bool| {
        let req = json!({"model":"gpt-4.1-mini","input":[{"type":"compaction_trigger"}],"stream":stream,
            "instructions":id,"store":true,"prompt_cache_key":"synthetic-session","max_output_tokens":1});
        app.clone().oneshot(
            Request::post(path)
                .header("x-api-key", key["data"]["key"].as_str().unwrap())
                .header("idempotency-key", id)
                .header("accept", "text/event-stream")
                .body(Body::from(req.to_string()))
                .unwrap(),
        )
    };
    for (path, id, inbound, upstream, stream) in [
        (
            "/v1/responses/compact",
            "explicit",
            "/v1/responses/compact",
            "/v1/responses/compact",
            true,
        ),
        (
            "/backend-api/codex/responses/compact/detail/",
            "nested",
            "/v1/responses/compact",
            "/v1/responses/compact/detail",
            false,
        ),
        (
            "/responses",
            "promoted",
            "/v1/responses",
            "/v1/responses/compact",
            false,
        ),
    ] {
        if id != "explicit" {
            assert_eq!(
                api(
                    &app,
                    "PUT",
                    "admin/settings",
                    Some(json!({"openai_advanced_scheduler_enabled":id != "nested"})),
                    admin["access_token"].as_str()
                )
                .await
                .0,
                200
            );
        }
        let res = send(path, id, stream).await.unwrap();
        assert_eq!(res.status(), 200);
        let rid = res.headers()["x-client-request-id"]
            .to_str()
            .unwrap()
            .to_owned();
        let actual: Value =
            serde_json::from_slice(&to_bytes(res.into_body(), 8192).await.unwrap()).unwrap();
        assert_eq!(actual["object"], "response.compaction");
        assert!(actual.get("model").is_none() && actual.get("created_at").is_none());
        let (_, detail) = api(
            &app,
            "GET",
            &format!("usage/{rid}"),
            None,
            user["access_token"].as_str(),
        )
        .await;
        assert_eq!(detail["data"]["account_id"], account_ids[2]);
        assert_eq!(detail["data"]["inbound_endpoint"], inbound);
        assert_eq!(detail["data"]["native_compaction_v2"], false);
        assert_eq!(detail["data"]["output_tokens"], 4);
        // Compact sends the full-size model, while the mapped billing model is Mini.
        assert_eq!(
            easyapi::usage_cost_e10(&detail["data"]["actual_cost"].to_string()),
            Some(104000)
        );
        assert_eq!(detail["data"]["request_type"], "sync");
        let (_, list) = api(
            &app,
            "GET",
            "admin/usage?request_type=sync",
            None,
            admin["access_token"].as_str(),
        )
        .await;
        let row = list["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == rid)
            .unwrap();
        assert_eq!(row["upstream_endpoint"], upstream);
        assert!(row.get("upstream_response_model").is_none());
        assert_eq!(send(path, id, stream).await.unwrap().status(), 409);
    }
    let bridge = json!({"model":"gpt-4.1-mini","input":[{"type":"compaction_trigger"}],"instructions":"bridge","stream":"TRUE"});
    let request = Request::post("/responses")
        .header("x-api-key", key["data"]["key"].as_str().unwrap())
        .body(Body::from(bridge.to_string()))
        .unwrap();
    let res = tokio::time::timeout(
        std::time::Duration::from_secs(40),
        app.clone().oneshot(request),
    )
    .await
    .expect("bridge heartbeat must commit headers while the upstream is waiting")
    .unwrap();
    release_bridge.notify_one();
    assert_eq!(res.status(), 200);
    assert_eq!(res.headers()["content-type"], "text/event-stream");
    let id = res.headers()["x-client-request-id"]
        .to_str()
        .unwrap()
        .to_owned();
    let bytes = to_bytes(res.into_body(), 8192).await.unwrap();
    assert!(bytes.starts_with(b": keepalive\n\n"));
    let events = std::str::from_utf8(&bytes)
        .unwrap()
        .lines()
        .filter_map(|l| l.strip_prefix("data: "))
        .map(|s| serde_json::from_str::<Value>(s).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0]["type"], "response.output_item.done");
    assert_eq!(events[0]["output_index"], 0);
    assert_eq!(events[0]["item"]["type"], "compaction");
    assert_eq!(events[1]["type"], "response.completed");
    assert_eq!(events[1]["response"]["id"], "cmp_fixture");
    assert_eq!(events[1]["response"]["object"], "response");
    assert!(events[1]["response"].get("usage").is_none());
    let (_, detail) = api(
        &app,
        "GET",
        &format!("usage/{id}"),
        None,
        user["access_token"].as_str(),
    )
    .await;
    assert_eq!(detail["data"]["request_type"], "sync");
    assert_eq!(detail["data"]["output_tokens"], 4);
    // Compact sends the full-size model, while the mapped billing model is Mini.
    assert_eq!(
        easyapi::usage_cost_e10(&detail["data"]["actual_cost"].to_string()),
        Some(104000)
    );
    assert_eq!(
        send("/responses/compact/%2e%2e/x", "bad-path", false)
            .await
            .unwrap()
            .status(),
        404
    );
    let (status, stats) = api(
        &app,
        "GET",
        "admin/usage/stats?scope=all",
        None,
        admin["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200);
    for (path, count) in [
        ("/v1/responses -> /v1/responses/compact", 2),
        ("/v1/responses/compact -> /v1/responses/compact/detail", 1),
    ] {
        assert!(
            stats["data"]["endpoint_paths"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["endpoint"] == path && r["requests"] == count)
        );
    }
    let invalid = send("/responses/compact", "incomplete-meter", false)
        .await
        .unwrap();
    assert_eq!(invalid.status(), 502);
    assert_eq!(
        send("/responses/compact", "incomplete-meter", false)
            .await
            .unwrap()
            .status(),
        409
    );
    let jwt = admin["access_token"].as_str();
    let mini = json!({"platform":"openai","models":["gpt-4.1-mini"],"billing_mode":"per_request","per_request_price":0.001});
    let full = json!({"platform":"openai","models":["gpt-4.1-2025-04-14"],"billing_mode":"per_request","per_request_price":0.003});
    let (s, channel) = api(&app,"POST","admin/channels",Some(json!({"name":"compact upstream",
        "group_ids":[group],"billing_model_source":"upstream","restrict_models":true,"model_pricing":[mini]})),jwt).await;
    assert_eq!(s, 200, "{channel}");
    let channel_path = format!("admin/channels/{}", channel["data"]["id"].as_str().unwrap());
    assert_eq!(
        send("/responses/compact", "excluded-target", false)
            .await
            .unwrap()
            .status(),
        503
    );
    assert_eq!(hits.load(Ordering::SeqCst), 5);
    assert_eq!(
        api(
            &app,
            "PUT",
            &channel_path,
            Some(json!({"model_pricing":[mini,full]})),
            jwt
        )
        .await
        .0,
        200
    );
    let allowed = send("/responses/compact", "allowed-target", false)
        .await
        .unwrap();
    assert_eq!(allowed.status(), 200);
    let cost: String = sqlx::query_scalar("SELECT actual_cost FROM message_calls WHERE id=?")
        .bind(allowed.headers()["x-client-request-id"].to_str().unwrap())
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(cost, "0.00100000");
    assert_eq!(
        api(
            &app,
            "PUT",
            &channel_path,
            Some(json!({"status":"disabled"})),
            jwt
        )
        .await
        .0,
        200
    );
    // The original bulk editor can switch off compact and clear just its model mapping.
    let update = json!({"account_ids": &account_ids[1..], "extra":{"openai_compact_mode":"force_off"},
        "credentials":{"compact_model_mapping":{}}});
    assert_eq!(
        api(
            &app,
            "POST",
            "admin/accounts/bulk-update",
            Some(update),
            admin["access_token"].as_str()
        )
        .await
        .0,
        200
    );
    let (_, account) = api(
        &app,
        "GET",
        &format!("admin/accounts/{}", account_ids[2]),
        None,
        admin["access_token"].as_str(),
    )
    .await;
    assert_eq!(
        account["data"]["extra"]["openai_compact_checked_at"],
        "2026-01-06T10:00:00Z"
    );
    assert_eq!(account["data"]["extra"]["openai_compact_mode"], "force_off");
    assert_eq!(
        account["data"]["credentials"]["compact_model_mapping"],
        json!({})
    );
    let disabled = send("/responses/compact", "all-off", false).await.unwrap();
    assert_eq!(disabled.status(), 503);
    let error: Value =
        serde_json::from_slice(&to_bytes(disabled.into_body(), 8192).await.unwrap()).unwrap();
    assert_eq!(error["error"]["type"], "compact_not_supported");
    assert_eq!(hits.load(Ordering::SeqCst), 6);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM wallet_usage_debits")
            .fetch_one(&db)
            .await
            .unwrap(),
        5
    );
    server.abort();
}

#[tokio::test]
async fn legacy_cost_priority_uses_eligible_accounts_and_keeps_wallet_tariff() {
    const CHILD: &str = "EASYAPI_LEGACY_COST_ORDER_FIXTURE";
    if std::env::var_os(CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact","responses_http::legacy_cost_priority_uses_eligible_accounts_and_keeps_wallet_tariff"])
            .env(CHILD,"1")
            .env("SECURITY_URL_ALLOWLIST_ENABLED","true")
            .env("SECURITY_URL_ALLOWLIST_UPSTREAM_HOSTS","127.0.0.1")
            .env("SECURITY_URL_ALLOWLIST_ALLOW_PRIVATE_HOSTS","true")
            .env("SECURITY_URL_ALLOWLIST_ALLOW_INSECURE_HTTP","true")
            .output().unwrap();
        assert!(
            output.status.success(),
            "loopback scheduling fixture failed"
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed; 0 failed"));
        return;
    }
    let (dir, _, db) = native_fixture().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let started = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let upstream = {
        let (started, release) = (started.clone(), release.clone());
        move |axum::Json(req): axum::Json<Value>| {
            let (started, release) = (started.clone(), release.clone());
            async move {
                if req["input"] == "hold" {
                    started.notify_one();
                    release.notified().await;
                }
                axum::Json(
                    json!({"object":"response","id":"resp_route","status":"completed",
                    "model":req["model"],"output":[{"id":"msg_route","type":"message","role":"assistant","content":[{"type":"output_text","text":"OK"}]}],"usage":{"input_tokens":10,"output_tokens":5}}),
                )
            }
        }
    };
    let billing_started = Arc::new(tokio::sync::Notify::new());
    let billing_release = Arc::new(tokio::sync::Notify::new());
    let billing = {
        let (started, release) = (billing_started.clone(), billing_release.clone());
        move || {
            let (started, release) = (started.clone(), release.clone());
            async move {
                started.notify_one();
                release.notified().await;
                axum::Json(
                    json!({"object":"easysub2api.key_billing","schema_version":1,"billing_scope":"token",
            "group_rate_multiplier":0.1,"resolved_rate_multiplier":0.1,"effective_rate_multiplier":0.1,
            "peak_rate_enabled":false,"observed_at":chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now())}),
                )
            }
        }
    };
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new()
                .route("/v1/responses", axum::routing::post(upstream))
                .route("/v1/easysub2api/billing", axum::routing::get(billing)),
        )
        .await
        .unwrap();
    });
    let app = easyapi::router_with_transports(
        easyapi::Store::open(&dir.path().join("app.sqlite"))
            .await
            .unwrap()
            .with_legacy_gemini_config()
            .unwrap(),
        chrono_tz::UTC,
        None,
        "0.000001",
        false,
        easyapi::OpenAiWsConfig::new(false, 2, Some(&origin)).unwrap(),
    )
    .unwrap();
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let group = "00000000-0000-7000-8000-000000000001";
    sqlx::raw_sql("UPDATE groups SET platform='openai'; UPDATE users SET concurrency=4 WHERE id='b'; UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='b'").execute(&db).await.unwrap();
    for (name, priority, rate) in [("usual", 1, 2.0), ("cheaper", 9, 0.25)] {
        let (status, _) = api(
            &app,
            "POST",
            "admin/accounts",
            Some(json!({"name":name,"type":"apikey","platform":"openai",
            "extra":{"openai_responses_mode":"force_responses"},"concurrency":1,"priority":priority,"rate_multiplier":rate,"group_ids":[group],
            "credentials":{"api_key":format!("synthetic-{name}"),"base_url":format!("{origin}/v1")}})),
            jwt,
        )
        .await;
        assert_eq!(status, 200);
    }
    let owner = user["access_token"].as_str();
    let (_, k) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"cost","group_id":group})),
        owner,
    )
    .await;
    let invoke = async |id: &str| {
        let res = app
            .clone()
            .oneshot(
                Request::post("/v1/responses")
                    .header("x-api-key", k["data"]["key"].as_str().unwrap())
                    .header("idempotency-key", id)
                    .body(Body::from(
                        json!({"model":"gpt-4.1-mini","input":id,"max_output_tokens":16})
                            .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), 200, "{id}");
        sqlx::query_as::<_,(String,String,i64)>("SELECT a.name,m.actual_cost,m.account_rate_e4 FROM message_calls m JOIN upstream_accounts a ON a.id=m.account_id WHERE m.state='settled' AND m.id=?")
            .bind(res.headers()["x-client-request-id"].to_str().unwrap()).fetch_one(&db).await.unwrap()
    };
    let field = "openai_low_upstream_rate_priority_enabled";
    let update = async |value, token| {
        api(
            &app,
            "PUT",
            "admin/settings",
            Some(json!({field:value})),
            token,
        )
        .await
        .0
    };
    let usual = ("usual".to_owned(), "0.00001200".to_owned(), 20000);
    let cheap = ("cheaper".to_owned(), "0.00001200".to_owned(), 2500);
    assert_eq!(
        api(&app, "GET", "admin/settings", None, jwt).await.1["data"][field],
        false
    );
    assert_eq!(invoke("initial").await, usual);
    assert_eq!(update(json!(true), owner).await, 403);
    assert_eq!(update(json!("true"), jwt).await, 400);
    assert_eq!(update(json!(true), jwt).await, 200);
    assert_eq!(update(Value::Null, jwt).await, 200);
    assert_eq!(
        api(&app, "GET", "admin/settings", None, jwt).await.1["data"][field],
        true
    );
    assert_eq!(invoke("preferred").await, cheap);
    let spillover = async {
        started.notified().await;
        let result = invoke("spillover").await;
        release.notify_one();
        result
    };
    let (held, alternate) = tokio::time::timeout(std::time::Duration::from_secs(15), async {
        tokio::join!(invoke("hold"), spillover)
    })
    .await
    .unwrap();
    assert_eq!(held, cheap);
    assert_eq!(alternate, usual);
    sqlx::query("UPDATE upstream_account_data SET temp_unschedulable_until=unixepoch()+3600 WHERE account_id=(SELECT id FROM upstream_accounts WHERE name='cheaper')").execute(&db).await.unwrap();
    assert_eq!(invoke("cooldown").await, usual);
    sqlx::query("UPDATE upstream_account_data SET temp_unschedulable_until=NULL")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(invoke("eligible-again").await, cheap);
    // With a single top-ranked candidate the advanced lottery cannot mask
    // whether the legacy low-rate preference was suppressed.
    assert_eq!(api(&app,"PUT","admin/settings",Some(json!({
        "openai_advanced_scheduler_lb_top_k":"1","openai_advanced_scheduler_weight_priority":"20",
        "openai_advanced_scheduler_weight_upstream_cost":"0","openai_advanced_scheduler_weight_ttft":"0"
    })),jwt).await.0,200);
    sqlx::query("UPDATE panel_settings SET openai_advanced_scheduler_enabled=' True '")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(invoke("legacy-switch-suppressed").await, usual);
    sqlx::query("UPDATE panel_settings SET openai_advanced_scheduler_enabled=NULL")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(update(json!(false), jwt).await, 200);
    assert_eq!(invoke("disabled").await, usual);
    let id: String = sqlx::query_scalar("SELECT id FROM upstream_accounts WHERE name='usual'")
        .fetch_one(&db)
        .await
        .unwrap();
    let probe_path = format!("admin/accounts/{id}/upstream-billing-probe");
    let probe_once = || api(&app, "POST", &probe_path, None, jwt);
    let change_switch = async {
        billing_started.notified().await;
        let changed = api(
            &app,
            "PUT",
            &format!("admin/accounts/{id}"),
            Some(json!({"upstream_billing_probe_enabled":true})),
            jwt,
        )
        .await
        .0;
        billing_release.notify_one();
        changed
    };
    let ((status, conflict), changed) =
        tokio::time::timeout(std::time::Duration::from_secs(15), async {
            tokio::join!(probe_once(), change_switch)
        })
        .await
        .unwrap();
    assert_eq!(changed, 200);
    assert_eq!(
        (status, conflict["reason"].as_str()),
        (409, Some("UPSTREAM_BILLING_PROBE_IDENTITY_CHANGED"))
    );
    assert_eq!(update(json!(true), jwt).await, 200);
    assert_eq!(invoke("no-stale-write").await, cheap);
    billing_release.notify_one();
    let (status, probe) = probe_once().await;
    assert_eq!(status, 200);
    assert_eq!(probe["data"]["snapshot"]["status"], "ok");
    assert_eq!(update(json!(true), jwt).await, 200);
    assert_eq!(invoke("fresh-probe-wins").await, usual);
    server.abort();
}

#[tokio::test]
async fn responses_oauth_expiry_and_fast_policy_precede_forwarding_and_billing() {
    let (_dir, app, db) = native_fixture().await;
    sqlx::raw_sql("UPDATE groups SET platform='openai'; UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='b'").execute(&db).await.unwrap();
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let group = "00000000-0000-7000-8000-000000000001";
    let (_, key) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"oauth","group_id":group})),
        user["access_token"].as_str(),
    )
    .await;
    let create = async |name: &str, expiry: Value, priority: i32| {
        let (s,reply)=api(&app,"POST","admin/accounts",Some(json!({"name":name,"platform":"openai","type":"oauth","priority":priority,"group_ids":[group],"concurrency":2,"credentials":{"access_token":"offline-fixture","expires_at":expiry},"extra":{"openai_passthrough":true}})),admin["access_token"].as_str()).await;
        assert_eq!(s, 200);
        reply["data"]["id"].as_str().unwrap().to_owned()
    };
    let expired = create("expired", json!("1"), 1).await;
    let active = create("ready", json!("2099-01-01T00:00:00Z"), 2).await;
    let policy = json!({"rules":[{"scope":"oauth","service_tier":"priority","action":"block","error_message":"fixture policy"}]});
    let (status, _) = api(
        &app,
        "PUT",
        "admin/settings",
        Some(json!({"openai_fast_policy_settings":policy})),
        admin["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200);
    let req=Request::post("/v1/responses").header("x-api-key",key["data"]["key"].as_str().unwrap()).body(Body::from(json!({"model":"gpt-4.1-mini","input":"offline","service_tier":"priority","max_output_tokens":1}).to_string())).unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status().as_u16(), 403);
    let check = async |id: &str| {
        sqlx::query_scalar::<_, String>(
            "SELECT status FROM upstream_account_data WHERE account_id=?",
        )
        .bind(id)
        .fetch_one(&db)
        .await
        .unwrap()
    };
    assert_eq!(check(&expired).await, "error");
    assert_eq!(check(&active).await, "active");
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM message_calls")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn oauth_reference_rate_changes_selection_without_charging() {
    let (_dir, app, db) = native_fixture().await;
    sqlx::raw_sql("UPDATE groups SET platform='openai'; UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='b'").execute(&db).await.unwrap();
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let owner = user["access_token"].as_str();
    let group = "00000000-0000-7000-8000-000000000001";
    let (_, key) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"compare","group_id":group})),
        owner,
    )
    .await;
    for (kind, rate, credentials) in [
        ("apikey", 0.5, json!({"api_key":"fixture"})),
        (
            "oauth",
            0.1,
            json!({"access_token":"fixture","plan_type":" Plus "}),
        ),
    ] {
        let extra = if kind == "oauth" {
            json!({"openai_passthrough":true})
        } else {
            json!({})
        };
        let body = json!({"name":kind,"platform":"openai","type":kind,"group_ids":[group],
            "rate_multiplier":rate,"priority":1,"concurrency":1,"credentials":credentials,
            "extra":extra});
        assert_eq!(
            api(&app, "POST", "admin/accounts", Some(body), jwt).await.0,
            200
        );
    }
    let field = "openai_oauth_scheduling_rate_multiplier";
    let read = || api(&app, "GET", "admin/settings", None, jwt);
    assert_eq!(read().await.1["data"][field], 1);
    let policy = json!({"rules":[{"scope":"apikey","action":"block","error_message":"selected apikey"},
        {"scope":"oauth","action":"block","error_message":"selected oauth"}]});
    assert_eq!(api(&app,"PUT","admin/settings",Some(json!({"openai_low_upstream_rate_priority_enabled":true,"openai_fast_policy_settings":policy})),jwt).await.0,200);
    let selected = async |expected: &str| {
        let request = Request::post("/v1/responses")
            .header("x-api-key", key["data"]["key"].as_str().unwrap())
            .body(Body::from(
                json!({"model":"gpt-4.1-mini","input":"offline","service_tier":"priority"})
                    .to_string(),
            ))
            .unwrap();
        let res = app.clone().oneshot(request).await.unwrap();
        assert_eq!(res.status(), 403);
        let bytes = axum::body::to_bytes(res.into_body(), 8192).await.unwrap();
        let doc: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(doc["error"]["message"], expected);
    };
    selected("selected apikey").await;
    assert_eq!(
        api(&app, "PUT", "admin/settings", Some(json!({field:0})), owner)
            .await
            .0,
        403
    );
    for (value, expected) in [
        (json!(0), "selected oauth"),
        (json!(2), "selected apikey"),
        (Value::Null, "selected oauth"),
    ] {
        assert_eq!(
            api(
                &app,
                "PUT",
                "admin/settings",
                Some(json!({field:value})),
                jwt
            )
            .await
            .0,
            200
        );
        assert_eq!(read().await.1["data"].get(field), Some(&value));
        selected(expected).await;
    }
    let (status, error) = api(&app, "PUT", "admin/settings", Some(json!({field:-1})), jwt).await;
    assert_eq!(status, 400);
    assert_eq!(
        error["reason"],
        "INVALID_OPENAI_OAUTH_SCHEDULING_RATE_MULTIPLIER"
    );
    let advanced = "openai_advanced_scheduler_enabled";
    let subscription = "openai_advanced_scheduler_subscription_priority_enabled";
    assert_eq!(read().await.1["data"][subscription], false);
    let patch = async |body: Value| api(&app, "PUT", "admin/settings", Some(body), jwt).await;
    assert_eq!(
        api(
            &app,
            "PUT",
            "admin/settings",
            Some(json!({subscription:true})),
            owner
        )
        .await
        .0,
        403
    );
    assert_eq!(patch(json!({subscription:"true"})).await.0, 400);
    sqlx::query("UPDATE upstream_account_data SET priority=10 WHERE account_id=(SELECT id FROM upstream_accounts WHERE name='oauth')")
        .execute(&db).await.unwrap();
    assert_eq!(
        patch(json!({subscription:true,"openai_low_upstream_rate_priority_enabled":false}))
            .await
            .0,
        200
    );
    selected("selected apikey").await;
    assert_eq!(
        patch(json!({advanced:true,subscription:null})).await.1["data"][subscription],
        true
    );
    selected("selected oauth").await;
    sqlx::raw_sql("INSERT INTO live_slot_inventory_source VALUES(1,'priority-fixture');
        INSERT INTO account_import_origins SELECT 'priority-fixture','paid-plan',id,zeroblob(32),'{}' FROM upstream_accounts WHERE name='oauth';
        INSERT INTO live_imported_slots VALUES('account','paid-plan',zeroblob(32),(unixepoch()+600)*1000);")
        .execute(&db).await.unwrap();
    selected("selected apikey").await;
    // A full load-factor bucket can still have a real concurrency slot.
    sqlx::query("UPDATE upstream_account_data SET concurrency=2,load_factor=1 WHERE account_id=(SELECT id FROM upstream_accounts WHERE name='oauth')")
        .execute(&db).await.unwrap();
    selected("selected oauth").await;
    sqlx::query("DELETE FROM live_imported_slots WHERE principal_id='paid-plan'")
        .execute(&db)
        .await
        .unwrap();
    selected("selected oauth").await;
    assert_eq!(
        patch(json!({advanced:false})).await.1["data"][subscription],
        true
    );
    selected("selected apikey").await;
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM message_calls")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
}

pub(super) async fn reject_codex_tunnel() -> (
    u16,
    tokio::sync::oneshot::Sender<()>,
    tokio::task::JoinHandle<usize>,
) {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    // No TLS tunnel is opened. Both the account privacy task and a Responses attempt
    // may reach this listener, so accept every CONNECT until all receipts are inspected.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (stop, mut stopping) = tokio::sync::oneshot::channel();
    let proxy = tokio::spawn(async move {
        let mut hits = 0;
        loop {
            let (stream, _) = tokio::select! {
                _ = &mut stopping => return hits,
                accepted = listener.accept() => accepted.unwrap(),
            };
            let mut stream = BufReader::new(stream);
            let mut line = String::new();
            // Idle proxy preconnects can be closed before sending an HTTP request.
            if stream.read_line(&mut line).await.unwrap() == 0 {
                continue;
            }
            // The proxy's background latency probe shares this listener with the tunnel.
            let tunnel = line.starts_with("CONNECT chatgpt.com:443 ");
            assert!(
                tunnel
                    || line.starts_with("GET http://ip-api.com/json/?lang=zh-CN ")
                    || line.starts_with("GET http://api64.ipify.org/?format=json ")
            );
            loop {
                line.clear();
                assert!(stream.read_line(&mut line).await.unwrap() > 0);
                if line == "\r\n" {
                    break;
                }
                assert!(!line.to_ascii_lowercase().starts_with("authorization:"));
            }
            stream
                .get_mut()
                .write_all(
                    b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await
                .unwrap();
            hits += usize::from(tunnel);
        }
    });
    (port, stop, proxy)
}

async fn mapped_codex_fixture(
    app: &Router,
    db: &sqlx::SqlitePool,
    jwt: Option<&str>,
) -> (
    Value,
    Value,
    tokio::sync::oneshot::Sender<()>,
    tokio::task::JoinHandle<usize>,
) {
    let user = login(app, "b").await;
    let group = "00000000-0000-7000-8000-000000000001";
    sqlx::raw_sql(
        "UPDATE groups SET platform='openai',config=json_set(config,'$.long_context_pricing_enabled',json('true')); UPDATE users SET concurrency=5 WHERE id='b';
        UPDATE wallet_balances SET recharge_balance='20.00000000' WHERE user_id='b'",
    )
    .execute(db)
    .await
    .unwrap();

    let (port, stop, proxy) = reject_codex_tunnel().await;
    let (status, data) = api(
        app,
        "POST",
        "admin/proxies",
        Some(json!({
            "name":"offline", "protocol":"http", "host":"127.0.0.1", "port":port
        })),
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    let (status, account) = api(app,"POST","admin/accounts",Some(json!({
        "name":"native","type":"oauth","platform":"openai","concurrency":5,"group_ids":[group],
        "extra":{"openai_long_context_billing_enabled":true,"request_integrity_mode":"enforce","codex_fingerprint_mode":"session"},"proxy_id":data["data"]["id"],"credentials":{"access_token":"offline-fixture","base_url":"https://unused.invalid",
            "model_mapping":{"local-*":"gpt-4.1-nano","subscription-text":"gpt-6.1-sol","other-text":"gpt-6.2-sol"}}
    })),jwt).await;
    assert_eq!(status, 200);
    assert_eq!(account["data"]["proxy_id"], data["data"]["id"]);
    let (_, key) = api(
        app,
        "POST",
        "keys",
        Some(json!({"name":"mapped","group_id":group})),
        user["access_token"].as_str(),
    )
    .await;

    (account, key, stop, proxy)
}

#[tokio::test]
async fn codex_adapter_reserves_by_mapped_model_for_http_and_chat_and_never_debits_a_tunnel_failure()
 {
    let (_dir, app, db) = native_fixture().await;
    let admin = login(&app, "a").await;
    let (account, key, stop, proxy) =
        mapped_codex_fixture(&app, &db, admin["access_token"].as_str()).await;

    for (route, cap) in [
        ("responses", "max_tokens"),
        ("responses", "max_completion_tokens"),
        ("responses", "max_output_tokens"),
        ("chat/completions", "max_completion_tokens"),
    ] {
        let mut body = json!({"model":"local-text", cap:1, "stream":false});
        if route == "responses" {
            body["input"] = json!("hello");
        } else {
            body["messages"] = json!([{"role":"user","content":"hello"}]);
            body["tools"] = json!([{"type":"function","function":{"name":"file/read","parameters":{"type":"object"}}}]);
        }
        let request = Request::post(format!("/v1/{route}"))
            .header("x-api-key", key["data"]["key"].as_str().unwrap())
            .header(
                "idempotency-key",
                format!("test-{}-{cap}", route.replace('/', "-")),
            )
            .body(Body::from(body.to_string()))
            .unwrap();
        let response = tokio::time::timeout(
            std::time::Duration::from_secs(15),
            app.clone().oneshot(request),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(response.status(), 502, "{route} {cap}");
        let row: (String, String, String) =
            sqlx::query_as("SELECT account_id,model,estimate FROM message_calls WHERE id=?")
                .bind(response.headers()["x-client-request-id"].to_str().unwrap())
                .fetch_one(&db)
                .await
                .unwrap();
        assert_eq!(row.0, account["data"]["id"].as_str().unwrap());
        assert_eq!(row.1, "gpt-4.1-nano");
        let estimate: bigdecimal::BigDecimal = row.2.parse().unwrap();
        assert!(
            estimate > "0.01".parse::<bigdecimal::BigDecimal>().unwrap(),
            "{route} {cap}"
        );
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM wallet_usage_debits")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    stop.send(()).unwrap();
    assert!(proxy.await.unwrap() >= 4);
}

#[tokio::test]
async fn ordinary_oauth_reserves_for_mapped_text_and_never_sends_a_bearer_to_the_proxy() {
    let (_dir, app, db) = native_fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let (account, key, stop, proxy) = mapped_codex_fixture(&app, &db, jwt).await;
    for (name, target, version, cap) in [
        (
            "local-text",
            "gpt-4.1-nano",
            "gpt-4.1-nano-v1",
            "max_output_tokens",
        ),
        (
            "local-text",
            "gpt-4.1-nano",
            "gpt-4.1-nano-v1",
            "max_tokens",
        ),
        (
            "subscription-text",
            "gpt-6.1-sol",
            "gpt-6.1-sol-v1",
            "max_output_tokens",
        ),
        (
            "other-text",
            "gpt-6.2-sol",
            "gpt-6.2-sol-long-v1",
            "max_output_tokens",
        ),
    ] {
        let req = Request::post("/v1/responses")
            .header("x-api-key", key["data"]["key"].as_str().unwrap())
            .header("idempotency-key", format!("{name}-{cap}"))
            .body(Body::from(
                json!({"model":name,"input":"hello","instructions":"Test.",cap:1}).to_string(),
            ))
            .unwrap();
        let res =
            tokio::time::timeout(std::time::Duration::from_secs(10), app.clone().oneshot(req))
                .await
                .unwrap()
                .unwrap();
        assert_eq!(res.status(), 502);
        let row: (String,String,String,String,String) = sqlx::query_as("SELECT account_id,requested_model,model,price_version,estimate FROM message_calls WHERE id=?")
            .bind(res.headers()["x-client-request-id"].to_str().unwrap()).fetch_one(&db).await.unwrap();
        assert_eq!(row.0, account["data"]["id"].as_str().unwrap());
        assert_eq!((&*row.1, &*row.2, &*row.3), (name, target, version));
        if name == "local-text" {
            let estimate: bigdecimal::BigDecimal = row.4.parse().unwrap();
            // The Codex wire omits both caps. Reserve against the mapped model for either spelling.
            assert!(
                estimate > "0.01".parse::<bigdecimal::BigDecimal>().unwrap(),
                "{cap}"
            );
        }
    }
    let integrity = format!(
        "admin/accounts/{}/anti-degrade/integrity",
        account["data"]["id"].as_str().unwrap()
    );
    for (mode, expected) in [("enforce", 400), ("observe", 502)] {
        let (status, doc) = api(&app, "PUT", &integrity, Some(json!({"mode":mode})), jwt).await;
        assert_eq!(status, 200, "{doc}");
        let receipts: i64 = sqlx::query_scalar("SELECT count(*) FROM message_calls")
            .fetch_one(&db)
            .await
            .unwrap();
        let req = Request::post("/v1/responses")
            .header("x-api-key", key["data"]["key"].as_str().unwrap())
            .header("idempotency-key", format!("verbosity-{mode}"))
            .body(Body::from(json!({"model":"local-text","input":"hello","instructions":"Test.","text":{"verbosity":"low"}}).to_string()))
            .unwrap();
        let response = app.clone().oneshot(req).await.unwrap();
        assert_eq!(response.status(), expected);
        if expected == 400 {
            let error: Value =
                serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap())
                    .unwrap();
            assert_eq!(
                error["error"]["message"],
                "Account protection rejected the request"
            );
            assert_eq!(
                sqlx::query_scalar::<_, i64>("SELECT count(*) FROM message_calls")
                    .fetch_one(&db)
                    .await
                    .unwrap(),
                receipts
            );
        }
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM wallet_usage_debits")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    stop.send(()).unwrap();
    assert!(proxy.await.unwrap() >= 4);
}

#[tokio::test]
async fn codex_text_limit_retry_and_concurrent_recovery_use_one_versioned_debit() {
    let (dir, _, db) = native_fixture().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let hits = Arc::new(AtomicUsize::new(0));
    let seen = hits.clone();
    let upstream = move |axum::Json(wire): axum::Json<Value>| {
        let hit = seen.fetch_add(1, Ordering::SeqCst);
        async move {
            assert_eq!(wire["model"], "gpt-5.3-codex");
            assert_eq!(wire["service_tier"], "priority");
            assert_eq!(wire["reasoning"]["effort"], "max");
            if hit == 0 {
                assert_eq!(wire["max_output_tokens"], 64000);
            }
            if hit == 0 || wire["max_output_tokens"] == 127999 {
                return (axum::http::StatusCode::BAD_REQUEST, axum::Json(json!({
                    "error":{"type":"invalid_request_error","message":"Unsupported parameter: max_output_tokens"}
                }))).into_response();
            }
            if hit == 1 {
                assert!(wire.get("max_output_tokens").is_none());
            }
            axum::Json(json!({"id":"resp_catalog","object":"response","status":"completed",
                "model":"gpt-5.3-codex","output":[],"usage":{"input_tokens":272000,"output_tokens":100000,
                "input_tokens_details":{"cached_tokens":2000},"total_tokens":372000,"attribution":{"source":"synthetic"}}})).into_response()
        }
    };
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new().route("/v1/responses", axum::routing::post(upstream)),
        )
        .await
        .unwrap();
    });
    let path = dir.path().join("app.sqlite");
    let store = easyapi::Store::open(&path).await.unwrap();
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
    sqlx::raw_sql("UPDATE groups SET platform='openai'; UPDATE wallet_balances SET recharge_balance='10.00000000',bonus_balance='0.00000000' WHERE user_id='b'").execute(&db).await.unwrap();
    let group = "00000000-0000-7000-8000-000000000001";
    let (s,account) = api(&app,"POST","admin/accounts",Some(json!({"name":"catalog","type":"apikey","platform":"openai","group_ids":[group],"concurrency":1,
        "credentials":{"base_url":origin,"api_key":"offline","model_forwarding":{"published":"gpt-5.3-codex","vendor-alias":"gpt-5.3-codex"},"model_mapping":{"gpt-4.1-mini":"gpt-5.3-codex"}}})),admin["access_token"].as_str()).await;
    assert_eq!(s, 200);
    let (s, key) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"catalog","group_id":group})),
        user["access_token"].as_str(),
    )
    .await;
    assert_eq!(s, 200);
    let call_effort = async |max: u64, tag: &str, effort: &str| {
        let request=Request::post("/v1/responses").header("x-api-key",key["data"]["key"].as_str().unwrap())
            .header("idempotency-key",tag)
            .body(Body::from(json!({"model":"published","input":"text","max_output_tokens":max,"service_tier":"priority","reasoning":{"effort":effort}}).to_string())).unwrap();
        app.clone().oneshot(request).await.unwrap()
    };
    let call = async |max: u64, tag: &str| call_effort(max, tag, "max").await;
    assert_eq!(call(128001, "versioned-codex").await.status(), 400);
    assert_eq!(hits.load(Ordering::SeqCst), 0);
    sqlx::query("CREATE TRIGGER stop_catalog_debit BEFORE INSERT ON wallet_usage_debits BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    assert_eq!(call(64000, "versioned-codex").await.status(), 500);
    assert_eq!(hits.load(Ordering::SeqCst), 2);
    let receipt: (String,String,String,String,i64,i64,i64) = sqlx::query_as("SELECT requested_model,model,price_version,actual_cost,input_tokens,output_tokens,cached_input FROM message_calls WHERE state='metered'").fetch_one(&db).await.unwrap();
    assert_eq!(
        receipt,
        (
            "published".into(),
            "gpt-5.3-codex".into(),
            "gpt-5.3-codex-v1".into(),
            "3.74570000".into(),
            270000,
            100000,
            2000
        )
    );
    sqlx::query("DROP TRIGGER stop_catalog_debit")
        .execute(&db)
        .await
        .unwrap();
    let reopened = easyapi::Store::open(&path).await.unwrap();
    let (first, second) = tokio::join!(
        easyapi::recover_message_charges(&reopened),
        easyapi::recover_message_charges(&reopened)
    );
    first.unwrap();
    second.unwrap();
    assert_eq!(call(64000, "versioned-codex").await.status(), 409);
    let totals:(i64,i64,String)=sqlx::query_as("SELECT (SELECT count(*) FROM wallet_usage_debits),(SELECT count(*) FROM native_usage_history WHERE price_version='gpt-5.3-codex-v1'),recharge_balance FROM wallet_balances WHERE user_id='b'").fetch_one(&db).await.unwrap();
    assert_eq!(totals, (1, 1, "6.25430000".into()));
    let set_prices = async |cards: Value| {
        let (status, body) = api(
            &app,
            "PUT",
            &format!("admin/groups/{group}"),
            Some(json!({"model_pricing":cards})),
            admin["access_token"].as_str(),
        )
        .await;
        assert_eq!(status, 200, "{body}");
    };
    let custom: Value = serde_json::from_str("0.000000005012345").unwrap();
    set_prices(json!([{"models":["GPT-5.3-*"],"input_price":custom,"output_price":0,"cache_read_price":0}])).await;
    sqlx::query("CREATE TRIGGER stop_group_debit BEFORE INSERT ON wallet_usage_debits BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    assert_eq!(call(128000, "group-quote").await.status(), 500);
    let (id,actual):(String,String)=sqlx::query_as("SELECT id,actual_cost FROM message_calls WHERE group_text_quote IS NOT NULL AND state='metered'").fetch_one(&db).await.unwrap();
    assert_eq!(actual, "0.00135333");
    assert!(
        sqlx::query("UPDATE message_calls SET group_text_quote=NULL WHERE id=?")
            .bind(&id)
            .execute(&db)
            .await
            .is_err()
    );
    set_prices(
        json!([{"models":["gpt-5.3-codex"],"input_price":0,"output_price":0,"cache_read_price":0}]),
    )
    .await;
    sqlx::query("DROP TRIGGER stop_group_debit")
        .execute(&db)
        .await
        .unwrap();
    let restart = easyapi::Store::open(&path).await.unwrap();
    let (left, right) = tokio::join!(
        easyapi::recover_message_charges(&restart),
        easyapi::recover_message_charges(&restart)
    );
    left.unwrap();
    right.unwrap();
    assert_eq!(call(128000, "group-free").await.status(), 200);
    let (status, usage) = api(
        &app,
        "GET",
        &format!("usage/{id}"),
        None,
        user["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(usage["data"]["input_cost"].as_f64(), Some(0.00135333315));
    assert_eq!(usage["data"]["cache_read_cost"].as_f64(), Some(0.0));
    let totals:(i64,i64,String)=sqlx::query_as("SELECT (SELECT count(*) FROM wallet_usage_debits),(SELECT count(*) FROM native_usage_history WHERE coalesce(group_text_quote,responses_catalog_quote) IS NOT NULL),recharge_balance FROM wallet_balances WHERE user_id='b'").fetch_one(&db).await.unwrap();
    // The free group quote is frozen too, but must not debit the wallet.
    assert_eq!(totals, (2, 3, "6.25294667".into()));
    let free:i64=sqlx::query_scalar("SELECT count(*) FROM native_usage_history WHERE group_text_quote IS NOT NULL AND CAST(actual_cost AS NUMERIC)=0").fetch_one(&db).await.unwrap();
    assert_eq!(free, 1);
    set_prices(
        json!([{"models":["published"],"billing_mode":"per_request","per_request_price":1}]),
    )
    .await;
    assert_eq!(call(128000, "catalog-fallback").await.status(), 200);
    let fallback: String =
        sqlx::query_scalar("SELECT recharge_balance FROM wallet_balances WHERE user_id='b'")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(fallback, "2.50724667");
    set_prices(
        json!([{"models":["GPT-5.3-*"],"billing_mode":"per_request","per_request_price":0.02,
        "intervals":[{"min_tokens":271999,"max_tokens":272000,"per_request_price":0.25}],
        "reasoning_effort_multipliers":{"max":7,"xhigh":1.5}}]),
    )
    .await;
    sqlx::query("CREATE TRIGGER delay_request_charge BEFORE INSERT ON wallet_usage_debits BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    assert_eq!(call(128000, "effort-per-request").await.status(), 500);
    let (receipt,charge,requested,effective):(String,String,String,String) = sqlx::query_as("SELECT id,actual_cost,requested_reasoning_effort,reasoning_effort FROM message_calls WHERE state='metered'").fetch_one(&db).await.unwrap();
    assert_eq!(
        (charge.as_str(), requested.as_str(), effective.as_str()),
        ("0.37500000", "max", "xhigh")
    );
    set_prices(json!([{"models":["gpt-5.3-codex"],"billing_mode":"per_request","per_request_price":0.02,"reasoning_effort_multipliers":{"xhigh":2}}])).await;
    sqlx::query("DROP TRIGGER delay_request_charge")
        .execute(&db)
        .await
        .unwrap();
    let restart = easyapi::Store::open(&path).await.unwrap();
    let (left, right) = tokio::join!(
        easyapi::recover_message_charges(&restart),
        easyapi::recover_message_charges(&restart)
    );
    left.unwrap();
    right.unwrap();
    assert_eq!(
        call(128000, "replacement-request-price").await.status(),
        200
    );
    for (endpoint, actor) in [("usage", &user), ("admin/usage", &admin)] {
        let (s, rows) = api(
            &app,
            "GET",
            &format!("{endpoint}?billing_mode=per_request"),
            None,
            actor["access_token"].as_str(),
        )
        .await;
        assert_eq!(s, 200);
        let rows = rows["data"]["items"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        let item = rows.iter().find(|r| r["id"] == receipt).unwrap();
        assert_eq!(item["billing_mode"], "per_request");
        assert_eq!(item["total_cost"].as_f64(), Some(0.375));
        assert_eq!(item["input_cost"].as_f64(), Some(0.0));
        assert_eq!(item["reasoning_effort"], "xhigh");
        assert_eq!(item["requested_reasoning_effort"], "max");
    }
    let balance: String =
        sqlx::query_scalar("SELECT recharge_balance FROM wallet_balances WHERE user_id='b'")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(balance, "2.09224667");
    set_prices(json!([{"models":["GPT-5.3-*"],"billing_mode":"image","per_request_price":1}]))
        .await;
    let before = hits.load(Ordering::SeqCst);
    assert_eq!(call(128000, "unsupported-mode").await.status(), 503);
    assert_eq!(hits.load(Ordering::SeqCst), before);
    let jwt = admin["access_token"].as_str();
    let (s,ch)=api(&app,"POST","admin/channels",Some(json!({"name":"catalog contract","group_ids":[group],
        "model_pricing":[{"platform":"openai","models":["GPT-5.3-*"],"billing_mode":"per_request","per_request_price":0.1250000001}]})),jwt).await;
    assert_eq!(s, 200, "{ch}");
    let channel = ch["data"]["id"].as_str().unwrap();
    let channel_path = format!("admin/channels/{channel}");
    set_prices(
        json!([{"models":["gpt-5.3-codex"],"billing_mode":"per_request","per_request_price":0.04}]),
    )
    .await;
    assert_eq!(call(128000, "group-over-channel").await.status(), 200);
    set_prices(json!([])).await;
    sqlx::query("CREATE TRIGGER delay_channel_charge BEFORE INSERT ON wallet_usage_debits BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    assert_eq!(call(128000, "channel-before-edit").await.status(), 500);
    let (s, _) = api(
        &app,
        "PUT",
        &channel_path,
        Some(json!({"apply_pricing_to_account_stats":true})),
        jwt,
    )
    .await;
    assert_eq!(s, 200);
    sqlx::query("DROP TRIGGER delay_channel_charge")
        .execute(&db)
        .await
        .unwrap();
    easyapi::recover_message_charges(&easyapi::Store::open(&path).await.unwrap())
        .await
        .unwrap();
    assert_eq!(call(128000, "channel-after-edit").await.status(), 200);
    let rows:Vec<(String,String,String)>=sqlx::query_as("SELECT id,actual_cost,account_stats_cost FROM native_usage_history WHERE channel_id=? ORDER BY created_us,id").bind(channel).fetch_all(&db).await.unwrap();
    assert_eq!(rows.len(), 3);
    for ((id, cost, stats), (wallet, account)) in rows.iter().zip([
        ("0.04000000", "3.7457"),
        ("0.12500000", "3.7457"),
        ("0.12500000", "0.1250000001"),
    ]) {
        assert_eq!(cost, wallet);
        assert_eq!(stats, account);
        let (s, v) = api(
            &app,
            "GET",
            &format!("usage/{id}"),
            None,
            user["access_token"].as_str(),
        )
        .await;
        assert_eq!(s, 200);
        assert_eq!(
            v["data"]["account_billed_points"].as_f64(),
            account.parse::<f64>().ok()
        );
    }
    let (_, usage) = api(&app, "GET", "admin/usage", None, jwt).await;
    let item = usage["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["id"] == rows[2].0)
        .unwrap();
    assert_eq!(item["channel_id"], channel);
    assert_eq!(item["account_stats_cost"].as_f64(), Some(0.1250000001));
    sqlx::query("UPDATE wallet_balances SET recharge_balance='10.00000000' WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    let group_path = format!("admin/groups/{group}");
    let group_interval = async |enabled| {
        let (s, v) = api(
            &app,
            "PUT",
            &group_path,
            Some(json!({"long_context_pricing_enabled":enabled})),
            jwt,
        )
        .await;
        assert_eq!(s, 200, "{v}");
    };
    group_interval(true).await;
    let (s,v)=api(&app,"PUT",&channel_path,Some(json!({"model_pricing":[{
        "platform":"openai","models":["gpt-5.3-codex"],"billing_mode":"token",
        "intervals":[{"min_tokens":271999,"input_price":0.000001},{"min_tokens":0,"max_tokens":271999,"input_price":0.0000001}]
    }]})),jwt).await;
    assert_eq!(s, 200, "{v}");
    sqlx::query("CREATE TRIGGER delay_interval BEFORE INSERT ON wallet_usage_debits BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    assert_eq!(call(128000, "actual-context-tier").await.status(), 500);
    let id: String = sqlx::query_scalar("SELECT id FROM message_calls WHERE state='metered'")
        .fetch_one(&db)
        .await
        .unwrap();
    group_interval(false).await;
    sqlx::query("DROP TRIGGER delay_interval")
        .execute(&db)
        .await
        .unwrap();
    easyapi::recover_message_charges(&easyapi::Store::open(&path).await.unwrap())
        .await
        .unwrap();
    let (_, prior) = api(
        &app,
        "GET",
        &format!("usage/{id}"),
        None,
        user["access_token"].as_str(),
    )
    .await;
    assert_eq!(prior["data"]["total_cost"].as_f64(), Some(0.27));
    assert_eq!(prior["data"]["account_billed_points"].as_f64(), Some(0.27));
    assert_eq!(prior["data"]["billing_mode"], "token");
    assert_eq!(prior["data"]["long_context_billing_applied"], false);
    assert_eq!(call(128000, "fixed-first-tier").await.status(), 200);
    let last:String=sqlx::query_scalar("SELECT actual_cost FROM native_usage_history WHERE channel_id=? ORDER BY created_us DESC LIMIT 1").bind(channel).fetch_one(&db).await.unwrap();
    assert_eq!(last, "0.02700000");
    let stats = json!({"group_ids":[group],"pricing":[{"platform":"openai","models":["gpt-5.3-codex"],
        "input_price":0.00001,"reasoning_effort_multipliers":{"xhigh":2},
        "intervals":[{"min_tokens":371999,"max_tokens":372000,"output_price":0.000002}]}]});
    assert_eq!(
        api(
            &app,
            "PUT",
            &channel_path,
            Some(json!({"account_stats_pricing_rules":[stats]})),
            jwt
        )
        .await
        .0,
        200
    );
    sqlx::query("CREATE TRIGGER delay_stats BEFORE INSERT ON wallet_usage_debits BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    assert_eq!(call(128000, "account-rule").await.status(), 500);
    let id: String = sqlx::query_scalar("SELECT id FROM message_calls WHERE state='metered'")
        .fetch_one(&db)
        .await
        .unwrap();
    // The first matching zero-priced rule falls back to the admitted source, skipping later rules.
    let zero = json!({"group_ids":[group],"pricing":[{"models":["GPT-*"],"output_price":0}]});
    assert_eq!(api(&app,"PUT",&channel_path,Some(json!({"account_stats_pricing_rules":[zero,stats],"apply_pricing_to_account_stats":false})),jwt).await.0,200);
    sqlx::query("DROP TRIGGER delay_stats")
        .execute(&db)
        .await
        .unwrap();
    easyapi::recover_message_charges(&easyapi::Store::open(&path).await.unwrap())
        .await
        .unwrap();
    let row: (String, String) = sqlx::query_as(
        "SELECT actual_cost,account_stats_cost FROM native_usage_history WHERE id=?",
    )
    .bind(id)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(row, ("0.02700000".into(), "0.4".into()));
    assert_eq!(call(128000, "zero-account-rule").await.status(), 200);
    let raw:String=sqlx::query_scalar("SELECT account_stats_cost FROM native_usage_history WHERE channel_id=? ORDER BY created_us DESC LIMIT 1").bind(channel).fetch_one(&db).await.unwrap();
    assert_eq!(raw, "3.7457");
    let before = hits.load(Ordering::SeqCst);
    let count_receipts = async || {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM message_calls")
            .fetch_one(&db)
            .await
            .unwrap()
    };
    let receipts = count_receipts().await;
    assert_eq!(
        api(
            &app,
            "PUT",
            &channel_path,
            Some(json!({"restrict_models":true})),
            jwt
        )
        .await
        .0,
        200
    );
    // The account forwards "published" to a priced model. The channel checks the scheduler input.
    let denied = call(128000, "outside-channel").await;
    assert_eq!(denied.status(), 503);
    let error: Value =
        serde_json::from_slice(&to_bytes(denied.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(error["error"]["message"], "Service temporarily unavailable");
    assert_eq!(hits.load(Ordering::SeqCst), before);
    assert_eq!(count_receipts().await, receipts);
    let allowed = json!([{"platform":"openai","models":["Pub*"]},
        {"platform":"openai","models":["gpt-5.3-codex"],"billing_mode":"per_request","per_request_price":0.027}]);
    assert_eq!(
        api(
            &app,
            "PUT",
            &channel_path,
            Some(json!({"model_pricing":allowed})),
            jwt
        )
        .await
        .0,
        200
    );
    assert_eq!(call(128000, "outside-channel").await.status(), 200);
    assert_eq!(hits.load(Ordering::SeqCst), before + 1);
    let (s,v)=api(&app,"PUT",&channel_path,Some(json!({"model_mapping":{"openai":{"PUB*":"gpt-4.1-mini","unlisted":"gpt-4.1-mini"}},"model_pricing":[
        {"platform":"openai","models":["gpt-4.1-mini"],"billing_mode":"per_request","per_request_price":0.031},
        {"platform":"openai","models":["gpt-5.3-codex"],"billing_mode":"per_request","per_request_price":0.027}
    ]})),jwt).await;
    assert_eq!(s, 200, "{v}");
    let unsupported = Request::post("/v1/responses")
        .header("x-api-key", key["data"]["key"].as_str().unwrap())
        .body(Body::from(
            json!({"model":"unlisted","input":"text","max_output_tokens":1}).to_string(),
        ))
        .unwrap();
    let denied = app.clone().oneshot(unsupported).await.unwrap();
    assert_eq!(denied.status(), 404);
    let error: Value =
        serde_json::from_slice(&to_bytes(denied.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(error["error"]["type"], "model_not_found");
    assert_eq!(
        api(
            &app,
            "PUT",
            &channel_path,
            Some(json!({"billing_model_source":"requested"})),
            jwt
        )
        .await
        .0,
        200
    );
    assert_eq!(call(128000, "requested-restricted").await.status(), 503);
    assert_eq!(
        api(
            &app,
            "PUT",
            &channel_path,
            Some(json!({"restrict_models":false})),
            jwt
        )
        .await
        .0,
        200
    );
    assert_eq!(call(128000, "requested-fallback").await.status(), 200);
    let fallback:String=sqlx::query_scalar("SELECT actual_cost FROM native_usage_history WHERE channel_mapped_model='gpt-4.1-mini' ORDER BY created_us DESC LIMIT 1").fetch_one(&db).await.unwrap();
    assert_eq!(fallback, "0.02700000");
    set_prices(json!([{"models":["published"],"output_price":0.000001}])).await;
    assert_eq!(call(128000, "requested-flat-alias").await.status(), 200);
    let alias_cost: String = sqlx::query_scalar("SELECT actual_cost FROM native_usage_history WHERE requested_model='published' ORDER BY created_us DESC LIMIT 1").fetch_one(&db).await.unwrap();
    assert_eq!(alias_cost, "0.10000000");
    set_prices(json!([])).await;

    assert_eq!(
        api(
            &app,
            "PUT",
            &channel_path,
            Some(json!({"billing_model_source":"channel_mapped"})),
            jwt
        )
        .await
        .0,
        200
    );
    sqlx::query("CREATE TRIGGER delay_mapped_charge BEFORE INSERT ON wallet_usage_debits BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    assert_eq!(call(128000, "channel-model").await.status(), 500);
    let forwarding_prices = json!({
        "billing_model_source":"requested", "restrict_models":false,
        "model_mapping":{"openai":{"published":"vendor-alias"}},
        "model_pricing":[
            {"platform":"openai","models":["published"],"billing_mode":"per_request","per_request_price":0.199},
            {"platform":"openai","models":["gpt-5.3-codex"],"billing_mode":"per_request","per_request_price":0.027}
        ]
    });
    assert_eq!(
        api(&app, "PUT", &channel_path, Some(forwarding_prices), jwt)
            .await
            .0,
        200
    );
    sqlx::query("DROP TRIGGER delay_mapped_charge")
        .execute(&db)
        .await
        .unwrap();
    easyapi::recover_message_charges(&easyapi::Store::open(&path).await.unwrap())
        .await
        .unwrap();
    let row:(String,String,String,String)=sqlx::query_as("SELECT id,channel_mapped_model,billing_model,actual_cost FROM native_usage_history WHERE channel_mapped_model IS NOT NULL ORDER BY created_us DESC LIMIT 1").fetch_one(&db).await.unwrap();
    assert_eq!(
        (&row.1[..], &row.2[..], &row.3[..]),
        ("gpt-4.1-mini", "gpt-4.1-mini", "0.03100000")
    );
    let (_, v) = api(&app, "GET", "admin/usage", None, jwt).await;
    let item = v["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["id"] == row.0)
        .unwrap();
    assert_eq!(
        item["model_mapping_chain"],
        "published→gpt-4.1-mini→gpt-5.3-codex"
    );
    assert_eq!(
        call(128000, "account-forward-after-channel").await.status(),
        200
    );
    let actual: String = sqlx::query_scalar(
        "SELECT actual_cost FROM native_usage_history WHERE channel_mapped_model='vendor-alias'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(actual, "0.02700000");
    let integrity = format!(
        "admin/accounts/{}/anti-degrade/integrity",
        account["data"]["id"].as_str().unwrap()
    );
    let set_mode = async |mode: &str| {
        let (s, v) = api(&app, "PUT", &integrity, Some(json!({"mode":mode})), jwt).await;
        assert_eq!(s, 200, "{v}");
    };
    let expect_rejection = async |max, tag: &str| {
        let response = call(max, tag).await;
        assert_eq!(response.status(), 400);
        let body: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
        assert_eq!(
            body["error"],
            json!({"type":"invalid_request_error","message":"Account protection rejected the request"})
        );
    };
    set_mode("enforce").await;
    let before = hits.load(Ordering::SeqCst);
    let receipts = count_receipts().await;
    expect_rejection(128000, "lossy-account-map").await;
    assert_eq!(hits.load(Ordering::SeqCst), before);
    assert_eq!(count_receipts().await, receipts);

    let (s, v) = api(
        &app,
        "PUT",
        &channel_path,
        Some(json!({"model_mapping":{"openai":{"published":"gpt-5.3-codex"}}})),
        jwt,
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(
        call(128000, "staged-policy").await.status(),
        200
    );
    let before = hits.load(Ordering::SeqCst);
    let receipts = count_receipts().await;
    expect_rejection(127999, "repair-budget").await;
    assert_eq!(hits.load(Ordering::SeqCst), before + 1);
    assert_eq!(count_receipts().await, receipts);
    set_mode("observe").await;
    let ok = call(127999, "repair-budget").await;
    assert_eq!(ok.status(), 200);
    assert_eq!(hits.load(Ordering::SeqCst), before + 3);
    let id = ok.headers()["x-client-request-id"].to_str().unwrap();
    let debits: i64 = sqlx::query_scalar("SELECT count(*) FROM wallet_usage_debits d JOIN message_calls m ON m.key_id=d.key_id AND m.request_tag=d.request_tag WHERE m.id=?")
        .bind(id).fetch_one(&db).await.unwrap();
    assert_eq!(debits, 1);
    assert_eq!(call(127999, "repair-budget").await.status(), 409);
    server.abort();
}

#[tokio::test]
async fn responses_long_context_recovers_admitted_group_price_and_usage_breakdown() {
    let Some(cache) = private_price_cache() else {
        return;
    };
    let (dir, _, db) = native_fixture().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let upstream = |axum::Json(wire): axum::Json<Value>| async move {
        assert_eq!(wire["model"], "gpt-6-luna");
        let mut details = json!({"cached_tokens":2001});
        if wire["input"] == "mixed-write" {
            details["cache_write_tokens"] = json!(2399);
            details["cache_write_tokens_details"] =
                json!({"ttl_30m_tokens":9,"ttl_12h_tokens":2390});
        }
        axum::Json(
            json!({"id":"resp_long","object":"response","status":"completed","model":"gpt-6-luna","output":[],
            "usage":{"input_tokens":272001,"output_tokens":100,"input_tokens_details":details}}),
        )
    };
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new().route("/v1/responses", axum::routing::post(upstream)),
        )
        .await
        .unwrap();
    });
    let path = dir.path().join("app.sqlite");
    let configured = easyapi::Store::open(&path)
        .await
        .unwrap()
        .with_legacy_gemini_config()
        .unwrap();
    configured.initialize_model_prices().await;
    let app = easyapi::router_with_transports(
        configured.clone(),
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
    sqlx::query("UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE groups SET platform='openai',config=json_set(config,'$.long_context_pricing_enabled',json('true')) WHERE id=?").bind(group).execute(&db).await.unwrap();
    let (status,_)=api(&app,"POST","admin/accounts",Some(json!({"name":"long","type":"apikey","platform":"openai","group_ids":[group],
        "extra":{"openai_long_context_billing_enabled":true},"credentials":{"base_url":origin,"api_key":"synthetic-long-context"}})),admin["access_token"].as_str()).await;
    assert_eq!(status, 200);
    let (status, key) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"long","group_id":group})),
        user["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200);
    let call = async |tag: &str| {
        let req = Request::post("/v1/responses")
            .header("x-api-key", key["data"]["key"].as_str().unwrap())
            .header("idempotency-key", tag)
            .body(Body::from(
                json!({"model":"gpt-6-luna","input":tag,"max_output_tokens":100}).to_string(),
            ))
            .unwrap();
        app.clone().oneshot(req).await.unwrap().status()
    };
    sqlx::query("CREATE TRIGGER delay_long_debit BEFORE INSERT ON wallet_usage_debits BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    assert_eq!(call("long-context").await, 500);
    sqlx::query("UPDATE groups SET config=json_set(config,'$.long_context_pricing_enabled',json('false')) WHERE id=?").bind(group).execute(&db).await.unwrap();
    sqlx::query("DROP TRIGGER delay_long_debit")
        .execute(&db)
        .await
        .unwrap();
    let reopened = easyapi::Store::open(&path).await.unwrap();
    easyapi::recover_message_charges(&reopened).await.unwrap();
    assert_eq!(call("standard-context").await, 200);
    for (version, expected, applied) in [
        ("gpt-6-luna-long-v1", "0.05411502", true),
        ("gpt-6-luna-v1", "0.02707001", false),
    ] {
        let (id, actual): (String, String) =
            sqlx::query_as("SELECT id,actual_cost FROM native_usage_history WHERE price_version=?")
                .bind(version)
                .fetch_one(&db)
                .await
                .unwrap();
        assert_eq!(actual, expected);
        let (status, record) = api(
            &app,
            "GET",
            &format!("usage/{id}"),
            None,
            user["access_token"].as_str(),
        )
        .await;
        assert_eq!(status, 200);
        let dto = &record["data"];
        assert_eq!(dto["long_context_billing_applied"], applied);
        assert_eq!(dto["input_tokens"], 270000);
        assert_eq!(dto["cache_read_tokens"], 2001);
        assert_eq!(
            dto["output_cost"].as_f64(),
            Some(if applied { 0.000075 } else { 0.00005 })
        );
    }
    sqlx::query("UPDATE groups SET config=json_set(config,'$.long_context_pricing_enabled',json('true')) WHERE id=?").bind(group).execute(&db).await.unwrap();
    sqlx::query("CREATE TRIGGER delay_write_debit BEFORE INSERT ON wallet_usage_debits BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    assert_eq!(call("mixed-write").await, 500);
    std::fs::write(
        cache.join("override.json"),
        serde_json::to_vec(&json!({
            "gpt-6-luna":{"input_cost_per_token":0,"cache_read_input_token_cost":0,
            "output_cost_per_token":0.00001,"long_context_input_token_threshold":500000}
        }))
        .unwrap(),
    )
    .unwrap();
    configured.initialize_model_prices().await;
    sqlx::query("DROP TRIGGER delay_write_debit")
        .execute(&db)
        .await
        .unwrap();
    let (first, second) = tokio::join!(
        easyapi::recover_message_charges(&reopened),
        easyapi::recover_message_charges(&reopened)
    );
    first.unwrap();
    second.unwrap();
    let (id,cost,uncached,read,write):(String,String,i64,i64,i64)=sqlx::query_as("SELECT id,actual_cost,input_tokens,cache_read,cache_create FROM native_usage_history WHERE responses_write>0").fetch_one(&db).await.unwrap();
    assert_eq!(
        (cost, uncached, read, write),
        ("0.05483247".into(), 267601, 2001, 2399)
    );
    for (path, actor) in [("usage", &user), ("admin/usage", &admin)] {
        let (s, list) = api(&app, "GET", path, None, actor["access_token"].as_str()).await;
        assert_eq!(s, 200);
        let row = list["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == id)
            .unwrap();
        assert_eq!(row["cache_creation_tokens"], 2399);
        assert_eq!(row["cache_creation_30m_tokens"], 9);
        assert_eq!(row["cache_creation_12h_tokens"], 2390);
        assert_eq!(row["cache_creation_cost"].as_f64(), Some(0.00119725));
    }
    let (debits,balance):(i64,String)=sqlx::query_as("SELECT (SELECT count(*) FROM wallet_usage_debits),recharge_balance FROM wallet_balances WHERE user_id='b'").fetch_one(&db).await.unwrap();
    assert_eq!((debits, balance), (3, "0.86398250".into()));
    assert_eq!(call("updated").await, 200);
    let new_charge:String=sqlx::query_scalar("SELECT actual_cost FROM native_usage_history WHERE responses_catalog_quote IS NOT NULL ORDER BY created_us DESC LIMIT 1").fetch_one(&db).await.unwrap();
    assert_eq!(new_charge, "0.00100000");
    server.abort();
}

#[tokio::test]
async fn native_openai_passthrough_tools_follow_the_account_switch_and_round_trip_ids() {
    const IMAGE: &str = "data:image/png;base64,YQ==";
    fn image_details() -> Value {
        json!({"cached_tokens":3,"image_tokens":4,"cached_tokens_details":{"image_tokens":1}})
    }
    async fn vision_chat(axum::Json(body): axum::Json<Value>) -> axum::Json<Value> {
        assert_eq!(
            body["messages"][1]["content"],
            json!([
            {"type":"text","text":"describe"}, {"type":"image_url","image_url":{"url":IMAGE}},
            {"type":"text","text":"briefly"}])
        );
        axum::Json(
            json!({"id":"chatcmpl-vision","object":"chat.completion","created":123,"model":body["model"],
            "choices":[{"index":0,"message":{"role":"assistant","content":"description"},"finish_reason":"stop"}],
            "usage":{"prompt_tokens":10,"completion_tokens":2,"total_tokens":12,"prompt_tokens_details":image_details()}}),
        )
    }
    async fn provider(
        headers: axum::http::HeaderMap,
        axum::Json(req): axum::Json<Value>,
    ) -> axum::response::Response {
        let mode = req["instructions"]
            .as_str()
            .or_else(|| req["input"][0]["content"].as_str())
            .unwrap();
        if mode.starts_with("vision-") {
            if mode == "vision-bridge" {
                assert_eq!(
                    req["input"][1]["content"][1],
                    json!({"type":"input_image","image_url":IMAGE})
                );
            } else {
                assert_eq!(req["input"][0]["content"][1]["image_url"], IMAGE);
                assert_eq!(req["input"][1]["file_id"], "file-synthetic");
            }
            let reply = json!({"object":"response","id":"resp_vision","status":"completed","model":req["model"],
                "output":[{"id":"msg_vision","type":"message","role":"assistant","status":"completed",
                    "content":[{"type":"output_text","text":"description","annotations":[]}]}],
                "usage":{"input_tokens":10,"output_tokens":2,"input_tokens_details":image_details()}});
            if req["stream"] == true {
                let terminal = json!({"type":"response.completed","response":reply});
                return (
                    [("content-type", "text/event-stream")],
                    format!("data: {terminal}\n\ndata: [DONE]\n\n"),
                )
                    .into_response();
            }
            return axum::Json(reply).into_response();
        }
        if mode.starts_with("mixed-") {
            assert_eq!(req["tools"][0]["type"], "image_generation");
            let item = json!({"type":"image_generation_call","id":"ig_first","result":"YQ==","size":"1024x1024"});
            let mut reply = json!({"object":"response","id":"resp_mixed","model":req["model"],
                "status":"completed","output":[],"usage":{"input_tokens":6,"output_tokens":1}});
            if mode == "mixed-text" {
                return axum::Json(reply).into_response();
            }
            reply["output"] = json!([item, {"type":"image_generation_call","call_id":"ig_second","result":"Yg==","size":"2048x1024"}]);
            reply["tool_usage"] = json!({"image_gen":{"output_tokens_details":{"image_tokens":1}}});
            if mode == "mixed-json" || mode == "mixed-token" {
                return axum::Json(reply).into_response();
            }
            let done = json!({"type":"response.output_item.done","output_index":0,"item":item});
            let terminal = json!({"type":"response.completed","response":reply});
            return (
                [("content-type", "text/event-stream")],
                format!("data: {done}\n\ndata: {terminal}\n\ndata: [DONE]\n\n"),
            )
                .into_response();
        }
        if mode == "lite" {
            assert_eq!(headers["x-openai-internal-codex-responses-lite"], "true");
            assert_eq!(req["reasoning"]["context"], "all_turns");
            assert_eq!(req["parallel_tool_calls"], false);
            assert!(req.get("tools").is_none());
            assert_eq!(req["input"][1]["tools"].as_array().unwrap().len(), 1);
            let schema = &req["input"][1]["tools"][0]["tools"][0]["parameters"];
            assert_eq!(schema["type"], "object");
            assert_eq!(schema["oneOf"][0], json!({"type":"object"}));
            assert_eq!(
                schema["patternProperties"],
                json!({"^[a-z]+$":{"type":"string"}})
            );
            assert_eq!(schema["additionalProperties"], true);
            assert_eq!(
                schema["default"],
                json!({"required":null,"pattern":"(?=example)"})
            );
            assert_eq!(req["input"][1]["id"], "at_123456781234abcdABCD123456789012");
            assert_eq!(req["input"][1]["id"], req["input"][2]["id"]);
            return axum::Json(json!({"id":"resp_lite","object":"response","model":req["model"],"status":"completed","output":[],"usage":{"input_tokens":6,"output_tokens":1}})).into_response();
        }
        if matches!(mode, "disabled" | "namespace") {
            assert_eq!(
                req["tools"][0]["type"],
                if mode == "namespace" {
                    "namespace"
                } else {
                    "custom"
                }
            );
        } else {
            assert_eq!(req["tools"][0]["type"], "function");
            assert_eq!(req["tools"][0]["parameters"]["required"], json!(["input"]));
            assert!(req["tools"][0].get("format").is_none());
            assert_eq!(req["tools"][0]["strict"], false);
            assert_eq!(req["tools"][1]["name"], "tool_search");
            assert_eq!(req["tools"][2]["name"], "files__read");
            assert_eq!(req["tools"][2]["x-note"], "fixture");
            assert_eq!(req["tools"][3]["name"], "forecast");
            assert_eq!(
                req["tool_choice"],
                json!({"type":"function","name":"write"})
            );
            assert_eq!(req["input"][0]["id"], "fc_find");
            assert_eq!(req["input"][0]["call_id"], "find1");
            assert_eq!(req["input"][0]["arguments"], r#"{"query":"weather"}"#);
            assert!(req["input"][0].get("execution").is_none());
            assert!(req["input"][1].get("id").is_none());
            assert_eq!(req["input"][1]["type"], "function_call_output");
            assert_eq!(req["input"][2]["id"], "fc_write");
            assert!(req["input"][2].get("input").is_none());
            assert_eq!(req["input"][3]["output"], r#"{"saved":true}"#);
        }
        let r = json!({"id":"resp_tools","object":"response","model":req["model"],"status":"completed","created_at":123,
         "output":[{"type":"function_call","id":"fc_write","name":"write","call_id":"w1","arguments":r#"{"input":"note"}"#,"x-note":1},
                   {"type":"function_call","id":"fc_find","name":"tool_search","call_id":"s1","arguments":r#"{"query":"files"}"#},
                   {"type":"function_call","id":"fc_read","name":"files__read","arguments":"{}"}],
         "usage":{"input_tokens":6,"output_tokens":1}});
        if matches!(mode, "stream" | "interrupted") {
            let mut frames = vec![
                json!({"type":"response.created","response":{"id":"resp_tools","model":req["model"]}}),
            ];
            for (idx, item) in r["output"].as_array().unwrap().iter().enumerate() {
                let mut added = item.clone();
                added["arguments"] = "".into();
                frames.push(
                    json!({"type":"response.output_item.added","output_index":idx,"item":added}),
                );
            }
            for (idx, item) in r["output"].as_array().unwrap().iter().enumerate().rev() {
                for (kind, field) in [
                    ("response.function_call_arguments.delta", "delta"),
                    ("response.function_call_arguments.done", "arguments"),
                ] {
                    frames.push(json!({"type":kind,"item_id":item["id"],"output_index":idx,"name":item["name"],field:item["arguments"]}));
                }
                let mut done = item.clone();
                done.as_object_mut().unwrap().remove("arguments");
                frames.push(
                    json!({"type":"response.output_item.done","output_index":idx,"item":done}),
                );
            }
            if mode == "stream" {
                frames.push(json!({"type":"response.completed","response":r}));
            }
            let mut wire = String::new();
            for (i, mut e) in frames.into_iter().enumerate() {
                e["sequence_number"] = (10 + i).into();
                let name = e["type"].as_str().unwrap();
                wire.push_str(&format!("event: {name}\ndata: {e}\n\n"));
            }
            ([("content-type", "text/event-stream")], wire).into_response()
        } else if mode == "buffered" {
            (
                [("content-type", "text/event-stream")],
                format!(
                    "data: {}\n\n",
                    json!({"type":"response.completed","response":r})
                ),
            )
                .into_response()
        } else {
            ([("etag", "synthetic-tag")], axum::Json(r)).into_response()
        }
    }
    let (dir, _, db) = native_fixture().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let mock = Router::new()
        .route("/v1/chat/completions", axum::routing::post(vision_chat))
        .route("/chat/completions", axum::routing::post(vision_chat))
        .route("/responses", axum::routing::post(provider))
        .route("/v1/responses", axum::routing::post(provider));
    let server = tokio::spawn(async move { axum::serve(listener, mock).await.unwrap() });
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
    let user = login(&app, "b").await;
    let group = "00000000-0000-7000-8000-000000000001";
    sqlx::raw_sql("UPDATE groups SET platform='openai'; UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='b'").execute(&db).await.unwrap();
    let (status,acct)=api(&app,"POST","admin/accounts",Some(json!({"name":"tools","platform":"openai","type":"apikey","group_ids":[group],"credentials":{"api_key":"synthetic-responses","base_url":origin},"extra":{"openai_passthrough":true,"openai_responses_mode":"force_responses","openai_image_size_tiers":["1K"]}})),admin["access_token"].as_str()).await;
    assert_eq!(status, 200);
    assert_eq!(acct["data"]["extra"]["openai_passthrough"], true);
    let (_, key) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"tools","group_id":group})),
        user["access_token"].as_str(),
    )
    .await;
    let saved_config: String = sqlx::query_scalar("SELECT config FROM groups WHERE id=?")
        .bind(group)
        .fetch_one(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE groups SET config=json_set(config,'$.allow_image_generation',json('true'),'$.image_count_billing',json('true'),'$.image_price_2k',0.01) WHERE id=?")
        .bind(group).execute(&db).await.unwrap();
    let unsupported_size = app
        .clone()
        .oneshot(
            Request::post("/v1/responses")
                .header("x-api-key", key["data"]["key"].as_str().unwrap())
                .body(Body::from(
                    json!({"model":"gpt-4.1-mini","input":"fixture","max_output_tokens":4,
            "tools":[{"type":"image_generation"}],"size":"3840x2160"})
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unsupported_size.status(), 400);
    let error: Value =
        serde_json::from_slice(&to_bytes(unsupported_size.into_body(), 4096).await.unwrap())
            .unwrap();
    assert!(
        error["error"]["message"]
            .as_str()
            .unwrap()
            .contains("4K tier")
    );
    let saved_admin: String = sqlx::query_scalar("SELECT admin_config FROM groups WHERE id=?")
        .bind(group)
        .fetch_one(&db)
        .await
        .unwrap();
    for mode in ["mixed-text", "mixed-json", "mixed-stream", "mixed-token"] {
        if mode == "mixed-token" {
            let rule = json!([{"platform":"openai","models":["gpt-image-2"],"billing_mode":"token","input_price":0.001,"output_price":0.007,"image_output_price":0.006}]);
            sqlx::query("UPDATE groups SET admin_config=json_set(admin_config,'$.model_pricing',json(?)) WHERE id=?")
                .bind(rule.to_string()).bind(group).execute(&db).await.unwrap();
        }
        let submit = || {
            app.clone().oneshot(Request::post("/v1/responses")
            .header("x-api-key",key["data"]["key"].as_str().unwrap())
            .header("idempotency-key",mode)
            .body(Body::from(json!({"model":"gpt-4.1-mini","instructions":mode,"stream":mode=="mixed-stream",
                "input":"fixture","max_output_tokens":4,"tools":[{"type":"image_generation","size":"1024x1024"}]}).to_string())).unwrap())
        };
        let response = submit().await.unwrap();
        assert_eq!(response.status(), 200);
        let id = response.headers()["x-client-request-id"]
            .to_str()
            .unwrap()
            .to_owned();
        let _ = to_bytes(response.into_body(), 65536).await.unwrap();
        assert_eq!(submit().await.unwrap().status(), 409);
        let (billing, base, count, generated, debits): (String,String,i64,i64,i64) = sqlx::query_as(
            "SELECT mode,base_cost,coalesce(json_extract(image_output,'$.count'),0),generated_image_tokens,
            (SELECT count(*) FROM wallet_usage_debits d WHERE d.key_id=m.key_id AND d.request_tag=m.request_tag)
            FROM native_usage_history m WHERE id=? AND endpoint='/v1/responses' AND upstream_endpoint=endpoint")
            .bind(id).fetch_one(&db).await.unwrap();
        if mode == "mixed-text" {
            assert_eq!(
                (billing.as_str(), base.as_str(), count, generated),
                ("token", "0.00000400", 0, 0)
            );
        } else if mode == "mixed-token" {
            assert_eq!(
                (billing.as_str(), base.as_str(), count, generated),
                ("token", "0.01200000", 2, 1)
            );
        } else {
            assert_eq!(
                (billing.as_str(), base.as_str(), count, generated),
                ("image", "0.02000000", 2, 1)
            );
        }
        assert_eq!(debits, 1);
    }
    let rule = json!([{"platform":"openai","models":["gpt-4.1-mini"],"billing_mode":"token",
        "input_price":0.000001,"image_input_price":0.000007,"output_price":0.000005,
        "cache_read_price":0.000002,"image_cache_read_price":0.000003}]);
    sqlx::query(
        "UPDATE groups SET config=json_set(config,'$.allow_image_generation',json('false')),
        admin_config=json_set(admin_config,'$.model_pricing',json(?)) WHERE id=?",
    )
    .bind(rule.to_string())
    .bind(group)
    .execute(&db)
    .await
    .unwrap();
    let path = format!("admin/accounts/{}", acct["data"]["id"].as_str().unwrap());
    for mode in [
        "vision-json",
        "vision-stream",
        "vision-bridge",
        "vision-chat",
        "vision-native-chat",
    ] {
        let chat_client = matches!(mode, "vision-bridge" | "vision-native-chat");
        let chat_upstream = matches!(mode, "vision-chat" | "vision-native-chat");
        let endpoint = if chat_client {
            "/v1/chat/completions"
        } else {
            "/v1/responses"
        };
        if mode == "vision-chat" {
            let extra = json!({"openai_responses_mode":"force_chat_completions","openai_passthrough":false});
            let (status, _) = api(
                &app,
                "PUT",
                &path,
                Some(json!({"extra":extra})),
                admin["access_token"].as_str(),
            )
            .await;
            assert_eq!(status, 200);
        }
        let body = if chat_client {
            json!({"model":"gpt-4.1-mini","max_tokens":4,"messages":[{"role":"system","content":mode},
                {"role":"user","content":[{"type":"text","text":"describe"},
                    {"type":"image_url","image_url":{"url":IMAGE}},{"type":"text","text":"briefly"}]}]})
        } else {
            let image = if chat_upstream {
                json!({"type":"image_url","image_url":{"url":IMAGE}})
            } else {
                json!({"type":"input_image","image_url":IMAGE})
            };
            let mut input = vec![
                json!({"role":"user","content":[{"type":"input_text","text":"describe"},
                image,{"type":"input_text","text":"briefly"}]}),
            ];
            if !chat_upstream {
                input.push(json!({"type":"input_image","file_id":"file-synthetic"}));
            }
            json!({"model":"gpt-4.1-mini","instructions":mode,"stream":mode=="vision-stream",
                "input":input,"max_output_tokens":4})
        };
        let submit = || {
            app.clone().oneshot(
                Request::post(endpoint)
                    .header("x-api-key", key["data"]["key"].as_str().unwrap())
                    .header("idempotency-key", mode)
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
        };
        let response = submit().await.unwrap();
        assert_eq!(response.status(), 200, "{mode}");
        let id = response.headers()["x-client-request-id"]
            .to_str()
            .unwrap()
            .to_owned();
        let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
        if mode == "vision-stream" {
            assert!(
                std::str::from_utf8(&bytes)
                    .unwrap()
                    .contains("response.completed")
            );
        } else {
            let reply: Value = serde_json::from_slice(&bytes).unwrap();
            if chat_client {
                assert_eq!(reply["choices"][0]["message"]["content"], "description");
            } else {
                assert_eq!(reply["output"][0]["content"][0]["text"], "description");
            }
        }
        assert_eq!(submit().await.unwrap().status(), 409);
        let row: (i64,i64,i64,i64,String,i64) = sqlx::query_as(
            "SELECT input_tokens,cached_input,effective_image_input,image_cached_tokens,base_cost,
               (SELECT count(*) FROM wallet_usage_debits d WHERE d.request_tag=m.request_tag AND d.key_id=m.key_id)
             FROM native_usage_history m WHERE id=? AND endpoint=? AND upstream_endpoint=?
               AND image_output IS NULL AND responses_image_quote IS NULL")
            .bind(id).bind(endpoint).bind(if chat_upstream {"/v1/chat/completions"} else {"/v1/responses"}).fetch_one(&db).await.unwrap();
        assert_eq!(row, (7, 3, 4, 1, "0.00004200".into(), 1), "{mode}");
    }
    assert_eq!(
        api(
            &app,
            "PUT",
            &path,
            Some(json!({"extra":acct["data"]["extra"]})),
            admin["access_token"].as_str()
        )
        .await
        .0,
        200
    );
    sqlx::query("UPDATE groups SET config=?,admin_config=? WHERE id=?")
        .bind(saved_config)
        .bind(saved_admin)
        .bind(group)
        .execute(&db)
        .await
        .unwrap();
    let ns = json!({"type":"namespace","name":"files","tools":[{"type":"function","name":"read","x-note":"fixture"}]});
    for conflict in [true, false] {
        let id = "at_12345678-1234-abcd-ABCD-123456789012";
        let mut lite_namespace = ns.clone();
        lite_namespace["tools"][0]["parameters"] = json!({"oneOf":[{"type":"object","required":null}],
            "patternProperties":{"(?=bad)":{"type":"integer"},"^[a-z]+$":{"type":"string"}},
            "additionalProperties":false,"default":{"required":null,"pattern":"(?=example)"}});
        let mut existing = lite_namespace.clone();
        // Input history may already include the normalized form of a declaration.
        existing["tools"][0]["parameters"]["type"] = "object".into();
        if conflict {
            existing["description"] = "different".into();
        }
        let body = json!({"instructions":"lite","model":"gpt-4.1-mini","tools":[lite_namespace],"parallel_tool_calls":true,"max_output_tokens":4,
            "input":[{"role":"user","content":"hello"},{"type":"additional_tools","id":id,"tools":[existing]},{"type":"item_reference","id":id}]});
        let response = app
            .clone()
            .oneshot(
                Request::post("/v1/responses")
                    .header("x-api-key", key["data"]["key"].as_str().unwrap())
                    .header("x-openai-internal-codex-responses-lite", "true")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), if conflict { 400 } else { 200 });
        let r: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 65536).await.unwrap()).unwrap();
        if conflict {
            assert!(
                r["error"]["message"]
                    .as_str()
                    .unwrap()
                    .contains("conflicts with migrated")
            );
        } else {
            assert_eq!(r["id"], "resp_lite");
        }
    }
    let custom = json!({"type":"custom","name":"write","format":{"type":"text"},"strict":false});
    for mode in [
        "json",
        "buffered",
        "stream",
        "interrupted",
        "namespace",
        "disabled",
    ] {
        let mut body = json!({"model":"gpt-4.1-mini","instructions":mode,"stream":false,"max_output_tokens":4,"tools":[custom,{"type":"tool_search"},ns],"tool_choice":{"type":"custom","name":"write"},"input":[
        {"type":"tool_search_call","id":"tsc_find","call_id":"find1","execution":"client","arguments":{"query":"weather"}},
        {"type":"tool_search_output","id":"result_id","call_id":"find1","tools":[{"type":"function","name":"forecast"}]},
        {"type":"custom_tool_call","id":"ctc_write","call_id":"w0","name":"write","input":"old"},
        {"type":"custom_tool_call_output","call_id":"w0","output":{"saved":true}}]});
        body["stream"] = matches!(mode, "stream" | "interrupted").into();
        if mode == "namespace" || mode == "disabled" {
            body["tools"] = if mode == "namespace" {
                json!([ns])
            } else {
                json!([custom])
            };
            body["input"] = "hello".into();
            body["tool_choice"] = "auto".into();
        }
        if mode == "disabled" {
            let (s, _) = api(
                &app,
                "PUT",
                &format!("admin/accounts/{}", acct["data"]["id"].as_str().unwrap()),
                Some(json!({"extra":{"openai_passthrough":false}})),
                admin["access_token"].as_str(),
            )
            .await;
            assert_eq!(s, 200);
        }
        let res = app
            .clone()
            .oneshot(
                Request::post(if mode == "buffered" {
                    "/responses"
                } else {
                    "/v1/responses"
                })
                .header("x-api-key", key["data"]["key"].as_str().unwrap())
                .body(Body::from(body.to_string()))
                .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), 200);
        let id = res.headers()["x-client-request-id"]
            .to_str()
            .unwrap()
            .to_owned();
        let bytes = to_bytes(res.into_body(), 65536).await.unwrap();
        let r: Value = if matches!(mode, "stream" | "interrupted") {
            let mut events = Vec::new();
            for frame in std::str::from_utf8(&bytes).unwrap().split("\n\n") {
                let Some(payload) = frame.lines().find_map(|l| l.strip_prefix("data: ")) else {
                    continue;
                };
                let e: Value = serde_json::from_str(payload).unwrap();
                assert_eq!(
                    frame.lines().find_map(|l| l.strip_prefix("event: ")),
                    e["type"].as_str()
                );
                assert_eq!(e["sequence_number"], 10 + events.len());
                if e["type"]
                    .as_str()
                    .unwrap()
                    .starts_with("response.function_call_arguments.")
                {
                    assert_eq!(e["name"], "read");
                }
                events.push(e);
            }
            let custom = events
                .iter()
                .find(|e| e["type"] == "response.custom_tool_call_input.done")
                .unwrap();
            assert_eq!(custom["item_id"], "ctc_write");
            assert_eq!(custom["call_id"], "w1");
            assert_eq!(custom["input"], "note");
            let search = events
                .iter()
                .find(|e| {
                    e["type"] == "response.output_item.done"
                        && e["item"]["type"] == "tool_search_call"
                })
                .unwrap();
            assert_eq!(search["item"]["arguments"], json!({"query":"files"}));
            let last = events.last().unwrap();
            if mode == "interrupted" {
                assert_eq!(last["type"], "response.failed");
                assert_eq!(last["response"]["id"], "resp_tools");
                let state: String =
                    sqlx::query_scalar("SELECT state FROM message_calls WHERE id=?")
                        .bind(&id)
                        .fetch_one(&db)
                        .await
                        .unwrap();
                assert_eq!(state, "sending");
                continue;
            }
            last["response"].clone()
        } else {
            serde_json::from_slice(&bytes).unwrap()
        };
        if matches!(mode, "json" | "buffered" | "stream") {
            assert_eq!(r["output"][0]["type"], "custom_tool_call");
            assert_eq!(r["output"][0]["input"], "note");
            assert_eq!(r["output"][0]["id"], "ctc_write");
            assert_eq!(r["output"][0]["call_id"], "w1");
            assert_eq!(r["output"][0]["x-note"], 1);
            assert_eq!(r["output"][1]["type"], "tool_search_call");
            assert_eq!(r["output"][1]["id"], "tsc_find");
            assert_eq!(r["output"][1]["arguments"], json!({"query":"files"}));
            assert_eq!(r["output"][2]["namespace"], "files");
            assert_eq!(r["output"][2]["name"], "read");
        } else {
            assert_eq!(r["output"][0]["type"], "function_call");
        }
        let settled:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM native_usage_history WHERE id=? AND endpoint='/v1/responses' AND upstream_endpoint=endpoint AND output_tokens=1)").bind(id).fetch_one(&db).await.unwrap();
        assert!(settled);
    }
    server.abort();
}

#[tokio::test]
async fn archived_grok_responses() {
    crate::archived_gateway::denied(
        "grok",
        "/v1/responses",
        json!({"model": "alias", "input": "test", "stream": true}),
    )
    .await;
}

#[tokio::test]
async fn archived_deepseek_responses() {
    crate::archived_gateway::denied(
        "deepseek",
        "/responses",
        json!({"model": "alias", "input": "test", "stream": false}),
    )
    .await;
}

#[tokio::test]
async fn archived_zhipu_responses() {
    crate::archived_gateway::denied(
        "zhipu",
        "/backend-api/codex/responses",
        json!({"model": "alias", "input": "test", "stream": false}),
    )
    .await;
}
