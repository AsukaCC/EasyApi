use super::*;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[tokio::test]
async fn images_settle_actual_size_once_after_wallet_price_changes() {
    let (dir, _, db) = native_fixture().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let count = Arc::new(AtomicUsize::new(0));
    let entered = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let provider = {
        let entered = entered.clone();
        let release = release.clone();
        let calls = count.clone();
        move |req: Request<Body>| {
            let entered = entered.clone();
            let release = release.clone();
            let calls = calls.clone();
            async move {
                assert_eq!(req.headers()["authorization"], "Bearer synthetic-image");
                let path = req.uri().path().to_owned();
                let body = to_bytes(req.into_body(), 65536).await.unwrap();
                calls.fetch_add(1, Ordering::SeqCst);
                if path.ends_with("/edits") {
                    assert!(body.windows(9).any(|s| s == b"reference"));
                } else {
                    let doc: Value = serde_json::from_slice(&body).unwrap();
                    assert_eq!(doc["model"], "gpt-image-1");
                    entered.notify_one();
                    release.notified().await;
                }
                axum::Json(
                    json!({"data":[{"url":"data:image/png;base64,cGl4ZWw","size":"1536x1024"}],"usage":{"input_tokens":7,"input_tokens_details":{"image_tokens":4,"cached_tokens":2,"cached_tokens_details":{"image_tokens":1},"cache_write_tokens":1},"output_tokens":3,"output_tokens_details":{"image_tokens":3}}}),
                )
            }
        }
    };
    let mock = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new()
                .route(
                    "/v1/images/generations",
                    axum::routing::post(provider.clone()),
                )
                .route("/v1/images/edits", axum::routing::post(provider)),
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
    sqlx::query("UPDATE groups SET platform='openai',rate_units=10000,admin_config=json_set(admin_config,'$.profit_control_enabled',json('true'),'$.profit_min_margin',0.9),config=json_set(config,'$.allow_image_generation',json('true'),'$.image_price_2k',0.25,'$.image_price_4k',0.75) WHERE id=?").bind(group).execute(&db).await.unwrap();
    sqlx::query("UPDATE wallet_balances SET recharge_balance='5.00000000' WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    let (s,v)=api(&app,"POST","admin/accounts",Some(json!({"name":"Images","concurrency":2,"type":"apikey","platform":"openai","group_ids":[group],"credentials":{"base_url":origin,"api_key":"synthetic-image"},"extra":{"openai_image_size_tiers":["4K"],"images_url_to_b64_json":true}})),admin["access_token"].as_str()).await;
    assert_eq!(s, 200, "{v}");
    let account_path = format!("admin/accounts/{}", v["data"]["id"].as_str().unwrap());
    let jwt = admin["access_token"].as_str();
    let detail = api(&app, "GET", &account_path, None, jwt).await;
    assert_eq!(detail.1["data"]["extra"]["images_url_to_b64_json"], true);
    let (_, v) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"images","group_id":group})),
        user["access_token"].as_str(),
    )
    .await;
    let key = v["data"]["key"].as_str().unwrap();
    let send = |path: &str, id: &str, kind: &str, body: String| {
        app.clone().oneshot(
            Request::post(path)
                .header("authorization", format!("Bearer {key}"))
                .header("idempotency-key", id)
                .header("content-type", kind)
                .body(Body::from(body))
                .unwrap(),
        )
    };
    let make = || {
        send(
            "/v1/images/generations",
            "first",
            "application/json",
            json!({"model":"gpt-image-1","size":"3840x2160","n":2,"prompt":"fixture"}).to_string(),
        )
    };
    let pending = tokio::spawn(make());
    tokio::time::timeout(std::time::Duration::from_secs(4), entered.notified())
        .await
        .unwrap();
    sqlx::query("UPDATE groups SET config=json_set(config,'$.image_price_2k',0.5) WHERE id=?")
        .bind(group)
        .execute(&db)
        .await
        .unwrap();
    release.notify_one();
    let result = pending.await.unwrap().unwrap();
    assert_eq!(result.status(), 200);
    let body: Value =
        serde_json::from_slice(&to_bytes(result.into_body(), 65536).await.unwrap()).unwrap();
    assert_eq!(body["data"][0]["b64_json"], "cGl4ZWw=");
    assert_eq!(body["data"][0]["url"], "data:image/png;base64,cGl4ZWw");
    assert_eq!(make().await.unwrap().status(), 409);
    let edit = api(
        &app,
        "PUT",
        &account_path,
        Some(json!({"extra":{"openai_image_size_tiers":["4K"]}})),
        jwt,
    )
    .await;
    assert_eq!(edit.0, 200);
    assert!(
        edit.1["data"]["extra"]
            .get("images_url_to_b64_json")
            .is_none()
    );
    let form = "--fixture\r\nContent-Disposition: form-data; name=\"image\"; filename=\"fixture.png\"\r\n\r\nreference\r\n--fixture\r\nContent-Disposition: form-data; name=\"size\"\r\n\r\n4K\r\n--fixture--\r\n";
    let edit = send(
        "/images/edits",
        "second",
        "multipart/form-data; boundary=fixture",
        form.into(),
    )
    .await
    .unwrap();
    assert_eq!(edit.status(), 200);
    let body: Value =
        serde_json::from_slice(&to_bytes(edit.into_body(), 65536).await.unwrap()).unwrap();
    assert!(body["data"][0].get("b64_json").is_none());
    assert_eq!(body["data"][0]["url"], "data:image/png;base64,cGl4ZWw");
    let rows:Vec<(String,String,String)>=sqlx::query_as("SELECT endpoint,mode,actual_cost FROM native_usage_history WHERE image_endpoint IS NOT NULL ORDER BY measured_us").fetch_all(&db).await.unwrap();
    assert_eq!(
        rows,
        vec![
            (
                "/v1/images/generations".into(),
                "image".into(),
                "0.25000000".into()
            ),
            (
                "/v1/images/edits".into(),
                "image".into(),
                "0.50000000".into()
            )
        ]
    );
    let (s, history) = api(&app, "GET", "usage", None, user["access_token"].as_str()).await;
    assert_eq!(s, 200);
    let record = &history["data"]["items"][0];
    assert_eq!(record["image_count"], 1);
    assert_eq!(record["image_size"], "2K");
    assert_eq!(record["image_size_source"], "output");
    assert_eq!(record["input_tokens"], 4);
    assert_eq!(record["image_input_tokens"], 4);
    assert_eq!(record["cache_creation_tokens"], 1);
    assert_eq!(record["cache_read_tokens"], 2);
    assert_eq!(record["image_output_tokens"], 3);
    assert_eq!(count.load(Ordering::SeqCst), 2);
    let rule = json!([{"platform":"openai","models":["gpt-image-2"],"billing_mode":"token",
        "input_price":0.01,"output_price":0.07,"image_input_price":0.02,"image_output_price":0.06,
        "cache_read_price":0.003,"image_cache_read_price":0.004,"cache_write_price":0.005}]);
    sqlx::query("UPDATE groups SET admin_config=json_set(admin_config,'$.model_pricing',json(?)) WHERE id=?")
        .bind(rule.to_string()).bind(group).execute(&db).await.unwrap();
    for (id, forced, expected) in [
        ("token-edit", false, "0.26200000"),
        ("count-edit", true, "0.50000000"),
    ] {
        sqlx::query(
            "UPDATE groups SET config=json_set(config,'$.image_count_billing',json(?)) WHERE id=?",
        )
        .bind(if forced { "true" } else { "false" })
        .bind(group)
        .execute(&db)
        .await
        .unwrap();
        let res = send(
            "/images/edits",
            id,
            "multipart/form-data; boundary=fixture",
            form.into(),
        )
        .await
        .unwrap();
        assert_eq!(res.status(), 200);
        let call = res.headers()["x-client-request-id"].to_str().unwrap();
        let (mode, cost): (String, String) =
            sqlx::query_as("SELECT mode,actual_cost FROM native_usage_history WHERE id=?")
                .bind(call)
                .fetch_one(&db)
                .await
                .unwrap();
        assert_eq!(mode, if forced { "image" } else { "token" });
        assert_eq!(cost, expected);
        let (_, history) = api(&app, "GET", "usage", None, user["access_token"].as_str()).await;
        let item = &history["data"]["items"][0];
        assert_eq!(item["billing_mode"], mode);
        if !forced {
            for (field, price) in [
                ("input_cost", 0.01),
                ("image_input_cost", 0.06),
                ("output_cost", 0.0),
                ("image_output_cost", 0.18),
                ("cache_read_cost", 0.007),
                ("cache_creation_cost", 0.005),
            ] {
                assert_eq!(item[field].as_f64(), Some(price), "{field}");
            }
        }
    }
    // Both groups can use the same account. Price and charge the lower-rate
    // subscription until its day window exceeds the cap, then use the wallet group.
    let subscription_group = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO groups(id,name,platform,subscription_type,rate_units,config,admin_config)
        SELECT ?,'Image subscription','openai','subscription',5000,
            json_set(config,'$.image_price_2k',0.6,'$.daily_limit_usd',1),admin_config FROM groups WHERE id=?")
        .bind(&subscription_group).bind(group).execute(&db).await.unwrap();
    sqlx::query(
        "INSERT INTO user_subscriptions(id,user_id,group_id,starts_at_us,expires_at_us,daily_usage)
        VALUES('image-sub','b',?,unixepoch()*1000000,(unixepoch()+86400)*1000000,'1')",
    )
    .bind(&subscription_group)
    .execute(&db)
    .await
    .unwrap();
    let path = format!("admin/api-keys/{}", v["data"]["id"].as_str().unwrap());
    assert_eq!(
        api(
            &app,
            "PUT",
            &path,
            Some(json!({"group_ids":[group,subscription_group]})),
            jwt
        )
        .await
        .0,
        200
    );
    for (id, expected_group, subscription, cost) in [
        ("pool-empty", group, None, "0.50000000"),
        (
            "ranked",
            subscription_group.as_str(),
            Some("image-sub"),
            "0.30000000",
        ),
        ("limit", group, None, "0.50000000"),
    ] {
        if id == "ranked" {
            sqlx::query(
                "INSERT INTO upstream_account_groups(account_id,group_id)
                SELECT id,? FROM upstream_accounts WHERE name='Images'",
            )
            .bind(&subscription_group)
            .execute(&db)
            .await
            .unwrap();
        }
        let response = send(
            "/images/edits",
            id,
            "multipart/form-data; boundary=fixture",
            form.into(),
        )
        .await
        .unwrap();
        assert_eq!(response.status(), 200);
        let receipt = response.headers()["x-client-request-id"].to_str().unwrap();
        let row: (String,Option<String>,String,i64,i64) = sqlx::query_as("SELECT group_id,subscription_id,actual_cost,
            (SELECT count(*) FROM subscription_usage_charges WHERE receipt_id=m.id),
            (SELECT count(*) FROM wallet_usage_debits w WHERE w.key_id=m.key_id AND w.request_tag=m.request_tag)
            FROM native_usage_history m WHERE id=?").bind(receipt).fetch_one(&db).await.unwrap();
        assert_eq!(
            (row.0.as_str(), row.1.as_deref(), row.2.as_str()),
            (expected_group, subscription, cost)
        );
        assert_eq!(
            (row.3, row.4),
            if subscription.is_some() {
                (1, 0)
            } else {
                (0, 1)
            }
        );
    }
    mock.abort();
}

#[tokio::test]
async fn image_backfill_switch_survives_legacy_account_import() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let receipt = api(&app, "POST", "admin/accounts/data", Some(json!({"data":{
        "proxies":[], "accounts":[{"name":"Image import", "type":"apikey", "platform":"openai",
        "credentials":{"api_key":"synthetic-backfill"}, "extra":{"images_url_to_b64_json":true}}]
    }})), jwt).await;
    assert_eq!(receipt.1["data"]["account_created"], 1);
    let id: String =
        sqlx::query_scalar("SELECT id FROM upstream_accounts WHERE name='Image import'")
            .fetch_one(&db)
            .await
            .unwrap();
    let detail = api(&app, "GET", &format!("admin/accounts/{id}"), None, jwt).await;
    assert_eq!(detail.1["data"]["extra"]["images_url_to_b64_json"], true);
}

#[tokio::test]
async fn image_keyword_block_creates_no_charge_and_unban_starts_a_new_window() {
    let uid = "00000000-0000-7000-8000-000000000019";
    let (_dir, app, db) = fixture_with_installation("a", uid, true).await;
    let admin = login(&app, "a").await;
    let user = login(&app, uid).await;
    let jwt = admin["access_token"].as_str();
    let group = "00000000-0000-7000-8000-000000000001";
    sqlx::query("UPDATE groups SET platform='openai',config=json_set(config,'$.allow_image_generation',json('true')) WHERE id=?").bind(group).execute(&db).await.unwrap();
    sqlx::query("UPDATE wallet_balances SET recharge_balance='5.00000000' WHERE user_id=?")
        .bind(uid)
        .execute(&db)
        .await
        .unwrap();
    let (_, key) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"Moderation","group_id":group})),
        user["access_token"].as_str(),
    )
    .await;
    let credential = key["data"]["key"].as_str().unwrap();
    let (s, v) = api(
        &app,
        "PUT",
        "admin/settings",
        Some(json!({"risk_control_enabled":true})),
        jwt,
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let (s,v)=api(&app,"PUT","admin/risk-control/config",Some(json!({"enabled":true,"mode":"pre_block","keyword_blocking_mode":"keyword_only","blocked_keywords":["synthetic pattern"],"ban_threshold":2,"email_on_hit":false,"sample_rate":0,"block_status":422})),jwt).await;
    assert_eq!(s, 200, "{v}");
    let submit = || {
        app.clone().oneshot(
            Request::post("/images/generations")
                .header("authorization", format!("Bearer {credential}"))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"prompt":"a SYNTHETIC   Pattern","model":"gpt-image-1"}).to_string(),
                ))
                .unwrap(),
        )
    };
    for (i, expected) in [1, 2, 1].into_iter().enumerate() {
        let response = submit().await.unwrap();
        assert_eq!(response.status(), 422);
        let value: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 65536).await.unwrap()).unwrap();
        assert_eq!(value["error"]["type"], "content_policy_violation");
        let metrics = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            loop {
                let (s, v) = api(&app, "GET", "admin/risk-control/status", None, jwt).await;
                assert_eq!(s, 200);
                if v["data"]["processed"].as_u64() == Some(i as u64 + 1) {
                    break v;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(metrics["data"]["pre_block_blocked"], i + 1);
        assert_eq!(metrics["data"]["enqueued"], i + 1);
        let (s, v) = api(
            &app,
            "GET",
            "admin/risk-control/logs?result=block&page_size=1",
            None,
            jwt,
        )
        .await;
        assert_eq!(s, 200);
        let item = &v["data"]["items"][0];
        assert_eq!(item["violation_count"], expected);
        assert_eq!(item["matched_keyword"], "synthetic pattern");
        assert_eq!(item["auto_banned"], expected == 2);
        if expected == 2 {
            assert_eq!(item["user_status"], "disabled");
            assert_eq!(
                api(
                    &app,
                    "POST",
                    &format!("admin/risk-control/users/{uid}/unban"),
                    None,
                    jwt
                )
                .await
                .0,
                200
            );
        }
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM message_calls")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    let balance: String =
        sqlx::query_scalar("SELECT recharge_balance FROM wallet_balances WHERE user_id=?")
            .bind(uid)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(balance, "5.00000000");
}

#[tokio::test]
async fn moderation_status_and_hash_management_share_the_same_set() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let status_path = "admin/risk-control/status";
    let hash = "da".repeat(32);
    for value in [&hash, &"01".repeat(32)] {
        sqlx::query("INSERT INTO content_moderation_hashes(input_hash) VALUES(?)")
            .bind(value)
            .execute(&db)
            .await
            .unwrap();
    }
    let status = api(&app, "GET", status_path, None, jwt).await;
    assert_eq!(status.0, 200);
    assert_eq!(status.1["data"]["flagged_hash_count"], 2);
    for deleted in [true, false] {
        let (s, v) = api(
            &app,
            "DELETE",
            "admin/risk-control/hashes",
            Some(json!({"input_hash":hash.to_uppercase()})),
            jwt,
        )
        .await;
        assert_eq!(s, 200);
        assert_eq!(v["data"], json!({"input_hash":hash,"deleted":deleted}));
    }
    assert_eq!(
        api(
            &app,
            "DELETE",
            "admin/risk-control/hashes",
            Some(json!({"input_hash":"invalid"})),
            jwt
        )
        .await
        .1["reason"],
        "INVALID_CONTENT_MODERATION_HASH"
    );
    for remaining in [1, 0] {
        assert_eq!(
            api(&app, "DELETE", "admin/risk-control/hashes/all", None, jwt)
                .await
                .1["data"]["deleted"],
            remaining
        );
    }
    assert_eq!(
        api(&app, "GET", status_path, None, jwt).await.1["data"]["flagged_hash_count"],
        0
    );
}

#[tokio::test]
async fn moderation_provider_health_and_image_hash_precheck() {
    let (_dir, app, db) = native_fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let calls = Arc::new(AtomicUsize::new(0));
    let tally = calls.clone();
    let provider = move |headers: axum::http::HeaderMap, axum::Json(body): axum::Json<Value>| {
        let calls = tally.clone();
        async move {
            calls.fetch_add(1, Ordering::SeqCst);
            if headers["authorization"] == "Bearer synthetic-invalid" {
                return (
                    axum::http::StatusCode::UNAUTHORIZED,
                    axum::Json(json!({"credential":"private-echo"})),
                );
            }
            assert_eq!(headers["authorization"], "Bearer synthetic-working");
            assert_eq!(body["model"], "omni-moderation-latest");
            (
                axum::http::StatusCode::OK,
                axum::Json(
                    json!({"model":"fixture","results":[{"flagged":false,"category_scores":{"hate":0.8}}]}),
                ),
            )
        }
    };
    let mock = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new().route("/v1/moderations", axum::routing::post(provider)),
        )
        .await
        .unwrap();
    });
    let (s, v) = api(
        &app,
        "PUT",
        "admin/settings",
        Some(json!({"risk_control_enabled":true})),
        jwt,
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let (s,v)=api(&app,"PUT","admin/risk-control/config",Some(json!({"enabled":true,"pre_hash_check_enabled":true,
        "email_on_hit":false,"auto_ban_enabled":false,"base_url":origin,"api_keys":["synthetic-invalid","synthetic-working"]})),jwt).await;
    assert_eq!(s, 200, "{v}");
    let (s, v) = api(
        &app,
        "POST",
        "admin/risk-control/api-keys/test",
        Some(json!({})),
        jwt,
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["data"]["items"][0]["status"], "frozen");
    assert!(!v.to_string().contains("private-echo"));
    assert_eq!(v["data"]["audit_result"]["flagged"], true);
    assert_eq!(v["data"]["items"][1]["status"], "ok");
    let group = "00000000-0000-7000-8000-000000000001";
    sqlx::query("UPDATE groups SET platform='openai',config=json_set(config,'$.allow_image_generation',json('true')) WHERE id=?").bind(group).execute(&db).await.unwrap();
    sqlx::query("UPDATE wallet_balances SET recharge_balance='5.00000000' WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    let (_, v) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"Media","group_id":group})),
        user["access_token"].as_str(),
    )
    .await;
    let key = v["data"]["key"].as_str().unwrap();
    let submit = || {
        app.clone().oneshot(
            Request::post("/v1/images/edits")
                .header("authorization", format!("Bearer {key}"))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"model":"gpt-image-1","prompt":"synthetic",
        "images":[{"image_url":"data:image/png;base64,YQ=="}]})
                    .to_string(),
                ))
                .unwrap(),
        )
    };
    assert_eq!(submit().await.unwrap().status(), 403);
    let stats = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let (_, v) = api(&app, "GET", "admin/risk-control/status", None, jwt).await;
            if v["data"]["flagged_hash_count"] == 1 {
                break v["data"].clone();
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(stats["pre_block_api_key_total_calls"], 1);
    assert_eq!(stats["pre_block_api_key_available_count"], 1);
    assert_eq!(stats["pre_block_blocked"], 1);
    let response = submit().await.unwrap();
    assert_eq!(response.status(), 403);
    let body: Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 65536).await.unwrap()).unwrap();
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("hash: ")
    );
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    mock.abort();
}

#[tokio::test]
async fn text_gateway_applies_the_same_keyword_before_dispatch() {
    let uid = "00000000-0000-7000-8000-000000000019";
    let (dir, _, db) = fixture_with_installation("a", uid, true).await;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let app =
        easyapi::router_with_paid_gateway(store.clone(), chrono_tz::UTC, None, "0.000001", true)
            .unwrap();
    let admin = login(&app, "a").await;
    let user = login(&app, uid).await;
    let jwt = admin["access_token"].as_str();
    let group = "00000000-0000-7000-8000-000000000001";
    sqlx::query("UPDATE wallet_balances SET recharge_balance='5.00000000' WHERE user_id=?")
        .bind(uid)
        .execute(&db)
        .await
        .unwrap();
    let (_, k) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"Moderation","group_id":group})),
        user["access_token"].as_str(),
    )
    .await;
    let key = k["data"]["key"].as_str().unwrap();
    assert_eq!(
        api(
            &app,
            "PUT",
            "admin/settings",
            Some(json!({"risk_control_enabled":true})),
            jwt
        )
        .await
        .0,
        200
    );
    assert_eq!(api(&app,"PUT","admin/risk-control/config",Some(json!({"enabled":true,"mode":"pre_block","keyword_blocking_mode":"keyword_only","blocked_keywords":["synthetic flag"],"block_status":422,"auto_ban_enabled":false,"email_on_hit":false})),jwt).await.0,200);
    sqlx::query("UPDATE groups SET config=json_set(config,'$.allow_messages_dispatch',json('true')) WHERE id=?")
        .bind(group).execute(&db).await.unwrap();
    let messages = json!([{"role":"user","content":"synthetic flag"}]);
    for (path, doc, expected) in [
        (
            "/v1/chat/completions",
            json!({"model":"gpt-4.1-mini","messages":messages}),
            "content_policy_violation",
        ),
        (
            "/responses/compact",
            json!({"model":"gpt-4.1-mini","input":"synthetic flag"}),
            "content_policy_violation",
        ),
        (
            "/v1/responses",
            json!({"model":"gpt-4.1-mini","input":"synthetic flag","previous_response_id":"msg_old"}),
            "invalid_request_error",
        ),
        (
            "/v1/messages",
            json!({"model":"claude-test","messages":messages,"max_tokens":5}),
            "content_policy_violation",
        ),
        (
            "/v1/messages/count_tokens",
            json!({"model":"claude-test","messages":messages}),
            "api_error",
        ),
    ] {
        let res = app
            .clone()
            .oneshot(
                Request::post(path)
                    .header("x-api-key", key)
                    .header("content-type", "application/json")
                    .body(Body::from(doc.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = res.status();
        let value: Value =
            serde_json::from_slice(&to_bytes(res.into_body(), 65536).await.unwrap()).unwrap();
        assert_eq!(value["error"]["type"], expected, "{path}: {value}");
        if expected == "content_policy_violation" {
            assert_eq!(status, 422);
            assert_eq!(
                value.get("type").and_then(Value::as_str),
                (path == "/v1/messages").then_some("error")
            );
        }
    }
    store.drain_moderation_events().await;
    let endpoints: Vec<String> =
        sqlx::query_scalar("SELECT endpoint FROM content_moderation_logs ORDER BY endpoint")
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(
        endpoints,
        [
            "/v1/chat/completions",
            "/v1/messages",
            "/v1/responses/compact"
        ]
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM message_calls")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>(
            "SELECT recharge_balance FROM wallet_balances WHERE user_id=?"
        )
        .bind(uid)
        .fetch_one(&db)
        .await
        .unwrap(),
        "5.00000000"
    );
}

#[tokio::test]
async fn definitive_image_failover_settles_once_and_ambiguous_success_blocks_replay() {
    use axum::response::IntoResponse;
    use http_body_util::BodyExt;
    if private_price_cache_with_env(&[("GATEWAY_IMAGE_NONSTREAM_KEEPALIVE_INTERVAL", "5")])
        .is_none()
    {
        return;
    }
    let (dir, _, db) = native_fixture().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let reject_first = Arc::new(tokio::sync::Notify::new());
    let replacement = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let provider = {
        let reject_first = reject_first.clone();
        let replacement = replacement.clone();
        let release = release.clone();
        let seen = seen.clone();
        move |req: Request<Body>| {
            let reject_first = reject_first.clone();
            let replacement = replacement.clone();
            let release = release.clone();
            let seen = seen.clone();
            async move {
                let credential = req.headers()["authorization"].clone();
                let req: Value =
                    serde_json::from_slice(&to_bytes(req.into_body(), 65536).await.unwrap())
                        .unwrap();
                let count = {
                    let mut seen = seen.lock().unwrap();
                    seen.push(credential);
                    seen.len()
                };
                if count == 1 && req["prompt"] == "recover" {
                    reject_first.notified().await;
                }
                if count == 2 && req["prompt"] == "recover" {
                    replacement.notify_one();
                    release.notified().await;
                }
                let (status, body) = match (req["prompt"].as_str(), count) {
                    (Some("recover"), 1) => (401, json!({"error":{"message":"Invalid API key"}})),
                    (Some("recover"), 2) => (
                        200,
                        json!({"data":[{"b64_json":"cGl4ZWw=","size":"1024x1024"}],"usage":{"input_tokens":2,"output_tokens":1}}),
                    ),
                    (Some("declined"), _) => (
                        422,
                        json!({"error":{"type":"invalid_request_error","code":"bad_image_field",
                        "param":"quality","message":"Unsupported option"},"unrelated":"private-fixture"}),
                    ),
                    (Some("uncertain"), _) => {
                        let failed = futures_util::stream::once(async {
                            Err::<axum::body::Bytes, _>(std::io::Error::other(
                                "synthetic interrupted response",
                            ))
                        });
                        return axum::http::Response::new(Body::from_stream(failed));
                    }
                    _ => panic!("unexpected mock request"),
                };
                (
                    axum::http::StatusCode::from_u16(status).unwrap(),
                    [("x-request-id", "req-image-fixture")],
                    axum::Json(body),
                )
                    .into_response()
            }
        }
    };
    let mock = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new().route("/v1/images/generations", axum::routing::post(provider)),
        )
        .await
        .unwrap();
    });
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
        easyapi::OpenAiWsConfig::new(false, 2, Some(&origin)).unwrap(),
    )
    .unwrap();
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let group = "00000000-0000-7000-8000-000000000001";
    sqlx::query("UPDATE groups SET platform='openai',rate_units=10000,config=json_set(config,'$.allow_image_generation',json('true'),'$.image_price_1k',0.25) WHERE id=?")
        .bind(group).execute(&db).await.unwrap();
    sqlx::query("UPDATE wallet_balances SET recharge_balance='5.00000000' WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE users SET concurrency=4,rpm_limit=100 WHERE id='b'")
        .execute(&db)
        .await
        .unwrap();
    for name in ["fixture-one", "fixture-two"] {
        let (status,_)=api(&app,"POST","admin/accounts",Some(json!({"name":name,"concurrency":2,"type":"apikey","platform":"openai","group_ids":[group],"credentials":{"base_url":origin,"api_key":name}})),admin["access_token"].as_str()).await;
        assert_eq!(status, 200);
    }
    let (_, v) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"image-failure","group_id":group})),
        user["access_token"].as_str(),
    )
    .await;
    let key = v["data"]["key"].as_str().unwrap();
    let send = |id: &str, prompt: &str| {
        app.clone().oneshot(
            Request::post("/images/generations")
                .header("authorization", format!("Bearer {key}"))
                .header("idempotency-key", id)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"model":"gpt-image-1","size":"1024x1024","prompt":prompt}).to_string(),
                ))
                .unwrap(),
        )
    };
    let first = tokio::time::timeout(
        std::time::Duration::from_secs(15),
        send("image-switch", "recover"),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(first.status(), 200);
    assert_eq!(first.headers()["cache-control"], "no-cache");
    assert_eq!(first.headers()["x-accel-buffering"], "no");
    assert_eq!(
        first.headers()["content-type"],
        "application/json; charset=utf-8"
    );
    let mut body = first.into_body();
    let prefix = body.frame().await.unwrap().unwrap().into_data().unwrap();
    assert_eq!(prefix.as_ref(), b" \n");
    reject_first.notify_one();
    tokio::time::timeout(std::time::Duration::from_secs(5), replacement.notified())
        .await
        .unwrap();
    let requests: i64 =
        sqlx::query_scalar("SELECT requests FROM gateway_rpm WHERE user_id='b' AND scope=''")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(requests, 1);
    let duplicate = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        send("image-switch", "recover"),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(duplicate.status(), 409);
    release.notify_one();
    let tail = tokio::time::timeout(std::time::Duration::from_secs(10), to_bytes(body, 65536))
        .await
        .unwrap()
        .unwrap();
    let doc: Value = serde_json::from_slice(&[prefix.as_ref(), tail.as_ref()].concat()).unwrap();
    assert_eq!(doc["data"][0]["b64_json"], "cGl4ZWw=");
    assert_eq!(send("image-switch", "recover").await.unwrap().status(), 409);
    {
        let sent = seen.lock().unwrap();
        assert_eq!(sent.len(), 2);
        assert_ne!(sent[0], sent[1]);
    }
    let rejected = send("image-declined", "declined").await.unwrap();
    assert_eq!(rejected.status(), 422);
    let body: Value =
        serde_json::from_slice(&to_bytes(rejected.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(
        body,
        json!({"error":{"type":"invalid_request_error","message":"Unsupported option","param":"quality","code":"bad_image_field"}})
    );
    let history:String=sqlx::query_scalar("SELECT ops_context FROM user_error_events WHERE endpoint='/v1/images/generations' AND upstream_status_code=422")
        .fetch_one(&db).await.unwrap();
    assert!(history.contains("req-image-fixture") && !history.contains("private-fixture"));
    assert_eq!(
        send("image-declined", "uncertain").await.unwrap().status(),
        502
    );
    assert_eq!(
        send("image-declined", "uncertain").await.unwrap().status(),
        409
    );
    assert_eq!(seen.lock().unwrap().len(), 4);
    let states: Vec<String> = sqlx::query_scalar(
        "SELECT state FROM message_calls WHERE image_endpoint IS NOT NULL ORDER BY state",
    )
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(states, ["sending", "settled"]);
    mock.abort();
}

#[tokio::test]
async fn api_key_image_stream_drains_and_settles_completed_images_once() {
    use axum::response::IntoResponse;
    use http_body_util::BodyExt;
    let (dir, _, db) = native_fixture().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let release = Arc::new(tokio::sync::Notify::new());
    const PREVIEW: &str = ": start\r\n\r\nevent: preview\r\ndata: {\"type\":\"image_generation.partial_image\",\"b64_json\":\"preview\"}\r\n\r\n";
    const DONE: &str = "data: {\"type\":\"image_generation.completed\",\r\ndata: \"id\":\"a\",\"b64_json\":\"pixel\",\"size\":\"2K\"}\r\n\r\n";
    const JSON_IMAGE: &str =
        r#"{"data":[{"url":"synthetic-a","size":"2K"},{"url":"synthetic-b","size":"2K"}]}"#;
    let gate = release.clone();
    let provider = move |axum::Json(request): axum::Json<Value>| {
        let gate = gate.clone();
        async move {
            assert_eq!(request["stream"], true);
            let scenario = request["prompt"].as_str().unwrap().to_owned();
            if matches!(scenario.as_str(), "json" | "raw-json") {
                let mime = if scenario == "json" {
                    "application/json"
                } else {
                    "text/event-stream"
                };
                return ([("content-type", mime)], JSON_IMAGE).into_response();
            }
            let stream = futures_util::stream::unfold(
                (0, gate, scenario),
                |(n, gate, scenario)| async move {
                    let frame = match (n, scenario.as_str()) {
                        (0, "partial") => Ok(DONE),
                        (0, _) => Ok(PREVIEW),
                        (1, "partial" | "empty") => {
                            gate.notified().await;
                            Err(std::io::Error::other("synthetic interruption"))
                        }
                        (1, _) => {
                            gate.notified().await;
                            Ok(DONE)
                        }
                        (2, _) => Ok(DONE),
                        _ => return None,
                    };
                    Some((frame, (n + 1, gate, scenario)))
                },
            );
            (
                [(
                    "content-type",
                    "text/event-stream; upstream=synthetic-stream",
                )],
                Body::from_stream(stream),
            )
                .into_response()
        }
    };
    let mock = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new().route("/v1/images/generations", axum::routing::post(provider)),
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
        false,
        easyapi::OpenAiWsConfig::new(false, 2, Some(&origin)).unwrap(),
    )
    .unwrap();
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let group = "00000000-0000-7000-8000-000000000001";
    // No active group or channel price. The default 2K price is 0.134 * 1.5.
    // image_price_2k was retired, so this fixture must not depend on it.
    const ONE_IMAGE: &str = "0.20100000";
    const TWO_IMAGES: &str = "0.40200000";
    sqlx::query("UPDATE groups SET platform='openai',rate_units=10000,config=json_set(config,'$.allow_image_generation',json('true')) WHERE id=?").bind(group).execute(&db).await.unwrap();
    sqlx::query("UPDATE wallet_balances SET recharge_balance='5.00000000' WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    let (s,v)=api(&app,"POST","admin/accounts",Some(json!({"name":"stream","type":"apikey","platform":"openai","group_ids":[group],"credentials":{"base_url":origin,"api_key":"synthetic-stream"}})),admin["access_token"].as_str()).await;
    assert_eq!(s, 200, "{v}");
    let (_, v) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"stream","group_id":group})),
        user["access_token"].as_str(),
    )
    .await;
    let key = v["data"]["key"].as_str().unwrap();
    let send = |scenario: &str| {
        app.clone().oneshot(
            Request::post("/v1/images/generations")
                .header("authorization", format!("Bearer {key}"))
                .header("idempotency-key", scenario)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"model":"gpt-image-1","prompt":scenario,"stream":true}).to_string(),
                ))
                .unwrap(),
        )
    };
    let response = send("drain").await.unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(response.headers()["content-type"], "text/event-stream");
    let id = response.headers()["x-client-request-id"]
        .to_str()
        .unwrap()
        .to_owned();
    let mut body = response.into_body();
    let mut preview = Vec::new();
    while preview.len() < PREVIEW.len() {
        preview.extend(body.frame().await.unwrap().unwrap().into_data().unwrap());
    }
    assert_eq!(preview, PREVIEW.as_bytes());
    drop(body);
    release.notify_one();
    tokio::time::timeout(std::time::Duration::from_secs(5),async {
        loop {
            let row:Option<(String,i64,i64,String)>=sqlx::query_as("SELECT kind,json_extract(image_output,'$.count'),first_token_ms,actual_cost FROM native_usage_history WHERE id=?").bind(&id).fetch_optional(&db).await.unwrap();
            if let Some((kind,count,first,cost))=row {
                assert_eq!((kind.as_str(),count,cost.as_str()),("stream",1,ONE_IMAGE));
                assert!(first>=0);
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }).await.unwrap();
    assert_eq!(send("drain").await.unwrap().status(), 409);
    for scenario in ["json", "raw-json", "partial", "empty"] {
        let response = send(scenario).await.unwrap();
        assert_eq!(response.status(), 200);
        let id = response.headers()["x-client-request-id"]
            .to_str()
            .unwrap()
            .to_owned();
        let mut body = response.into_body();
        if matches!(scenario, "partial" | "empty") {
            let first = body.frame().await.unwrap().unwrap().into_data().unwrap();
            assert!(!first.is_empty());
            release.notify_one();
            assert!(to_bytes(body, 65536).await.is_err());
        } else {
            assert_eq!(
                to_bytes(body, 65536).await.unwrap().as_ref(),
                JSON_IMAGE.as_bytes()
            );
        }
        let row:(String,Option<i64>,Option<String>,i64)=sqlx::query_as(
            "SELECT state,json_extract(image_output,'$.count'),actual_cost,responses_http_stream FROM message_calls WHERE id=?"
        ).bind(&id).fetch_one(&db).await.unwrap();
        assert_eq!(row.3, 1);
        match scenario {
            "empty" => assert_eq!(
                (row.0.as_str(), row.1, row.2.as_deref()),
                ("sending", None, None)
            ),
            "partial" => assert_eq!(
                (row.0.as_str(), row.1, row.2.as_deref()),
                ("settled", Some(1), Some(ONE_IMAGE))
            ),
            _ => assert_eq!(
                (row.0.as_str(), row.1, row.2.as_deref()),
                ("settled", Some(2), Some(TWO_IMAGES))
            ),
        }
        assert_eq!(send(scenario).await.unwrap().status(), 409);
    }
    mock.abort();
}

#[tokio::test]
async fn image_task_owner_can_poll_and_cancel_after_storage_is_disabled() {
    let (_dir, app, db) = native_fixture().await;
    let user = login(&app, "b").await;
    let jwt = user["access_token"].as_str();
    let group = "00000000-0000-7000-8000-000000000001";
    sqlx::query("UPDATE groups SET platform='openai',config=json_set(config,'$.allow_image_generation',json('true')) WHERE id=?").bind(group).execute(&db).await.unwrap();
    sqlx::query("UPDATE wallet_balances SET recharge_balance='5.00000000' WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    let create_key = |name| {
        api(
            &app,
            "POST",
            "keys",
            Some(json!({"name":name,"group_id":group})),
            jwt,
        )
    };
    let (status, owner) = create_key("task owner").await;
    assert_eq!(status, 200);
    let (status, other) = create_key("second key of same user").await;
    assert_eq!(status, 200);
    let owner_key = owner["data"]["key"].as_str().unwrap();
    let other_key = other["data"]["key"].as_str().unwrap();
    let send = |method: &str, path: &str, key: &str| {
        app.clone().oneshot(
            Request::builder()
                .method(method)
                .uri(path)
                .header("authorization", format!("Bearer {key}"))
                .body(Body::empty())
                .unwrap(),
        )
    };
    let disabled = send("POST", "/v1/images/generations/async", owner_key)
        .await
        .unwrap();
    assert_eq!(disabled.status(), 404);
    let error: Value =
        serde_json::from_slice(&to_bytes(disabled.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(error["error"]["code"], "not_found_error");

    // Keep the row queued beyond this check to make the cancellation race deterministic.
    let id = "imgtask_00000000000000000000000000000001";
    sqlx::query("INSERT INTO image_tasks(id,user_id,key_id,platform,endpoint,content_type,payload_key,due)
                 VALUES(?,'b',?,'openai','generations','application/json','synthetic-request',unixepoch()+3600)")
        .bind(id).bind(owner["data"]["id"].as_str().unwrap()).execute(&db).await.unwrap();
    let path = format!("/images/tasks/{id}");
    sqlx::query("UPDATE wallet_balances SET recharge_balance='0.00000000',bonus_balance='0.00000000' WHERE user_id='b'")
        .execute(&db).await.unwrap();
    let poll = send("GET", &path, owner_key).await.unwrap();
    assert_eq!(poll.status(), 200);
    assert_eq!(poll.headers()["retry-after"], "3");
    for method in ["GET", "DELETE"] {
        let denied = send(method, &path, other_key).await.unwrap();
        assert_eq!(denied.status(), 404);
    }
    let cancellation = send("DELETE", &path, owner_key).await.unwrap();
    let doc: Value =
        serde_json::from_slice(&to_bytes(cancellation.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(doc["status"], "canceled");
    assert_eq!(doc["http_status"], 409);
    assert_eq!(doc["error"]["type"], "canceled");
    assert!(doc.get("key_id").is_none());
    assert!(doc.get("payload_key").is_none());
    let terminal = send("GET", &format!("/v1/images/tasks/{id}"), owner_key)
        .await
        .unwrap();
    assert_eq!(terminal.status(), 200);
    assert!(!terminal.headers().contains_key("retry-after"));
    assert_eq!(
        send("DELETE", &path, owner_key).await.unwrap().status(),
        204
    );
    assert_eq!(send("GET", &path, owner_key).await.unwrap().status(), 404);

    sqlx::query("UPDATE wallet_balances SET recharge_balance='5.00000000' WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    // A detached retry can still read its in-process body when the uploader is disabled.
    // Revoke image generation to verify that the worker rechecks permission on both runs.
    sqlx::query("UPDATE groups SET config=json_set(config,'$.allow_image_generation',json('false')) WHERE id=?")
        .bind(group).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO image_tasks(id,user_id,key_id,platform,endpoint,content_type,payload_key,status)
        VALUES(?,'b',?,'openai','generations','application/json','synthetic-missing-request','failed')")
        .bind(id).bind(owner["data"]["id"].as_str().unwrap()).execute(&db).await.unwrap();
    let retry = format!("{path}/retry");
    assert_eq!(send("POST", &retry, other_key).await.unwrap().status(), 404);
    assert_eq!(send("POST", &retry, owner_key).await.unwrap().status(), 503);
    for generation in 1..=2 {
        let response = if generation == 1 {
            app.clone()
                .oneshot(
                    Request::post(&retry)
                        .header("authorization", format!("Bearer {owner_key}"))
                        .header("content-type", "application/json")
                        .body(Body::from(r#"{"model":"gpt-image-1","prompt":"fixture"}"#))
                        .unwrap(),
                )
                .await
                .unwrap()
        } else {
            send("POST", &retry, owner_key).await.unwrap()
        };
        assert_eq!(response.status(), 202);
        assert_eq!(response.headers()["location"], path.as_str());
        let ack: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
        assert_eq!(ack["id"], id);
        assert_eq!(ack["status"], "queued");
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            loop {
                let (state, code): (String, Option<i64>) = sqlx::query_as(
                    "SELECT status,http_status FROM image_tasks WHERE id=? AND generation=?",
                )
                .bind(id)
                .bind(generation)
                .fetch_one(&db)
                .await
                .unwrap();
                if state == "failed" {
                    assert_eq!(code, Some(403));
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
    }
    assert_eq!(
        send("DELETE", &path, owner_key).await.unwrap().status(),
        204
    );
}

#[tokio::test]
async fn simple_image_recovery_uses_the_admitted_key_window_policy() {
    const CASE: &str = "EASYAPI_SIMPLE_IMAGE_FIXTURE";
    let Ok(mode) = std::env::var(CASE) else {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config.yaml");
        std::fs::write(&config, "run_mode: simple\n").unwrap();
        for mode in ["true", "false"] {
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "images::simple_image_recovery_uses_the_admitted_key_window_policy",
                ])
                .env(CASE, mode)
                .env("CONFIG_FILE", &config)
                .env_remove("RUN_MODE")
                .env("SIMPLE_MODE_KEY_RATE_LIMIT_ENABLED", mode)
                .status()
                .unwrap();
            assert!(result.success());
        }
        return;
    };
    let (dir, app, db) = native_fixture().await;
    let group = "00000000-0000-7000-8000-000000000001";
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let provider = Router::new().route(
            "/v1/images/generations",
            axum::routing::post(|| async {
                axum::Json(json!({"data":[{"b64_json":"cGl4ZWw=","size":"1024x1024"}]}))
            }),
        );
        let provider = provider.route(
            "/v1/responses/input_tokens",
            axum::routing::post(|| async { axum::Json(json!({"input_tokens":17})) }),
        );
        axum::serve(listener, provider).await.unwrap();
    });
    sqlx::query("UPDATE groups SET platform='openai',rate_units=10000,config=json_set(config,
        '$.allow_messages_dispatch',json('true'),'$.allow_image_generation',json('true'),'$.image_count_billing',json('true'),'$.image_price_1k',0.25) WHERE id=?")
        .bind(group).execute(&db).await.unwrap();
    let provider_group = "00000000-0000-7000-8000-000000000050";
    sqlx::query("INSERT INTO groups(id,name,platform) VALUES(?,'Image provider pool','openai')")
        .bind(provider_group)
        .execute(&db)
        .await
        .unwrap();
    let (status, _) = api(
        &app,
        "POST",
        "admin/accounts",
        Some(json!({
            "name":"images","type":"apikey","platform":"openai","group_ids":[provider_group],
            "credentials":{"base_url":origin,"api_key":"synthetic-image"},
            "extra":{"openai_image_size_tiers":["1K"]}
        })),
        admin["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200);
    let (status, key) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"window","group_id":group,"rate_limit_5h":0.25,"quota":1})),
        member["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200);
    let token = key["data"]["key"].as_str().unwrap();
    let database = dir.path().join("app.sqlite");
    let store = easyapi::Store::open(&database)
        .await
        .unwrap()
        .with_legacy_gemini_config()
        .unwrap();
    let gateway = easyapi::router_with_transports(
        store,
        chrono_tz::UTC,
        None,
        "1",
        false,
        easyapi::OpenAiWsConfig::new(false, 2, Some(&origin)).unwrap(),
    )
    .unwrap();
    let submit = |gateway: &Router, id, size: &str| {
        gateway.clone().oneshot(
            Request::post("/v1/images/generations")
                .header("x-api-key", token)
                .header("content-type", "application/json")
                .header("idempotency-key", id)
                .body(Body::from(
                    json!({"model":"gpt-image-1","prompt":"fixture","size":size}).to_string(),
                ))
                .unwrap(),
        )
    };
    let standard = easyapi::router_with_transports(
        easyapi::Store::open(&database).await.unwrap(),
        chrono_tz::UTC,
        None,
        "1",
        false,
        easyapi::OpenAiWsConfig::new(false, 2, Some(&origin)).unwrap(),
    )
    .unwrap();
    sqlx::query("UPDATE wallet_balances SET recharge_balance='2.00000000',bonus_balance='0.00000000' WHERE user_id='b'")
        .execute(&db).await.unwrap();
    assert_eq!(
        submit(&standard, "standard", "1024x1024")
            .await
            .unwrap()
            .status(),
        503
    );
    sqlx::query("UPDATE wallet_balances SET recharge_balance='0.00000000' WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE users SET rpm_limit=1 WHERE id='b'")
        .execute(&db)
        .await
        .unwrap();
    let text = r#"{"model":"gpt-4.1","messages":[{"role":"user","content":"count"}]}"#;
    assert_eq!(
        super::count_tokens::count(&gateway, token, text).await,
        (200, json!({"input_tokens":17}))
    );
    let rejected = submit(&gateway, "large", "3840x2160").await.unwrap();
    assert_eq!(rejected.status(), 400);
    let body: Value =
        serde_json::from_slice(&to_bytes(rejected.into_body(), 65536).await.unwrap()).unwrap();
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("4K tier")
    );
    let send = |id| submit(&gateway, id, "1024x1024");
    sqlx::query("CREATE TRIGGER interrupt_simple_image BEFORE INSERT ON usage_cost_events BEGIN SELECT RAISE(ABORT,'fixture'); END")
        .execute(&db).await.unwrap();
    assert_eq!(send("first").await.unwrap().status(), 500);
    sqlx::query("DROP TRIGGER interrupt_simple_image")
        .execute(&db)
        .await
        .unwrap();
    // Recovery runs with the default standard configuration.
    let reopened = easyapi::Store::open(&database).await.unwrap();
    for _ in 0..2 {
        easyapi::recover_message_charges(&reopened).await.unwrap();
        let (cost, window, quota, debits, wallet): (String, String, String, i64, String) = sqlx::query_as(
            "SELECT m.actual_cost,k.usage_5h,k.quota_used,(SELECT count(*) FROM wallet_usage_debits),
                w.recharge_balance FROM native_usage_history m JOIN personal_keys k ON k.id=m.key_id
                JOIN wallet_balances w ON w.user_id=k.user_id WHERE m.media_simple=1 AND m.group_id=? AND m.account_id IN (SELECT account_id FROM upstream_account_groups WHERE group_id=?)"
        ).bind(group).bind(provider_group).fetch_one(&db).await.unwrap();
        assert_eq!(cost, "0.25000000");
        assert_eq!(
            easyapi::usage_cost_e10(&window),
            Some(if mode == "true" { 2_500_000_000 } else { 0 })
        );
        assert_eq!(easyapi::usage_cost_e10(&quota), Some(0));
        assert_eq!((debits, wallet.as_str()), (0, "0.00000000"));
    }
    assert_eq!(
        send("second").await.unwrap().status(),
        if mode == "true" { 429 } else { 200 }
    );
    // A full window can remain from an earlier deployment even when enforcement is disabled.
    sqlx::query("UPDATE personal_keys SET usage_5h='0.25000000',window_5h_us=unixepoch()*1000000 WHERE id=?")
        .bind(key["data"]["id"].as_str().unwrap()).execute(&db).await.unwrap();
    assert_eq!(
        super::count_tokens::count(&gateway, token, text).await.0,
        if mode == "true" { 429 } else { 200 }
    );
    sqlx::query("UPDATE groups SET platform='grok' WHERE id=?")
        .bind(group)
        .execute(&db)
        .await
        .unwrap();
    let grok = r#"{"model":"grok-4","messages":[]}"#;
    let (status, denied) = super::count_tokens::count(&gateway, token, grok).await;
    assert_eq!(status, 403);
    assert_eq!(denied["code"], "GROUP_DISABLED");
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM gateway_rpm WHERE user_id='b'")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    server.abort();
}

#[tokio::test]
async fn image_routing_respects_size_passes_and_explicit_session_across_endpoints() {
    let (dir, _, db) = native_fixture().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let provider =
        || async { axum::Json(json!({"data":[{"b64_json":"cGl4ZWw=","size":"1536x1024"}]})) };
    let mock = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new()
                .route("/v1/images/generations", axum::routing::post(provider))
                .route("/v1/images/edits", axum::routing::post(provider)),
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
    let jwt = admin["access_token"].as_str();
    let group = "00000000-0000-7000-8000-000000000001";
    sqlx::query(
        "UPDATE groups SET platform='openai',rate_units=10000,config=json_set(config,
        '$.allow_image_generation',json('true'),'$.image_price_2k',0.25) WHERE id=?",
    )
    .bind(group)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("UPDATE wallet_balances SET recharge_balance='5.00000000' WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    for (name, priority, rate, tiers) in [
        ("image-full", 90, 0, json!([])),
        ("image-2k", 1, 2, json!(["2K"])),
    ] {
        let (status, result) = api(&app,"POST","admin/accounts",Some(json!({"name":name,"platform":"openai","type":"apikey",
            "concurrency":2,"priority":priority,"rate_multiplier":rate,"group_ids":[group],
            "extra":{"openai_image_size_tiers":tiers},"credentials":{"base_url":origin,"api_key":name}})),jwt).await;
        assert_eq!(status, 200, "{result}");
    }
    let (status, key) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"image-routing","group_id":group})),
        user["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200);
    let key = key["data"]["key"].as_str().unwrap();
    let (status, saved) = api(&app,"PUT","admin/settings",Some(json!({"openai_advanced_scheduler_enabled":true,
        "openai_advanced_scheduler_lb_top_k":"1","openai_advanced_scheduler_weight_upstream_cost":"20"})),jwt).await;
    assert_eq!(status, 200, "{saved}");
    let check = async |id: &str,
                       path: &str,
                       size: &str,
                       header: Option<&str>,
                       cache: Option<&str>,
                       expected: &str| {
        let mut req = Request::post(path)
            .header("x-api-key", key)
            .header("idempotency-key", id)
            .header("content-type", "application/json");
        if let Some(seed) = header {
            req = req.header("session-id", seed);
        }
        let mut body = json!({"model":"gpt-image-1","size":size,"prompt":"fixture"});
        if let Some(seed) = cache {
            body["prompt_cache_key"] = json!(seed);
        }
        if path.ends_with("edits") {
            body["images"] = json!([{"image_url":"data:image/png;base64,cGl4ZWw="}]);
        }
        let result = app
            .clone()
            .oneshot(req.body(Body::from(body.to_string())).unwrap())
            .await
            .unwrap();
        assert_eq!(result.status(), 200, "{id}");
        let receipt = result.headers()["x-client-request-id"].to_str().unwrap();
        let posted: (String, String) = sqlx::query_as(
            "SELECT a.name,h.actual_cost FROM native_usage_history h
            JOIN upstream_accounts a ON a.id=h.account_id WHERE h.id=? AND h.state='settled'",
        )
        .bind(receipt)
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(posted, (expected.into(), "0.25000000".into()));
    };
    check(
        "seed",
        "/v1/images/generations",
        "1536x1024",
        Some("fixture-session"),
        Some("other"),
        "image-2k",
    )
    .await;
    check(
        "fresh",
        "/images/generations",
        "auto",
        None,
        None,
        "image-full",
    )
    .await;
    check(
        "body-seed",
        "/images/edits",
        "auto",
        None,
        Some("fixture-session"),
        "image-2k",
    )
    .await;
    check(
        "other-seed",
        "/v1/images/edits",
        "auto",
        Some("other"),
        None,
        "image-full",
    )
    .await;
    check(
        "explicit-size",
        "/images/generations",
        "3840x2160",
        Some("fixture-session"),
        None,
        "image-full",
    )
    .await;
    sqlx::query("INSERT INTO account_session_samples(account_id,observed_us,end_us,status)
        SELECT id,unixepoch()*1000000,(unixepoch()+600)*1000000,'allowed' FROM upstream_accounts WHERE name='image-full'")
        .execute(&db).await.unwrap();
    let (status, _) = api(
        &app,
        "PUT",
        "admin/settings",
        Some(json!({"openai_advanced_scheduler_weight_reset":"4"})),
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    check(
        "reset-weight",
        "/v1/images/generations",
        "1536x1024",
        None,
        None,
        "image-full",
    )
    .await;
    let bindings: i64 =
        sqlx::query_scalar("SELECT count(*) FROM openai_search_sessions WHERE group_id=?")
            .bind(group)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(bindings, 2);
    mock.abort();
}
