use super::*;
use axum::{
    Json,
    http::{HeaderMap, StatusCode, Uri},
    response::IntoResponse,
};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[tokio::test]
async fn search_retries_using_first_group_price_and_rejects_duplicate_and_non_openai_calls() {
    if private_price_cache_with_env(&[
        ("GATEWAY_SCHEDULING_LOAD_BATCH_ENABLED", "false"),
        ("GATEWAY_SCHEDULING_STICKY_SESSION_MAX_WAITING", "1"),
        ("GATEWAY_SCHEDULING_STICKY_SESSION_WAIT_TIMEOUT", "30s"),
        ("GATEWAY_SCHEDULING_FALLBACK_MAX_WAITING", "4"),
        ("GATEWAY_SCHEDULING_FALLBACK_WAIT_TIMEOUT", "250ms"),
    ])
    .is_none()
    {
        return;
    }
    let (dir, _, db) = native_fixture().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let attempts = Arc::new(AtomicUsize::new(0));
    let seen = attempts.clone();
    let provider_db = db.clone();
    let entered = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let hold = (entered.clone(), release.clone());
    let endpoint = move |uri: Uri, headers: HeaderMap, Json(body): Json<Value>| {
        let seen = seen.clone();
        let db = provider_db.clone();
        let hold = hold.clone();
        async move {
            seen.fetch_add(1, Ordering::Relaxed);
            assert_eq!(uri.query(), Some("tag=a&tag=b"));
            assert_eq!(body["model"], "mapped-search");
            assert_eq!(body["commands"][0]["q"], "synthetic");
            assert!(
                body.get("prompt_cache_key").is_none()
                    && body.get("prompt_cache_retention").is_none()
            );
            assert!(headers.get("openai-beta").is_none() && headers.get("session_id").is_none());
            if body["affinity_probe"] == true {
                let selected = match headers["authorization"].to_str().unwrap() {
                    "Bearer fixture-missing" => "a",
                    "Bearer fixture-search" => "b",
                    _ => panic!("unexpected search account"),
                };
                if body["hold"] == true {
                    hold.0.notify_one();
                    hold.1.notified().await;
                }
                return Json(json!({"selected":selected})).into_response();
            }
            match headers["authorization"].to_str().unwrap() {
                "Bearer fixture-missing" => {
                    if body["id"] == "first" {
                        sqlx::query("UPDATE groups SET config=json_set(config,'$.web_search_price_per_call',0.5) WHERE platform='openai'")
                        .execute(&db).await.unwrap();
                    }
                    (StatusCode::NOT_FOUND, "tool unavailable").into_response()
                }
                "Bearer fixture-search" if body["id"] == "redirect" => {
                    (StatusCode::TEMPORARY_REDIRECT, "moved").into_response()
                }
                "Bearer fixture-search" => {
                    Json(json!({"output":"found","vendor_extension":7})).into_response()
                }
                _ => panic!("unexpected synthetic credential"),
            }
        }
    };
    let mock = Router::new().route("/vendor/v4/alpha/search", axum::routing::post(endpoint));
    let worker = tokio::spawn(async move { axum::serve(listener, mock).await.unwrap() });
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let router = |store| {
        easyapi::router_with_transports(
            store,
            chrono_tz::UTC,
            None,
            "0.000001",
            false,
            easyapi::OpenAiWsConfig::new(false, 2, Some(&origin)).unwrap(),
        )
        .unwrap()
    };
    let batch_app = router(store.clone());
    let app = router(store.with_legacy_gemini_config().unwrap());
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let group = "00000000-0000-7000-8000-000000000001";
    sqlx::raw_sql("UPDATE groups SET platform='openai',rate_units=10000,config=json_set(config,'$.web_search_price_per_call',0.005); UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='b'").execute(&db).await.unwrap();
    for (priority, token, caps) in [
        (1, "fixture-vector", "embeddings"),
        (2, "fixture-missing", "chat_completions"),
        (30, "fixture-search", "alpha_search"),
    ] {
        let account = json!({
            "name":token,"type":"apikey","platform":"openai","priority":priority,"concurrency":2,
            "group_ids":[group],"extra":{"request_integrity_mode":"observe"},
            "credentials":{"api_key":token,"base_url":format!("{origin}/vendor/v4"),
                "pool_mode":true,"pool_mode_retry_status_codes":[404],"model_mapping":{"alias":"mapped-search","grok-search-route":"mapped-search"},"openai_capabilities":[caps]}
        });
        let (status, _) = api(
            &app,
            "POST",
            "admin/accounts",
            Some(account),
            admin["access_token"].as_str(),
        )
        .await;
        assert_eq!(status, 200);
    }
    let (_, key) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"search","group_id":group})),
        user["access_token"].as_str(),
    )
    .await;
    let send = |path: &str, id: &str| {
        let body = json!({"id":id,"model":"alias","commands":[{"q":"synthetic"}],
            "prompt_cache_key":"fixture","prompt_cache_retention":"fixture"});
        let request = Request::post(format!("{path}?tag=a&tag=b"))
            .header("x-api-key", key["data"]["key"].as_str().unwrap())
            .header("idempotency-key", id)
            .header("openai-beta", "fixture")
            .header("session_id", "fixture")
            .body(Body::from(body.to_string()))
            .unwrap();
        app.clone().oneshot(request)
    };
    let accepted = send("/alpha/search", "first").await.unwrap();
    assert_eq!(accepted.status(), 200);
    let data: Value =
        serde_json::from_slice(&to_bytes(accepted.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(data, json!({"output":"found","vendor_extension":7}));
    assert_eq!(
        send("/backend-api/codex/alpha/search", "first")
            .await
            .unwrap()
            .status(),
        409
    );
    assert_eq!(attempts.load(Ordering::Relaxed), 2);
    let redirect = send("/v1/alpha/search", "redirect").await.unwrap();
    assert_eq!(redirect.status(), 307);
    let receipts:Vec<(String,String,String,String,i64,i64)>=sqlx::query_as("SELECT endpoint,upstream_endpoint,mode,actual_cost,input_tokens,output_tokens FROM native_usage_history").fetch_all(&db).await.unwrap();
    assert_eq!(
        receipts,
        vec![(
            "/v1/alpha/search".into(),
            "/v1/alpha/search".into(),
            "per_request".into(),
            "0.00500000".into(),
            0,
            0
        )]
    );
    let active: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id WHERE d.status='active' AND a.name='fixture-missing'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(active, 1);
    let secondary = "00000000-0000-7000-8000-000000000098";
    sqlx::query("INSERT INTO groups(id,name,platform,config,admin_config,rate_units)
        SELECT ?, 'Ranked search', 'openai', json_set(config,'$.web_search_price_per_call',0.02),admin_config,5000
        FROM groups WHERE id=?")
        .bind(secondary).bind(group).execute(&db).await.unwrap();
    sqlx::query(
        "UPDATE groups SET config=json_set(config,'$.web_search_price_per_call',0.006),
        model_forwarding=json_object('alias','grok-search-route') WHERE id=?",
    )
    .bind(group)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("UPDATE upstream_account_groups SET group_id=? WHERE account_id=(SELECT id FROM upstream_accounts WHERE name='fixture-missing')")
        .bind(secondary).execute(&db).await.unwrap();
    let key_id = key["data"]["id"].as_str().unwrap();
    sqlx::query("UPDATE personal_keys SET ordered_groups=json_array(?,?) WHERE id=?")
        .bind(group)
        .bind(secondary)
        .bind(key_id)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO user_platform_quotas(id,user_id,platform,daily_limit_usd,daily_usage_usd,weekly_usage_usd,monthly_usage_usd,created_at,updated_at)
        VALUES('search-router','b','openai','0.006','0','0','0',1,1)").execute(&db).await.unwrap();
    let before = attempts.load(Ordering::Relaxed);
    let switched = send("/backend-api/codex/alpha/search", "reroute")
        .await
        .unwrap();
    assert_eq!(switched.status(), 200);
    let id = switched.headers()["x-client-request-id"].to_str().unwrap();
    let row: (String,String,String,i64) = sqlx::query_as("SELECT group_id,search_quota_platform,actual_cost,
        (SELECT count(*) FROM wallet_usage_debits d WHERE d.key_id=m.key_id AND d.request_tag=m.request_tag)
        FROM native_usage_history m WHERE id=?").bind(id).fetch_one(&db).await.unwrap();
    assert_eq!(row, (group.into(), "openai".into(), "0.00600000".into(), 1));
    assert_eq!(send("/alpha/search", "capped").await.unwrap().status(), 429);
    assert_eq!(attempts.load(Ordering::Relaxed), before + 2);
    sqlx::query("UPDATE upstream_account_groups SET group_id=? WHERE account_id=(SELECT id FROM upstream_accounts WHERE name='fixture-search')")
        .bind(secondary).execute(&db).await.unwrap();
    sqlx::query("UPDATE personal_keys SET ordered_groups=json_array(?) WHERE id=?")
        .bind(secondary)
        .bind(key_id)
        .execute(&db)
        .await
        .unwrap();
    // Aliases and the second group draw from the same OpenAI quota.
    assert_eq!(
        send("/v1/alpha/search", "second-capped")
            .await
            .unwrap()
            .status(),
        429
    );
    sqlx::query("UPDATE user_platform_quotas SET daily_limit_usd='10' WHERE id='search-router'")
        .execute(&db)
        .await
        .unwrap();
    let single = send("/v1/alpha/search", "historical-single").await.unwrap();
    assert_eq!(single.status(), 200);
    let row: (String, String, String) = sqlx::query_as(
        "SELECT group_id,search_quota_platform,actual_cost FROM native_usage_history WHERE id=?",
    )
    .bind(single.headers()["x-client-request-id"].to_str().unwrap())
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(
        row,
        (secondary.into(), "openai".into(), "0.01000000".into())
    );
    let secret = key["data"]["key"].as_str().unwrap();
    let raw_probe = |router: &Router,
                     api_key: &str,
                     session_header: Option<&str>,
                     request_id: &str| {
        let mut req = Request::post("/v1/alpha/search?tag=a&tag=b")
            .header("x-api-key", api_key)
            .header("idempotency-key", request_id);
        if let Some(header) = session_header {
            req = req.header("conversation_id", header);
        }
        let req = req
            .body(Body::from(
                json!({"id":"body-conversation","model":"alias",
            "commands":[{"q":"synthetic"}],"affinity_probe":true,"hold":request_id.starts_with("hold-slot")})
                .to_string(),
            ))
            .unwrap();
        router.clone().oneshot(req)
    };
    let probe_key =
        |router: &Router, api_key: &str, session_header: Option<&str>, request_id: &str| {
            let pending = raw_probe(router, api_key, session_header, request_id);
            async move {
                let reply = pending.await.unwrap();
                assert_eq!(reply.status(), 200);
                let result: Value =
                    serde_json::from_slice(&to_bytes(reply.into_body(), 4096).await.unwrap())
                        .unwrap();
                result["selected"].clone()
            }
        };
    let probe =
        |session_header: Option<&str>, id: &str| probe_key(&app, secret, session_header, id);
    assert_eq!(probe(None, "body-first").await, "a");
    sqlx::query("UPDATE upstream_account_data SET priority=1 WHERE account_id=(SELECT id FROM upstream_accounts WHERE name='fixture-search')")
        .execute(&db).await.unwrap();
    assert_eq!(probe(None, "body-next").await, "a");
    assert_eq!(probe(Some("fixture"), "header-wins").await, "b");
    sqlx::query("UPDATE openai_search_sessions SET priority_until=0 WHERE group_id=? AND account_id=(SELECT id FROM upstream_accounts WHERE name='fixture-missing')")
        .bind(secondary).execute(&db).await.unwrap();
    assert_eq!(probe(None, "priority-expired").await, "b");
    sqlx::raw_sql("UPDATE users SET concurrency=4 WHERE id='b';
        UPDATE upstream_account_data SET concurrency=1 WHERE account_id=(SELECT id FROM upstream_accounts WHERE name='fixture-search')")
        .execute(&db).await.unwrap();
    let held = tokio::spawn(probe(None, "hold-slot"));
    tokio::time::timeout(std::time::Duration::from_secs(5), entered.notified())
        .await
        .unwrap();
    let spillover = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        probe(None, "busy-holder"),
    )
    .await;
    release.notify_one();
    assert_eq!(spillover.expect("search waited behind a full account"), "a");
    assert_eq!(held.await.unwrap(), "b");
    assert_eq!(probe(None, "slot-returned").await, "b");
    sqlx::query(
        "UPDATE upstream_account_data SET priority=2,last_used_us=0
        WHERE account_id=(SELECT id FROM upstream_accounts WHERE name='fixture-missing')",
    )
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE upstream_account_data SET priority=2,last_used_us=100
        WHERE account_id=(SELECT id FROM upstream_accounts WHERE name='fixture-search')",
    )
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("UPDATE openai_search_sessions SET priority_until=0 WHERE group_id=?")
        .bind(secondary)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(probe(None, "durable-equal-tier").await, "b");
    // The header identifies a separate binding. After expiry the older idle account wins.
    sqlx::query(
        "UPDATE openai_search_sessions SET expires_at=0 WHERE group_id=? AND priority_until=0",
    )
    .bind(secondary)
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(probe(Some("fixture"), "expired-equal-tier").await, "a");
    // With advanced scheduling disabled, both accounts have priority 2.
    // A has an active request and a spare slot, while B has no requests.
    let (status, other_key) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"search-other","group_id":group})),
        user["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200);
    sqlx::query("UPDATE personal_keys SET ordered_groups=json_array(?) WHERE id=?")
        .bind(secondary)
        .bind(other_key["data"]["id"].as_str().unwrap())
        .execute(&db)
        .await
        .unwrap();
    let other_secret = other_key["data"]["key"].as_str().unwrap();
    let debit_count = async |key_id: &str| {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM wallet_usage_debits WHERE key_id=?")
            .bind(key_id)
            .fetch_one(&db)
            .await
            .unwrap()
    };
    let before_owner = debit_count(key_id).await;
    sqlx::query("UPDATE upstream_account_data SET load_factor=1 WHERE account_id=(SELECT id FROM upstream_accounts WHERE name='fixture-missing')")
        .execute(&db).await.unwrap();
    let held = tokio::spawn(probe(Some("fixture"), "hold-slot-owner"));
    let timeout = std::time::Duration::from_secs(5);
    tokio::time::timeout(timeout, entered.notified())
        .await
        .unwrap();
    assert_eq!(
        tokio::time::timeout(timeout, probe(Some("fresh-own"), "own-spare-slot"))
            .await
            .unwrap(),
        "a"
    );
    assert_eq!(
        tokio::time::timeout(
            timeout,
            probe_key(&app, other_secret, Some("fresh-other"), "other-spare-slot")
        )
        .await
        .unwrap(),
        "b"
    );
    assert_eq!(
        tokio::time::timeout(
            timeout,
            probe_key(&batch_app, secret, Some("fresh-batch"), "batch-busy")
        )
        .await
        .unwrap(),
        "b"
    );
    release.notify_one();
    assert_eq!(held.await.unwrap(), "a");
    sqlx::query("UPDATE upstream_account_data SET load_factor=NULL WHERE account_id=(SELECT id FROM upstream_accounts WHERE name='fixture-missing')")
        .execute(&db).await.unwrap();
    assert_eq!(debit_count(key_id).await, before_owner + 3);
    assert_eq!(
        debit_count(other_key["data"]["id"].as_str().unwrap()).await,
        1
    );
    let top_k = "openai_advanced_scheduler_lb_top_k";
    let patch = async |body: Value| {
        api(
            &app,
            "PUT",
            "admin/settings",
            Some(body),
            admin["access_token"].as_str(),
        )
        .await
    };
    let (status, config) =
        patch(json!({"openai_advanced_scheduler_enabled":true,top_k:" +001 "})).await;
    assert_eq!(status, 200);
    assert_eq!(config["data"][top_k], "1");
    assert_eq!(
        config["data"]["openai_advanced_scheduler_effective_lb_top_k"],
        "7"
    );
    assert_eq!(patch(json!({top_k:null})).await.1["data"][top_k], "1");
    let (status, err) = patch(json!({top_k:"0"})).await;
    assert_eq!(status, 400);
    assert_eq!(err["reason"], "INVALID_OPENAI_ADVANCED_SCHEDULER_LB_TOP_K");
    sqlx::query("UPDATE upstream_account_data SET priority=0 WHERE account_id=(SELECT id FROM upstream_accounts WHERE name='fixture-search')")
        .execute(&db).await.unwrap();
    assert_eq!(probe(Some("new-top-k"), "highest-score").await, "b");
    assert_eq!(probe(Some("fixture"), "recent-before-top-k").await, "a");
    let reset_weight = "openai_advanced_scheduler_weight_reset";
    let sticky = "openai_advanced_scheduler_sticky_weighted_enabled";
    let (status, settings) = patch(json!({reset_weight:" 0x1p+2 ", sticky:true})).await;
    assert_eq!(status, 200);
    assert_eq!(settings["data"][reset_weight], "4");
    assert_eq!(
        settings["data"]["openai_advanced_scheduler_effective_weight_reset"],
        "0"
    );
    assert_eq!(
        patch(json!({reset_weight:null})).await.1["data"][reset_weight],
        "4"
    );
    sqlx::query("INSERT INTO account_session_samples(account_id,observed_us,end_us,status)
        SELECT id,unixepoch()*1000000,(unixepoch()+600)*1000000,'allowed' FROM upstream_accounts WHERE name='fixture-missing'")
        .execute(&db).await.unwrap();
    assert_eq!(probe(Some("weighted-reset"), "weighted-reset").await, "a");
    let invalid = patch(json!({reset_weight:"-1", sticky:false})).await;
    assert_eq!(invalid.0, 400);
    assert_eq!(
        invalid.1["reason"],
        "INVALID_OPENAI_ADVANCED_SCHEDULER_WEIGHT"
    );
    let mut zeros = serde_json::Map::new();
    for key in ["priority", "load", "queue", "error_rate", "ttft", "reset"] {
        zeros.insert(
            format!("openai_advanced_scheduler_weight_{key}"),
            "0".into(),
        );
    }
    zeros.insert(top_k.into(), "12".into());
    let invalid = patch(zeros.into()).await;
    assert_eq!(invalid.0, 400);
    assert_eq!(
        invalid.1["reason"],
        "INVALID_OPENAI_ADVANCED_SCHEDULER_WEIGHT"
    );
    let (_, saved) = api(
        &app,
        "GET",
        "admin/settings",
        None,
        admin["access_token"].as_str(),
    )
    .await;
    assert_eq!(saved["data"][reset_weight], "4");
    assert_eq!(saved["data"][sticky], true);
    assert_eq!(saved["data"][top_k], "1");
    assert_eq!(
        patch(json!({reset_weight:""})).await.1["data"][reset_weight],
        ""
    );
    assert_eq!(probe(Some("reset-inherited"), "reset-inherited").await, "b");
    assert_eq!(patch(json!({top_k:" "})).await.1["data"][top_k], "");
    sqlx::query("UPDATE upstream_account_data SET schedulable=0 WHERE account_id=(SELECT id FROM upstream_accounts WHERE name='fixture-search')")
        .execute(&db).await.unwrap();
    assert_eq!(probe(None, "disabled-binding").await, "a");
    // Only account A can serve this alias now. Observe the bound waiter in
    // the admin view before sending another request against the same account.
    sqlx::query("UPDATE upstream_account_data SET concurrency=1 WHERE account_id=(SELECT id FROM upstream_accounts WHERE name='fixture-missing')")
        .execute(&db).await.unwrap();
    let held = tokio::spawn(probe(None, "hold-slot-single"));
    let test_timeout = tokio::time::Duration::from_secs(5);
    tokio::time::timeout(test_timeout, entered.notified())
        .await
        .unwrap();
    let sent = attempts.load(Ordering::Relaxed);
    let before_wait = debit_count(key_id).await;
    let expect_timeout = async |session: Option<&str>, id: &str| {
        let response = tokio::time::timeout(test_timeout, raw_probe(&app, secret, session, id))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(response.status(), 429);
        let error: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
        assert_eq!(error["error"]["code"], "gateway_concurrency_limit");
        assert_eq!(
            error["error"]["message"],
            "Concurrency limit exceeded for account, please retry later"
        );
    };
    expect_timeout(Some("never-bound"), "unbound-wait").await;
    let queued = tokio::spawn(probe(None, "bound-wait"));
    let waiters = async |expected: i64| {
        tokio::time::timeout(test_timeout, async {
            loop {
                let (status, stats) = api(
                    &app,
                    "GET",
                    "admin/ops/concurrency?platform=openai",
                    None,
                    admin["access_token"].as_str(),
                )
                .await;
                assert_eq!(status, 200);
                if stats["data"]["platform"]["openai"]["waiting_in_queue"] == expected {
                    break;
                }
                tokio::time::sleep(tokio::time::Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
    };
    waiters(1).await;
    expect_timeout(None, "bound-over-threshold").await;
    assert!(!queued.is_finished());
    assert_eq!(attempts.load(Ordering::Relaxed), sent);
    assert_eq!(debit_count(key_id).await, before_wait);
    release.notify_one();
    assert_eq!(held.await.unwrap(), "a");
    assert_eq!(
        tokio::time::timeout(test_timeout, queued)
            .await
            .unwrap()
            .unwrap(),
        "a"
    );
    waiters(0).await;
    assert_eq!(debit_count(key_id).await, before_wait + 2);
    sqlx::query("UPDATE groups SET platform='grok' WHERE id=?")
        .bind(group)
        .execute(&db)
        .await
        .unwrap();
    let before_denial = attempts.load(Ordering::Relaxed);
    let before_debits = debit_count(key_id).await;
    assert_eq!(
        send("/alpha/search", "wrong-platform")
            .await
            .unwrap()
            .status(),
        403
    );
    assert_eq!(attempts.load(Ordering::Relaxed), before_denial);
    assert_eq!(debit_count(key_id).await, before_debits);
    worker.abort();
}
