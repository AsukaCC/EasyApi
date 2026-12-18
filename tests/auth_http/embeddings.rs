use super::*;
use axum::{Json, http::HeaderMap, response::IntoResponse};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[tokio::test]
async fn embeddings_aliases_select_an_embedding_key_and_settle_the_reported_image_subset() {
    const MODEL: &str = "doubao-embedding-vision";
    let (dir, _, db) = native_fixture().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    let entered = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let hold = (entered.clone(), release.clone());
    let router = Router::new().route("/vendor/v4/embeddings", axum::routing::post(
        move |headers: HeaderMap, Json(request): Json<Value>| {
            let observed = observed.clone();
            let hold = hold.clone();
            async move {
                observed.fetch_add(1, Ordering::SeqCst);
                if matches!(request["input"].as_str(), Some("owner" | "hold-owner")) {
                    assert!(matches!(headers["authorization"].to_str().unwrap(),
                        "Bearer synthetic-vector-peer" | "Bearer synthetic-vector"));
                    if request["input"] == "hold-owner" {
                        hold.0.notify_one();
                        tokio::time::timeout(std::time::Duration::from_secs(10), hold.1.notified()).await.unwrap();
                    }
                    return Json(json!({"data":[{"embedding":[0.25,-0.5],"index":0}],
                        "usage":{"prompt_tokens":1000,"total_tokens":1000,"prompt_tokens_details":{"image_tokens":300}}})).into_response();
                }
                if headers["authorization"] == "Bearer synthetic-vector-retry" {
                    let status = if request["input"] == "missing" { 404 } else { 503 };
                    return (axum::http::StatusCode::from_u16(status).unwrap(),
                        Json(json!({"error":{"message": if status == 404 { "model not found" } else { "service unavailable" }}}))).into_response();
                }
                assert_eq!(headers["authorization"], "Bearer synthetic-vector");
                assert!(matches!(request["model"].as_str(), Some(MODEL | "private-vector-fixture")));
                if request["input"] == "reject" {
                    return (axum::http::StatusCode::UNPROCESSABLE_ENTITY, "vendor validation").into_response();
                }
                assert_eq!(request["input"], json!(["synthetic","batch"]));
                assert_eq!(request["dimensions"], 2);
                Json(json!({"data":[{"embedding":[0.25,-0.5],"index":0}],"usage":{
                    "prompt_tokens":1000,"total_tokens":1000,"prompt_tokens_details":{"image_tokens":300}
                }})).into_response()
            }
        }
    ));
    let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let (stop_logs, logs) = store.start_system_logs().unwrap();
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
    sqlx::query("UPDATE groups SET rate_units=10000,admin_config=json_set(admin_config,'$.profit_control_enabled',json('true'),'$.profit_min_margin',0.2,'$.profit_safety_buffer',0.1) WHERE id=?")
        .bind(group).execute(&db).await.unwrap();
    let group_path = format!("admin/groups/{group}");
    let (status, saved) = api(
        &app,
        "PUT",
        &group_path,
        Some(json!({
            "allow_live":true, "audio_realtime_price_per_min":0.41234567,
            "web_search_price_per_call":0.005
        })),
        admin["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200, "{saved}");
    assert_eq!(saved["data"]["allow_live"], true);
    assert_eq!(
        saved["data"]["audio_realtime_price_per_min"],
        json!(0.41234567)
    );
    assert_eq!(saved["data"]["web_search_price_per_call"], json!(0.005));
    for (priority, rate, token, capabilities) in [
        (1, 0.0, "synthetic-chat", json!(["chat_completions"])),
        (2, 0.7001, "synthetic-over-limit", json!(["embeddings"])),
        (30, 0.7, "synthetic-vector", json!(["embeddings"])),
    ] {
        let (status, doc) = api(&app,"POST","admin/accounts", Some(json!({"name":token,"platform":"openai","type":"apikey","concurrency":2,"priority":priority,"rate_multiplier":rate,"group_ids":[group],"extra":{"request_integrity_mode":"enforce"},"credentials":{"api_key":token,"base_url":format!("{origin}/vendor/v4"),"model_mapping":{"vector-alias":MODEL,"text-embedding-vector":MODEL,"unpriced-vector":"private-vector-fixture"},"openai_capabilities":capabilities}})),admin["access_token"].as_str()).await;
        assert_eq!(status, 200, "{doc}");
    }
    let (_, k) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"vector","group_id":group})),
        user["access_token"].as_str(),
    )
    .await;
    let send_model = |path: &str, id: &str, input: Value, model: &str| {
        let body = json!({"model":model,"dimensions":2,"input":input});
        app.clone().oneshot(
            Request::post(path)
                .header("x-api-key", k["data"]["key"].as_str().unwrap())
                .header("idempotency-key", id)
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
    };
    let send = |path: &str, id: &str, input: Value| send_model(path, id, input, "vector-alias");
    let batch = json!(["synthetic", "batch"]);
    let response = send("/v1/embeddings", "vector-one", batch.clone())
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    let id = response.headers()["x-client-request-id"]
        .to_str()
        .unwrap()
        .to_owned();
    let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap()["data"][0]["embedding"],
        json!([0.25, -0.5])
    );
    let row:(String,String,i64,i64,String) = sqlx::query_as("SELECT endpoint,upstream_endpoint,input_tokens,effective_image_input,actual_cost FROM native_usage_history WHERE id=?").bind(id).fetch_one(&db).await.unwrap();
    assert_eq!(
        row,
        (
            "/v1/embeddings".into(),
            "/v1/embeddings".into(),
            1000,
            300,
            "0.00014420".into()
        )
    );
    assert_eq!(
        send("/embeddings", "vector-one", batch)
            .await
            .unwrap()
            .status(),
        409
    );
    // Both Live aliases must validate the ordinary form values, even when
    // the browser included an empty filename or an earlier real file part.
    let offer = concat!(
        "--offer\r\nContent-Disposition: form-data; name=\"sdp\"; filename=\"\"\r\n\r\nv=0\r\n",
        "--offer\r\nContent-Disposition: form-data; name=\"session\"; filename=\"upload.json\"\r\n\r\n{}\r\n",
        "--offer\r\nContent-Disposition: form-data; name=\"session\"; filename=\"\"\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n",
        "=7B=22model=22=3A=22gpt-5.4=22=7D\r\n--offer--\r\n"
    );
    let (status, capability) = api(
        &app,
        "GET",
        "admin/groups/live-capability",
        None,
        admin["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(capability["data"]["supported"], false);
    let reason = capability["data"]["reason"].as_str().unwrap();
    for path in ["/v1/live", "/backend-api/codex/realtime/calls"] {
        for session in [
            r#"{"model":"gpt-5.4","model":"fixture-live"}"#,
            r#"{"session":{"model":"gpt-5.4","model":"fixture-live"}}"#,
            r#"{"response":{"model":"gpt-5.5","model":"fixture-live"}}"#,
        ] {
            let response = app
                .clone()
                .oneshot(
                    Request::post(path)
                        .header("x-api-key", k["data"]["key"].as_str().unwrap())
                        .header("content-type", "application/json")
                        .body(Body::from(format!(
                            r#"{{"sdp":"v=0","session":{session}}}"#
                        )))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), 400);
            let error: Value =
                serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap())
                    .unwrap();
            assert_eq!(
                error["error"]["message"],
                "GPT-5.4 and GPT-5.5 model families have been retired"
            );
        }
        let request = Request::post(path)
            .header("x-api-key", k["data"]["key"].as_str().unwrap())
            .header("content-type", "multipart/form-data; boundary=offer")
            .body(Body::from(offer))
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), 400);
        let body: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
        assert_eq!(
            body["error"]["message"],
            "GPT-5.4 and GPT-5.5 model families have been retired"
        );

        let request = Request::post(path)
            .header("x-api-key", k["data"]["key"].as_str().unwrap())
            .header("content-type", "application/json")
            .body(Body::from(
                json!({"sdp":"v=0\r\n","session":{"model":"gpt-live-test"}}).to_string(),
            ))
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), 503);
        let body: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
        assert_eq!(
            body["error"]["message"],
            format!("Live attestation is unavailable: {reason}")
        );
    }
    // Historical routes and their quota must not select a retired provider.
    // Both offer formats still reach validation of the nested OpenAI session.
    let secondary = "00000000-0000-7000-8000-000000000097";
    sqlx::query("INSERT INTO groups(id,name,platform) VALUES(?,'Live billing route','grok')")
        .bind(secondary)
        .execute(&db)
        .await
        .unwrap();
    let original_bindings: Option<String> =
        sqlx::query_scalar("SELECT ordered_groups FROM personal_keys WHERE id=?")
            .bind(k["data"]["id"].as_str().unwrap())
            .fetch_one(&db)
            .await
            .unwrap();
    sqlx::query("UPDATE personal_keys SET ordered_groups=json_array(?,?) WHERE id=?")
        .bind(group)
        .bind(secondary)
        .bind(k["data"]["id"].as_str().unwrap())
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO user_platform_quotas(id,user_id,platform,daily_limit_usd,daily_usage_usd,weekly_usage_usd,monthly_usage_usd,created_at,updated_at)
        VALUES('live-routing','b','grok','0','0','0','0',1,1)").execute(&db).await.unwrap();
    for path in ["/v1/live", "/backend-api/codex/realtime/calls"] {
        for (content_type, body) in [
            (
                "application/json",
                r#"{"sdp":"v=0","model":"grok-route","session":{"model":"gpt-live"}}"#,
            ),
            (
                "multipart/form-data; boundary=q",
                concat!(
                    "--q\r\nContent-Disposition: form-data; name=\"model\"; filename=\"ignore\"\r\n\r\ngpt-other\r\n",
                    "--q\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\ngrok-route\r\n",
                    "--q\r\nContent-Disposition: form-data; name=\"sdp\"\r\n\r\nv=0\r\n",
                    "--q\r\nContent-Disposition: form-data; name=\"session\"\r\n\r\n{\"model\":\"gpt-live\"}\r\n--q--\r\n"
                ),
            ),
        ] {
            let req = Request::post(path)
                .header("x-api-key", k["data"]["key"].as_str().unwrap())
                .header("content-type", content_type)
                .body(Body::from(body))
                .unwrap();
            let response = app.clone().oneshot(req).await.unwrap();
            assert_eq!(response.status(), 503);
            let doc: Value =
                serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap())
                    .unwrap();
            assert_eq!(
                doc["error"]["message"],
                format!("Live attestation is unavailable: {reason}")
            );
        }
        let req = Request::post(path)
            .header("x-api-key", k["data"]["key"].as_str().unwrap())
            .body(Body::from(r#"{"model":"gpt-5.4","session":null}"#))
            .unwrap();
        let response = app.clone().oneshot(req).await.unwrap();
        assert_eq!(response.status(), 400);
        let doc: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
        assert_eq!(doc["error"]["code"], "model_retired");
    }
    // A legacy primary-only edit can leave the explicit list pointing elsewhere.
    // Duplicate entries still describe one binding, so this envelope bypasses routing.
    sqlx::query("UPDATE personal_keys SET ordered_groups=json_array(?1,?1) WHERE id=?2")
        .bind(secondary)
        .bind(k["data"]["id"].as_str().unwrap())
        .execute(&db)
        .await
        .unwrap();
    let req = Request::post("/v1/live")
        .header("x-api-key", k["data"]["key"].as_str().unwrap())
        .body(Body::from(
            r#"{"model":"grok-route","sdp":"v=0","session":{"model":"gpt-live"}}"#,
        ))
        .unwrap();
    let response = app.clone().oneshot(req).await.unwrap();
    assert_eq!(response.status(), 503);
    let body: Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(
        body["error"]["message"],
        format!("Live attestation is unavailable: {reason}")
    );
    sqlx::query("UPDATE personal_keys SET ordered_groups=? WHERE id=?")
        .bind(original_bindings)
        .bind(k["data"]["id"].as_str().unwrap())
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("DELETE FROM user_platform_quotas WHERE id='live-routing'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("DELETE FROM groups WHERE id=?")
        .bind(secondary)
        .execute(&db)
        .await
        .unwrap();
    let (status, other_key) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"live-control","group_id":group})),
        user["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200);
    let get_control = |prefix: &str, call: &str, key: Option<&str>, origin: Option<&str>| {
        let mut req = Request::get(format!("{prefix}/{call}")).header("host", "gateway.test");
        if let Some(key) = key {
            req = req.header("x-api-key", key)
        }
        if let Some(origin) = origin {
            req = req
                .header("connection", "Upgrade")
                .header("upgrade", "websocket")
                .header("sec-websocket-version", "13")
                .header("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ==")
                .header("origin", origin);
        }
        app.clone().oneshot(req.body(Body::empty()).unwrap())
    };
    let owner = k["data"]["key"].as_str();
    let other = other_key["data"]["key"].as_str();
    use sha2::{Digest as _, Sha256};
    let now_ms =
        || chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_millis();
    // Times are offsets from now, in milliseconds. The media deadline, lease
    // deadline and the period for retaining ownership have separate meanings.
    for (call, ends, closed, heartbeat) in [
        ("synthetic-active", 3_600_000_i64, None, true),
        ("synthetic-stale", 3_600_000, None, false),
        ("synthetic-ended", -1, None, false),
        ("synthetic-expired", -300_001, None, false),
        ("synthetic-closed", -600_000, Some(-600_000_i64), false),
        ("synthetic-forgotten", -86_400_001, Some(-86_400_001), false),
    ] {
        let now = now_ms();
        sqlx::query("INSERT INTO live_call_identities(call_hash,user_id,key_id,group_id,created_ms,expires_ms,closed_ms,heartbeat_ms)
            VALUES(?,?,?,?,?,?,?,?)").bind(Sha256::digest(call.as_bytes()).as_slice()).bind("b").bind(k["data"]["id"].as_str().unwrap())
            .bind(group).bind(now + ends.min(0) - 120_000).bind(now + ends).bind(closed.map(|offset| now + offset))
            .bind(heartbeat.then_some(now-15000)).execute(&db).await.unwrap();
    }
    // Redis may forget the terminal control mapping earlier than the default grace period.
    for (name, remaining) in [
        ("synthetic-imported", 120_000),
        ("synthetic-imported-gone", -1),
    ] {
        let now = now_ms();
        sqlx::query("INSERT INTO live_call_identities(call_hash,user_id,key_id,group_id,created_ms,expires_ms,ended_mapping_until_ms)
            VALUES(?,'b',?,?,?,?,?)")
            .bind(Sha256::digest(name.as_bytes()).as_slice()).bind(k["data"]["id"].as_str().unwrap())
            .bind(group).bind(now - 90_000).bind(now - 30_000).bind(now + remaining)
            .execute(&db).await.unwrap();
    }
    // An imported mapping can outlive its slot, or disappear before the media
    // deadline. Two mappings referencing one Redis member consume one slot.
    let prior_group = "00000000-0000-7000-8000-000000000099";
    sqlx::query("INSERT INTO groups(id,name,platform) VALUES(?,'Original Live group','openai')")
        .bind(prior_group)
        .execute(&db)
        .await
        .unwrap();
    for (name, mapping_ms, lease_ms) in [
        ("cutover-live-a", 180_000_i64, Some(59_000_i64)),
        ("cutover-live-b", 180_000, Some(59_000)),
        ("cutover-no-slot", 180_000, None),
        ("cutover-forgotten", -1, None),
    ] {
        let now = now_ms();
        sqlx::query("INSERT INTO live_call_identities(call_hash,user_id,key_id,group_id,created_ms,expires_ms,
            source_account_id,source_mapping_until_ms,source_lease_hash,source_lease_until_ms)
            VALUES(?,'b',?,?,?,?,'legacy-account',?,?,?)")
            .bind(Sha256::digest(name.as_bytes()).as_slice()).bind(k["data"]["id"].as_str().unwrap())
            .bind(if name == "cutover-live-b" { prior_group } else { group }).bind(now-5000).bind(now+120_000).bind(now+mapping_ms)
            .bind(lease_ms.map(|_| vec![17_u8;32])).bind(lease_ms.map(|offset| now+offset))
            .execute(&db).await.unwrap();
    }
    for (call, renewable) in [
        ("synthetic-active", true),
        ("synthetic-stale", false),
        ("cutover-no-slot", false),
        ("synthetic-closed", false),
    ] {
        let result =
            sqlx::query("UPDATE live_call_identities SET heartbeat_ms=? WHERE call_hash=?")
                .bind(now_ms())
                .bind(Sha256::digest(call.as_bytes()).as_slice())
                .execute(&db)
                .await;
        assert_eq!(result.is_ok(), renewable);
    }
    let initial_cap: Option<i64> = sqlx::query_scalar("SELECT concurrency FROM users WHERE id='b'")
        .fetch_one(&db)
        .await
        .unwrap();
    let live_offer = |path: &str| {
        app.clone().oneshot(
            Request::post(path)
                .header("x-api-key", other.unwrap())
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"sdp":"v=0","session":{"model":"gpt-live-test"}}).to_string(),
                ))
                .unwrap(),
        )
    };
    for (capacity, expected) in [(2, 429), (3, 503)] {
        sqlx::query("UPDATE users SET concurrency=? WHERE id='b'")
            .bind(capacity)
            .execute(&db)
            .await
            .unwrap();
        for path in ["/v1/live", "/backend-api/codex/realtime/calls"] {
            // Another key owned by this user shares the active call's slot.
            let response = live_offer(path).await.unwrap();
            assert_eq!(response.status(), expected);
            let body: Value =
                serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap())
                    .unwrap();
            if expected == 429 {
                assert_eq!(body["error"]["message"], "Live concurrency limit reached");
            } else {
                assert_eq!(
                    body["error"]["message"],
                    format!("Live attestation is unavailable: {reason}")
                );
            }
        }
    }
    // Model a capacity edit at the RPM commit boundary while the two Live
    // slots above are held. Admission must use the new cap and count one attempt.
    let previous_rpm: i64 = sqlx::query_scalar("SELECT rpm_limit FROM users WHERE id='b'")
        .fetch_one(&db)
        .await
        .unwrap();
    sqlx::raw_sql("DELETE FROM gateway_rpm WHERE user_id='b' AND scope='';
        UPDATE users SET rpm_limit=3 WHERE id='b';
        CREATE TRIGGER live_fixture_capacity AFTER INSERT ON gateway_rpm WHEN NEW.user_id='b' AND NEW.scope=''
        BEGIN UPDATE users SET concurrency=2 WHERE id=NEW.user_id; END;")
        .execute(&db).await.unwrap();
    let denied = live_offer("/v1/live").await.unwrap();
    assert_eq!(denied.status(), 429);
    let denied: Value =
        serde_json::from_slice(&to_bytes(denied.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(denied["error"]["message"], "Live concurrency limit reached");
    let counted: i64 =
        sqlx::query_scalar("SELECT requests FROM gateway_rpm WHERE user_id='b' AND scope=''")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(counted, 1);
    sqlx::query("DROP TRIGGER live_fixture_capacity")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE users SET rpm_limit=? WHERE id='b'")
        .bind(previous_rpm)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE users SET concurrency=? WHERE id='b'")
        .bind(initial_cap)
        .execute(&db)
        .await
        .unwrap();
    for (token, expected) in [(&user, 2), (&admin, 0)] {
        let (status, stats) = api(
            &app,
            "GET",
            "usage/dashboard/stats",
            None,
            token["access_token"].as_str(),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(stats["data"]["current_concurrency"], expected);
    }
    let admin_token = admin["access_token"].as_str();
    let (status, listing) = api(
        &app,
        "GET",
        "admin/users?sort_by=current_concurrency&sort_order=desc&page_size=1",
        None,
        admin_token,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(listing["data"]["items"][0]["id"], "b");
    assert_eq!(listing["data"]["items"][0]["current_concurrency"], 2);
    let (status, ops) = api(&app, "GET", "admin/ops/user-concurrency", None, admin_token).await;
    assert_eq!(status, 200);
    assert_eq!(ops["data"]["user"]["b"]["current_in_use"], 2);
    assert_eq!(ops["data"]["user"]["b"]["waiting_in_queue"], 0);
    for (order, first, count) in [("desc", &k, 2), ("asc", &other_key, 0)] {
        let path = format!("keys?sort_by=current_concurrency&sort_order={order}&page_size=1");
        let (status, listing) = api(&app, "GET", &path, None, user["access_token"].as_str()).await;
        assert_eq!(status, 200);
        assert_eq!(listing["data"]["items"][0]["id"], first["data"]["id"]);
        assert_eq!(listing["data"]["items"][0]["current_concurrency"], count);
    }
    let control_state = || {
        sqlx::query_as::<_, (Vec<u8>, Option<i64>, Option<i64>, Option<i64>, Option<i64>)>(
            "SELECT call_hash,closed_ms,heartbeat_ms,source_mapping_until_ms,source_lease_until_ms
         FROM live_call_identities ORDER BY call_hash",
        )
    };
    let before_reconnect = control_state().fetch_all(&db).await.unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let live_api = app.clone();
    let server = tokio::spawn(async move { axum::serve(listener, live_api).await.unwrap() });
    for prefix in ["/v1/live", "/backend-api/codex"] {
        use futures_util::StreamExt;
        use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};
        for name in [
            "synthetic-active",
            "synthetic-stale",
            "synthetic-ended",
            "synthetic-imported",
            "cutover-live-a",
            "cutover-no-slot",
        ] {
            let mut req = format!("ws://{address}{prefix}/{name}")
                .into_client_request()
                .unwrap();
            req.headers_mut()
                .insert("x-api-key", owner.unwrap().parse().unwrap());
            req.headers_mut()
                .insert("origin", format!("http://{address}").parse().unwrap());
            let (mut socket, switched) = tokio_tungstenite::connect_async(req).await.unwrap();
            assert_eq!(switched.status(), 101);
            let frame = tokio::time::timeout(std::time::Duration::from_secs(3), socket.next())
                .await
                .unwrap();
            let Some(Ok(Message::Close(Some(closed)))) = frame else {
                panic!("expected terminal close frame");
            };
            assert_eq!(u16::from(closed.code), 1011);
            assert_eq!(closed.reason.as_str(), "live sideband closed");
        }
        for (call, expected) in [
            ("synthetic-ended", 403),
            ("synthetic-imported", 403),
            ("cutover-live-a", 403),
            ("cutover-no-slot", 403),
            ("cutover-forgotten", 404),
            ("synthetic-imported-gone", 404),
            ("synthetic-closed", 403),
            ("synthetic-forgotten", 404),
        ] {
            assert_eq!(
                get_control(prefix, call, other, None)
                    .await
                    .unwrap()
                    .status(),
                expected
            );
        }
        assert_eq!(
            get_control(prefix, "synthetic-active", None, None)
                .await
                .unwrap()
                .status(),
            401
        );
        for call in [
            "synthetic-missing",
            "cutover-forgotten",
            "synthetic-closed",
            "synthetic-expired",
            "synthetic-imported-gone",
        ] {
            let res = get_control(prefix, call, owner, None).await.unwrap();
            assert_eq!(res.status(), 404);
            let err: Value =
                serde_json::from_slice(&to_bytes(res.into_body(), 4096).await.unwrap()).unwrap();
            assert_eq!(err["error"]["message"], "Live call not found");
        }
        let foreign = get_control(prefix, "synthetic-active", other, None)
            .await
            .unwrap();
        assert_eq!(foreign.status(), 403);
        let err: Value =
            serde_json::from_slice(&to_bytes(foreign.into_body(), 4096).await.unwrap()).unwrap();
        assert_eq!(
            err["error"]["message"],
            "Live call belongs to another identity"
        );
        let moved_key = get_control(prefix, "cutover-live-b", owner, None)
            .await
            .unwrap();
        assert_eq!(moved_key.status(), 403);
        let moved_error: Value =
            serde_json::from_slice(&to_bytes(moved_key.into_body(), 4096).await.unwrap()).unwrap();
        assert_eq!(
            moved_error["error"]["message"],
            "Live call belongs to another identity"
        );
        let plain = get_control(prefix, "synthetic-active", owner, None)
            .await
            .unwrap();
        assert_eq!(plain.status(), 426);
        assert_eq!(plain.headers()["upgrade"], "websocket");
        let old_http = Request::get(format!("{prefix}/synthetic-ended"))
            .version(axum::http::Version::HTTP_10)
            .header("x-api-key", owner.unwrap())
            .body(Body::empty())
            .unwrap();
        let res = app.clone().oneshot(old_http).await.unwrap();
        assert_eq!(res.status(), 426);
        assert!(!res.headers().contains_key("upgrade"));
        for call in ["synthetic-active", "synthetic-ended", "cutover-live-a"] {
            let denied = get_control(
                prefix,
                call,
                owner,
                Some("https://untrusted.example.invalid"),
            )
            .await
            .unwrap();
            assert_eq!(denied.status(), 403);
            assert_eq!(
                denied.headers()["content-type"],
                "text/plain; charset=utf-8"
            );
            assert_eq!(denied.headers()["x-content-type-options"], "nosniff");
        }
    }
    assert_eq!(
        control_state().fetch_all(&db).await.unwrap(),
        before_reconnect
    );
    server.abort();
    let (status, saved) = api(
        &app,
        "PUT",
        &group_path,
        Some(json!({"allow_live":false})),
        admin["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200, "{saved}");
    assert_eq!(saved["data"]["allow_live"], false);
    let used_key_id = k["data"]["id"].as_str().unwrap();
    let key_path = format!("keys/{used_key_id}");
    let reset_last_use = async || {
        sqlx::query("UPDATE personal_keys SET last_used_at=NULL WHERE id=?")
            .bind(used_key_id)
            .execute(&db)
            .await
            .unwrap();
    };
    let assert_key_used = async || {
        let (status, detail) =
            api(&app, "GET", &key_path, None, user["access_token"].as_str()).await;
        assert_eq!(status, 200);
        assert!(detail["data"]["last_used_at"].is_string());
    };
    for prefix in ["/v1/live", "/backend-api/codex"] {
        reset_last_use().await;
        let res = get_control(prefix, "synthetic-missing", owner, None)
            .await
            .unwrap();
        assert_eq!(res.status(), 403);
        assert_key_used().await;
    }
    reset_last_use().await;
    let disabled = send("/v1/live", "disabled-live", json!("ignore"))
        .await
        .unwrap();
    assert_eq!(disabled.status(), 403);
    assert_key_used().await;
    let error: Value =
        serde_json::from_slice(&to_bytes(disabled.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(
        error["error"]["message"],
        "Live is not enabled for this group"
    );
    sqlx::query("UPDATE users SET concurrency=1 WHERE id='b'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE live_call_identities SET closed_ms=? WHERE source_lease_hash IS NOT NULL")
        .bind(now_ms())
        .execute(&db)
        .await
        .unwrap();
    let queued = tokio::spawn(send("/embeddings", "vector-two", json!("reject")));
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let (_, ops) = api(&app, "GET", "admin/ops/user-concurrency", None, admin_token).await;
            if ops["data"]["user"]["b"]["waiting_in_queue"] == 1 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("ordinary request queued behind Live");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    sqlx::query("UPDATE live_call_identities SET closed_ms=? WHERE call_hash=?")
        .bind(now_ms())
        .bind(Sha256::digest(b"synthetic-active").as_slice())
        .execute(&db)
        .await
        .unwrap();
    let rejected = tokio::time::timeout(std::time::Duration::from_secs(5), queued)
        .await
        .expect("closing the call releases the waiter")
        .unwrap()
        .unwrap();
    sqlx::query("UPDATE users SET concurrency=? WHERE id='b'")
        .bind(initial_cap)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(rejected.status(), 422);
    assert_eq!(
        &to_bytes(rejected.into_body(), 1024).await.unwrap()[..],
        b"vendor validation"
    );
    let response = send_model(
        "/v1/embeddings",
        "missing-vector-price",
        json!(["synthetic", "batch"]),
        "unpriced-vector",
    )
    .await
    .unwrap();
    assert_eq!(response.status(), 200);
    let receipt = response.headers()["x-client-request-id"]
        .to_str()
        .unwrap()
        .to_owned();
    let row: (String,i64,i64,String) = sqlx::query_as("SELECT model,input_tokens,effective_image_input,actual_cost FROM native_usage_history WHERE id=? AND state='settled'")
        .bind(&receipt).fetch_one(&db).await.unwrap();
    assert_eq!(
        row,
        (
            "private-vector-fixture".into(),
            1000,
            300,
            "0.00000000".into()
        )
    );
    sqlx::query("UPDATE upstream_account_data SET rate_units=7001")
        .execute(&db)
        .await
        .unwrap();
    let exhausted = send("/v1/embeddings", "no-candidate", json!("ignore"))
        .await
        .unwrap();
    assert_eq!(exhausted.status(), 503);
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    sqlx::query("UPDATE groups SET platform='grok' WHERE id=?")
        .bind(group)
        .execute(&db)
        .await
        .unwrap();
    let wrong_group = send("/v1/embeddings", "wrong-platform", json!("ignore"))
        .await
        .unwrap();
    assert_eq!(wrong_group.status(), 403);
    let error: Value =
        serde_json::from_slice(&to_bytes(wrong_group.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(error["code"], "GROUP_DISABLED");
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    // A disabled primary cannot use a secondary to bypass admission. Verify
    // the same ordered bindings again once both groups are OpenAI.
    sqlx::query(
        "INSERT INTO groups(id,name,platform,rate_units,config,admin_config)
        SELECT ?, 'Vector billing', 'openai', 5000, config,
        json_set(admin_config,'$.profit_control_enabled',json('false')) FROM groups WHERE id=?",
    )
    .bind(secondary)
    .bind(group)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO upstream_account_groups(account_id,group_id)
        SELECT id,? FROM upstream_accounts WHERE name='synthetic-vector'",
    )
    .bind(secondary)
    .execute(&db)
    .await
    .unwrap();
    for (primary_platform, bindings, path, request_id) in [
        (
            "grok",
            json!([group, secondary]),
            "/embeddings",
            "vector-cross-platform",
        ),
        (
            "openai",
            json!([group, secondary]),
            "/embeddings",
            "vector-multiple",
        ),
        (
            "openai",
            json!([secondary]),
            "/v1/embeddings",
            "vector-legacy-single",
        ),
    ] {
        sqlx::query("UPDATE groups SET platform=?,admin_config=json_set(admin_config,'$.profit_control_enabled',json('false')) WHERE id=?")
            .bind(primary_platform).bind(group).execute(&db).await.unwrap();
        sqlx::query("UPDATE personal_keys SET ordered_groups=? WHERE id=?")
            .bind(bindings.to_string())
            .bind(used_key_id)
            .execute(&db)
            .await
            .unwrap();
        let reply = send_model(
            path,
            request_id,
            json!(["synthetic", "batch"]),
            "text-embedding-vector",
        )
        .await
        .unwrap();
        if primary_platform != "openai" {
            assert_eq!(reply.status(), 403);
            assert_eq!(calls.load(Ordering::SeqCst), 3);
            continue;
        }
        assert_eq!(reply.status(), 200);
        let receipt_id = reply.headers()["x-client-request-id"].to_str().unwrap();
        let posted: (String, String) = sqlx::query_as(
            "SELECT group_id,actual_cost FROM native_usage_history WHERE id=? AND state='settled'",
        )
        .bind(receipt_id)
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(posted, (secondary.to_owned(), "0.00007210".to_owned()));
    }
    assert_eq!(calls.load(Ordering::SeqCst), 5);
    // The cheaper group rejects the request. Ordinary failures must move to
    // another group without consuming this account's configured pool retries.
    sqlx::query("DELETE FROM upstream_account_groups WHERE group_id=?")
        .bind(secondary)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE upstream_account_data SET schedulable=0 WHERE account_id IN
        (SELECT id FROM upstream_accounts WHERE name='synthetic-over-limit')",
    )
    .execute(&db)
    .await
    .unwrap();
    let (status, created) = api(
        &app,
        "POST",
        "admin/accounts",
        Some(json!({
        "name":"synthetic-vector-retry","platform":"openai","type":"apikey","concurrency":2,
        "group_ids":[secondary], "credentials":{"api_key":"synthetic-vector-retry",
        "base_url":format!("{origin}/vendor/v4"),"openai_capabilities":["embeddings"],
        "model_mapping":{"vector-alias":MODEL}, "pool_mode":true,
        "pool_mode_retry_count":3,"pool_mode_retry_status_codes":[503]}})),
        admin_token,
    )
    .await;
    assert_eq!(status, 200, "{created}");
    sqlx::query("UPDATE personal_keys SET ordered_groups=json_array(?,?) WHERE id=?")
        .bind(group)
        .bind(secondary)
        .bind(used_key_id)
        .execute(&db)
        .await
        .unwrap();
    let missing = send("/embeddings", "vector-validation", json!("missing"))
        .await
        .unwrap();
    assert_eq!(missing.status(), 404);
    let body: Value =
        serde_json::from_slice(&to_bytes(missing.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(body["error"]["message"], "model not found");
    let recovered = send(
        "/v1/embeddings",
        "vector-switch",
        json!(["synthetic", "batch"]),
    )
    .await
    .unwrap();
    assert_eq!(recovered.status(), 200);
    let receipt_id = recovered.headers()["x-client-request-id"].to_str().unwrap();
    let posted: (String,String,i64) = sqlx::query_as("SELECT m.group_id,m.actual_cost,
        (SELECT count(*) FROM wallet_usage_debits d WHERE d.key_id=m.key_id AND d.request_tag=m.request_tag)
        FROM native_usage_history m WHERE m.id=? AND m.state='settled'")
        .bind(receipt_id).fetch_one(&db).await.unwrap();
    assert_eq!(posted, (group.to_owned(), "0.00014420".to_owned(), 1));
    assert_eq!(calls.load(Ordering::SeqCst), 8);
    // The same eligible pool is visible to both Keys. Only the scheduler reference
    // changes between calls, while the user price stays attached to the original group.
    let (status, peer) = api(&app, "POST", "admin/accounts", Some(json!({
        "name":"synthetic-vector-peer", "platform":"openai", "type":"apikey", "priority":1,
        "concurrency":4, "rate_multiplier":1, "group_ids":[group],
        "credentials":{"api_key":"synthetic-vector-peer", "base_url":format!("{origin}/vendor/v4"),
        "openai_capabilities":["embeddings"], "model_mapping":{"vector-alias":MODEL}}
    })), admin_token).await;
    assert_eq!(status, 200, "{peer}");
    sqlx::query("UPDATE personal_keys SET ordered_groups=json_array(?) WHERE id=?")
        .bind(group)
        .bind(used_key_id)
        .execute(&db)
        .await
        .unwrap();
    sqlx::raw_sql(
        "UPDATE users SET concurrency=5 WHERE id='b';
        UPDATE upstream_account_data SET concurrency=4, rate_units=2500
        WHERE account_id=(SELECT id FROM upstream_accounts WHERE name='synthetic-vector');",
    )
    .execute(&db)
    .await
    .unwrap();
    let weight = "openai_advanced_scheduler_weight_upstream_cost";
    let set = async |body: Value| {
        assert_eq!(
            api(&app, "PUT", "admin/settings", Some(body), admin_token)
                .await
                .0,
            200
        );
    };
    set(json!({"openai_advanced_scheduler_enabled":true,"openai_advanced_scheduler_lb_top_k":"1","openai_advanced_scheduler_weight_ttft":"0",
        "openai_advanced_scheduler_weight_error_rate":"0",weight:"0"})).await;
    let probe = |key_value: &Value, id: &str, input: &str| {
        app.clone().oneshot(
            Request::post("/v1/embeddings")
                .header("x-api-key", key_value["data"]["key"].as_str().unwrap())
                .header("idempotency-key", id)
                .body(Body::from(
                    json!({"model":"vector-alias","dimensions":2,"input":input}).to_string(),
                ))
                .unwrap(),
        )
    };
    let selected = async |response: axum::response::Response| {
        assert_eq!(response.status(), 200);
        let usage_id = response.headers()["x-client-request-id"].to_str().unwrap();
        let (account, actual): (String, String) = sqlx::query_as(
            "SELECT a.name, h.actual_cost FROM native_usage_history h
             JOIN upstream_accounts a ON a.id=h.account_id WHERE h.id=? AND h.state='settled'",
        )
        .bind(usage_id)
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(actual, "0.00014420");
        account
    };
    assert_eq!(
        selected(probe(&k, "vector-priority", "owner").await.unwrap()).await,
        "synthetic-vector-peer"
    );
    set(json!({weight:"8"})).await;
    assert_eq!(
        selected(probe(&k, "vector-cost", "owner").await.unwrap()).await,
        "synthetic-vector"
    );
    set(json!({weight:""})).await;
    sqlx::query("UPDATE upstream_account_data SET priority=30 WHERE account_id=(SELECT id FROM upstream_accounts WHERE name='synthetic-vector-peer')")
        .execute(&db)
        .await
        .unwrap();
    let held = tokio::spawn(probe(&k, "vector-held", "hold-owner"));
    tokio::time::timeout(std::time::Duration::from_secs(5), entered.notified())
        .await
        .unwrap();
    let same = selected(probe(&k, "vector-same-key", "owner").await.unwrap()).await;
    let other = selected(
        probe(&other_key, "vector-other-key", "owner")
            .await
            .unwrap(),
    )
    .await;
    release.notify_one();
    assert_eq!(selected(held.await.unwrap().unwrap()).await, same);
    assert_ne!(same, other);
    stop_logs.send(()).unwrap();
    logs.await.unwrap();
    let warnings: Vec<String> = sqlx::query_scalar("SELECT request_id FROM ops_system_logs WHERE platform='openai' AND message='openai_usage.pricing_missing_record_zero_cost'").fetch_all(&db).await.unwrap();
    assert_eq!(warnings, vec![receipt]);
    let entries: Vec<String> = sqlx::query_scalar("SELECT extra FROM ops_system_logs WHERE message='profit_control_activity' AND platform='openai'")
        .fetch_all(&db).await.unwrap();
    assert_eq!(entries.len(), 1);
    let stats: Value = serde_json::from_str(&entries[0]).unwrap();
    assert_eq!(stats["group_id"], group);
    assert_eq!(stats["threshold"], json!(0.7));
    assert_eq!(stats["installs_total"], 1);
    task.abort();
}

#[tokio::test]
async fn compressed_live_offers_follow_the_group_preread_on_both_aliases() {
    use flate2::{
        Compression,
        write::{GzEncoder, ZlibEncoder},
    };
    use std::io::Write;
    const TEST: &str =
        "embeddings::compressed_live_offers_follow_the_group_preread_on_both_aliases";
    if std::env::var("EASYAPI_TEST_LIVE_BODY_LIMIT").as_deref() != Ok(TEST) {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", TEST])
            .env("EASYAPI_TEST_LIVE_BODY_LIMIT", TEST)
            .env("GATEWAY_MAX_BODY_SIZE", "4096")
            .env("GATEWAY_TEXT_MAX_BODY_SIZE", "128")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
        return;
    }
    let (dir, _, db) = native_fixture().await;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let app = easyapi::router(store.with_legacy_gemini_config().unwrap());
    let user = login(&app, "b").await;
    sqlx::raw_sql(
        "UPDATE groups SET platform='openai',config=json_set(config,'$.allow_live',json('true'));
        UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='b'",
    )
    .execute(&db)
    .await
    .unwrap();
    let (_, saved) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"reader","group_id":"00000000-0000-7000-8000-000000000001"})),
        user["access_token"].as_str(),
    )
    .await;
    let key = saved["data"]["key"].as_str().unwrap();
    let send = |path: &str, encoding: &str, content_type: &str, bytes: &[u8]| {
        let body = Body::from_stream(futures_util::stream::iter([Ok::<_, std::io::Error>(
            bytes.to_owned(),
        )]));
        app.clone().oneshot(
            Request::post(path)
                .header("x-api-key", key)
                .header("content-type", content_type)
                .header("content-encoding", encoding)
                .body(body)
                .unwrap(),
        )
    };
    let gzip = |bytes: &[u8]| {
        let mut enc = GzEncoder::new(Vec::new(), Compression::fast());
        enc.write_all(bytes).unwrap();
        enc.finish().unwrap()
    };
    let paths = ["/v1/live", "/backend-api/codex/realtime/calls"];
    let offer =
        json!({"sdp":"v=0","session":{"model":"gpt-5.4","padding":" ".repeat(170)}}).to_string();
    let zipped = gzip(offer.as_bytes());
    for path in paths {
        let response = send(path, "gzip", "application/json", &zipped)
            .await
            .unwrap();
        assert_eq!(response.status(), 400);
        let err: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
        assert_eq!(err["error"]["message"], "request body must be valid JSON");
    }

    sqlx::query("UPDATE groups SET model_forwarding=?")
        .bind(r#"{"test-alias":"gpt-live"}"#)
        .execute(&db)
        .await
        .unwrap();
    let mut zlib = ZlibEncoder::new(Vec::new(), Compression::fast());
    zlib.write_all(offer.as_bytes()).unwrap();
    let deflated = zlib.finish().unwrap();
    let zstd = zstd::stream::encode_all(offer.as_bytes(), 1).unwrap();
    let form = concat!(
        "--offer\r\nContent-Disposition: form-data; name=\"sdp\"\r\n\r\nv=0\r\n",
        "--offer\r\nContent-Disposition: form-data; name=\"session\"\r\n\r\n{\"model\":\"gpt-5.4\"}\r\n--offer--\r\n"
    );
    let form = gzip(form.as_bytes());
    for path in paths {
        for (enc, mime, bytes) in [
            (" GZIP ", "application/json", &zipped),
            ("x-gzip", "multipart/form-data; boundary=offer", &form),
            ("deflate", "application/json", &deflated),
            ("zstd", "application/json", &zstd),
        ] {
            let response = send(path, enc, mime, bytes).await.unwrap();
            assert_eq!(response.status(), 400);
            let doc: Value =
                serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap())
                    .unwrap();
            assert_eq!(
                doc["error"]["message"],
                "GPT-5.4 and GPT-5.5 model families have been retired"
            );
        }
        for (enc, bytes) in [
            ("deflate", &deflated[..deflated.len() - 1]),
            ("gzip", &zipped[..zipped.len() - 1]),
            ("zstd", &zstd[..zstd.len() - 1]),
            ("unknown", offer.as_bytes()),
        ] {
            let response = send(path, enc, "application/json", bytes).await.unwrap();
            assert_eq!(response.status(), 400);
            let doc: Value =
                serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap())
                    .unwrap();
            assert_eq!(doc["error"]["message"], "Failed to read request body");
        }
        let valid = gzip(br#"{"sdp":"v=0","session":{"model":"gpt-live"}}"#);
        let response = send(path, "gzip", "application/json", &valid)
            .await
            .unwrap();
        assert_eq!(response.status(), 503);
        let doc: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
        assert!(
            doc["error"]["message"]
                .as_str()
                .unwrap()
                .starts_with("Live attestation is unavailable: ")
        );
        let response = send(path, "identity", "application/json", &[b' '; 4097])
            .await
            .unwrap();
        assert_eq!(response.status(), 413);
        let doc: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
        assert_eq!(doc["error"]["message"], "Request body is too large");
    }
    let persisted: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM live_call_identities),
        (SELECT count(*) FROM wallet_usage_debits)",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(persisted, (0, 0));
}
