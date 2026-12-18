use super::*;

#[tokio::test]
async fn policy_versions_token_recovery_and_global_gate() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let user = login(&app, "b").await;
    let path = "admin/prompt-audit/config";
    assert_eq!(
        api(&app, "GET", path, None, user["access_token"].as_str())
            .await
            .0,
        403
    );
    let (status, v) = api(&app, "GET", path, None, jwt).await;
    assert_eq!(status, 200);
    let mut draft = v["data"].clone();
    assert_eq!(draft["effective_mode"], "off");
    assert_eq!(draft["scanners"].as_array().unwrap().len(), 9);
    draft["expected_config_version"] = json!(1);
    draft["enabled"] = json!(true);
    draft["blocking_enabled"] = json!(true);
    draft["scanners"] = json!(["Prompt Injection", "PII", "jailbreak"]);
    draft["group_ids"] = json!(["b", " a ", "b"]);
    draft["endpoints"] = json!([{"id":"local","name":"Local","base_url":"http://localhost:8000/v1/","model":"","token":"synthetic-probe-value","timeout_ms":3000,"input_limit":4000,"enabled":true}]);
    let (s, v) = api(&app, "PUT", path, Some(draft.clone()), jwt).await;
    assert_eq!(s, 200, "{v}");
    let data = &v["data"];
    assert_eq!(data["scanners"], json!(["pii", "jailbreak"]));
    assert_eq!(data["group_ids"], json!(["a", "b"]));
    assert_eq!(data["endpoints"][0]["base_url"], "http://localhost:8000");
    assert_eq!(data["endpoints"][0]["token_status"], "configured");
    assert_eq!(data["effective_mode"], "off");
    assert!(!v.to_string().contains("synthetic-probe-value"));
    let (s, v) = api(&app, "PUT", path, Some(draft.clone()), jwt).await;
    assert_eq!(
        (s, v["reason"].as_str()),
        (409, Some("prompt_audit_config_conflict"))
    );
    let saved: String = sqlx::query_scalar("SELECT config FROM prompt_audit_config")
        .fetch_one(&db)
        .await
        .unwrap();
    assert!(!saved.contains("synthetic-probe-value"));
    sqlx::query("UPDATE panel_settings SET risk_control_enabled=1")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(&app, "GET", path, None, jwt).await.1["data"]["effective_mode"],
        "blocking"
    );
    draft["endpoints"][0]
        .as_object_mut()
        .unwrap()
        .remove("token");
    draft["expected_config_version"] = json!(2);
    assert_eq!(
        api(&app, "PUT", path, Some(draft.clone()), jwt).await.1["data"]["endpoints"][0]["token_status"],
        "configured"
    );
    sqlx::query(
        "UPDATE prompt_audit_config SET config=json_set(config,'$.endpoints[0].ciphertext','00')",
    )
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(
        api(&app, "GET", path, None, jwt).await.1["data"]["endpoints"][0]["token_status"],
        "invalid"
    );
    draft["expected_config_version"] = json!(3);
    draft["endpoints"][0]["clear_token"] = json!(true);
    let (s, v) = api(&app, "PUT", path, Some(draft), jwt).await;
    assert_eq!(s, 200);
    assert_eq!(v["data"]["endpoints"][0]["token_status"], "missing");
    let bodies: Vec<String> = sqlx::query_scalar(
        "SELECT request_body FROM audit_logs WHERE action='admin.prompt_audit.config.update'",
    )
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(bodies.len(), 4);
    assert!(bodies.iter().all(String::is_empty));
}

#[tokio::test]
async fn node_probe_reuses_saved_token_only_at_same_address_and_falls_back_to_chat() {
    use axum::{
        Json,
        http::HeaderMap,
        routing::{get, post},
    };
    let (_dir, app, _db) = fixture().await;
    let jwt = login(&app, "a").await;
    let jwt = jwt["access_token"].as_str();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let mock=Router::new().route("/v1/models",get(||async{Json(json!({"data":[]}))}))
        .route("/v1/chat/completions",post(|headers:HeaderMap,Json(body):Json<Value>|async move{
            assert_eq!(headers["authorization"],"Bearer synthetic-guard");
            assert_eq!(body["messages"],json!([{"role":"user","content":"Hello"}]));
            assert_eq!(body["seed"],42);
            Json(json!({"choices":[{"message":{"content":[{"text":"Safety: Safe"},{"text":"Categories: None"}]}}]}))
        })).route("/other/v1/models",get(|headers:HeaderMap|async move{
            assert!(headers.get("authorization").is_none());
            axum::http::StatusCode::UNAUTHORIZED
        }));
    let server = tokio::spawn(async move { axum::serve(listener, mock).await.unwrap() });
    let path = "admin/prompt-audit/config";
    let (_, v) = api(&app, "GET", path, None, jwt).await;
    let mut patch = v["data"].clone();
    let mut ep = json!({"id":"one","name":"scope","base_url":origin,"token":"synthetic-guard","timeout_ms":3000,"input_limit":4000,"enabled":true});
    patch["expected_config_version"] = json!(1);
    patch["endpoints"] = json!([ep]);
    assert_eq!(api(&app, "PUT", path, Some(patch), jwt).await.0, 200);
    ep.as_object_mut().unwrap().remove("token");
    let path = "admin/prompt-audit/endpoints/probe";
    let (s, v) = api(&app, "POST", path, Some(json!({"endpoint":ep})), jwt).await;
    assert_eq!(s, 200);
    assert_eq!(v["data"]["message"], "审计节点模型调用正常");
    assert_eq!(v["data"]["token_applied"], true);
    ep["base_url"] = json!(format!("{origin}/other"));
    let (s, v) = api(&app, "POST", path, Some(json!({"endpoint":ep})), jwt).await;
    assert_eq!(s, 200);
    assert_eq!(v["data"]["error_code"], "authentication_failed");
    assert_eq!(v["data"]["http_status"], 401);
    assert_eq!(v["data"]["token_applied"], false);
    server.abort();
}

#[tokio::test]
async fn blocking_guard_fails_over_and_keeps_legacy_block_precedence() {
    use axum::{Json, routing::post};
    use std::sync::{Arc, Mutex};
    let (dir, _initial_app, db) = fixture().await;
    let worker_store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let app = easyapi::router(worker_store.clone());
    assert_eq!(count_tokens::api_setup(&app).await, 200);
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let user = login(&app, "b").await;
    let group = "00000000-0000-7000-8000-000000000001";
    sqlx::query("UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    let (_, k) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"guard","group_id":group})),
        user["access_token"].as_str(),
    )
    .await;
    let key = k["data"]["key"].as_str().unwrap();
    let seen = Arc::new(Mutex::new(Vec::<String>::new()));
    let calls = seen.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let mock = Router::new()
        .route(
            "/first/v1/chat/completions",
            post(|| async { axum::http::StatusCode::SERVICE_UNAVAILABLE }),
        )
        .route(
            "/second/v1/chat/completions",
            post(move |Json(v): Json<Value>| {
                let calls = calls.clone();
                async move {
                    let input = v["messages"][0]["content"].as_str().unwrap();
                    calls.lock().unwrap().push(input.into());
                    let content = match input {
                        "current" => "Safety: Safe\nCategories: None",
                        "unexpected" => "missing safety result",
                        _ => "Safety: Controversial\nCategories: PII",
                    };
                    Json(json!({"choices":[{"message":{"content":content}}]}))
                }
            }),
        );
    let server = tokio::spawn(async move { axum::serve(listener, mock).await.unwrap() });
    let endpoint = |id: &str| json!({"id":id,"name":id,"enabled":true,"base_url":format!("{base}/{id}"),"timeout_ms":5000,"input_limit":256});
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
    let patch = json!({"expected_config_version":1,"enabled":true,"blocking_enabled":true,"blocking_latest_turn_only":true,"all_groups":false,"group_ids":[group],"strategy":"priority","worker_count":4,"queue_capacity":16,"scanners":["pii"],"endpoints":[endpoint("first"),endpoint("second")]});
    assert_eq!(
        api(&app, "PUT", "admin/prompt-audit/config", Some(patch), jwt)
            .await
            .0,
        200
    );
    let submit = |latest: &str| {
        app.clone().oneshot(Request::post("/v1/chat/completions")
        .header("x-api-key",key).header("content-type","application/json")
        .body(Body::from(json!({"model":"gpt-4.1-mini","messages":[{"role":"user","content":"early"},{"role":"assistant","content":"prior"},{"role":"user","content":latest}]}).to_string())).unwrap())
    };
    for (text, status, code) in [
        ("current", 403, "prompt_guard_blocked"),
        ("unexpected", 503, "prompt_guard_invalid_response"),
    ] {
        let r = submit(text).await.unwrap();
        assert_eq!(r.status(), status);
        let body: Value =
            serde_json::from_slice(&to_bytes(r.into_body(), 65536).await.unwrap()).unwrap();
        assert_eq!(body["error"]["code"], code);
    }
    assert_eq!(api(&app,"PUT","admin/risk-control/config",Some(json!({"enabled":true,"mode":"pre_block","keyword_blocking_mode":"keyword_only","blocked_keywords":["unexpected"],"auto_ban_enabled":false,"email_on_hit":false,"block_status":422})),jwt).await.0,200);
    let r = submit("unexpected").await.unwrap();
    assert_eq!(r.status(), 422);
    assert_eq!(
        *seen.lock().unwrap(),
        ["current", "prior", "unexpected", "unexpected"]
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM message_calls")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    let path = "admin/prompt-audit/events";
    let (_, page) = api(
        &app,
        "GET",
        &format!("{path}?decision=CRITICAL&group_id={group}"),
        None,
        jwt,
    )
    .await;
    assert_eq!(page["data"]["total"], 1);
    let event = &page["data"]["items"][0];
    assert_eq!(event["snapshot"]["full_prompt"], "");
    assert_eq!(event["snapshot"]["redacted_preview"], "***");
    assert_eq!(event["snapshot"]["api_key_name"], "guard");
    assert_eq!(event["guard_endpoint_id"], "second");
    assert_eq!(event["chunk_total"], 2);
    assert_eq!(event["issue_summaries"][0]["score"], 0.5);
    let detail = format!("{path}/{}", event["id"].as_str().unwrap());
    assert_eq!(
        api(&app, "GET", &detail, None, user["access_token"].as_str())
            .await
            .0,
        403
    );
    let (_, read) = api(&app, "GET", &detail, None, jwt).await;
    assert_eq!(read["data"]["snapshot"]["full_prompt"], "current\n\nprior");
    assert_eq!(
        api(&app, "GET", &format!("{path}?page_size=101"), None, jwt)
            .await
            .0,
        400
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM prompt_audit_jobs")
            .fetch_one(&db)
            .await
            .unwrap(),
        1
    );
    let filter = json!({"start_at":"2020-01-01T00:00:00Z","end_at":"2099-01-01T00:00:00Z","decision":"critical"});
    let preview_path = format!("{path}/delete-preview");
    let (_, preview) = api(&app, "POST", &preview_path, Some(filter.clone()), jwt).await;
    let preview = &preview["data"];
    assert_eq!(preview["matched_count"], 1);
    let mut confirmation = json!({"filter":filter,"snapshot_max_id":preview["snapshot_max_id"],"filter_hash":preview["filter_hash"],"confirmation_token":preview["confirmation_token"],"confirm":false});
    let confirm_path = format!("{path}/delete-by-filter");
    assert_eq!(
        api(&app, "POST", &confirm_path, Some(confirmation.clone()), jwt)
            .await
            .0,
        400
    );
    confirmation["confirm"] = json!(true);
    assert_eq!(submit("current").await.unwrap().status(), 403);
    assert_eq!(
        api(&app, "POST", &confirm_path, Some(confirmation), jwt)
            .await
            .1["data"]["deleted_events"],
        1
    );
    let (_, fresh) = api(&app, "GET", path, None, jwt).await;
    assert_eq!(fresh["data"]["total"], 1);
    let event = &fresh["data"]["items"][0];
    let id = event["id"].clone();
    let (s, deleted) = api(
        &app,
        "POST",
        "admin/prompt-audit/events/batch-delete",
        Some(json!({"ids":[id,id]})),
        jwt,
    )
    .await;
    assert_eq!(s, 200);
    assert_eq!(
        deleted["data"],
        json!({"deleted_jobs":1,"deleted_events":1})
    );
    assert_eq!(api(&app, "GET", &detail, None, jwt).await.0, 404);
    assert_eq!(
        api(&app, "DELETE", &detail, None, jwt).await.1["data"]["deleted_events"],
        0
    );
    // The async scanner sees the full history even with latest-turn blocking enabled.
    let (_, current) = api(&app, "GET", "admin/prompt-audit/config", None, jwt).await;
    let mut async_policy = current["data"].clone();
    async_policy["expected_config_version"] = async_policy["config_version"].clone();
    async_policy["blocking_enabled"] = json!(false);
    assert_eq!(
        api(
            &app,
            "PUT",
            "admin/prompt-audit/config",
            Some(async_policy),
            jwt
        )
        .await
        .0,
        200
    );
    let (shutdown, worker) = worker_store.start_prompt_audit_worker();
    assert_eq!(api(&app,"PUT","admin/risk-control/config",Some(json!({"enabled":true,"mode":"pre_block","keyword_blocking_mode":"keyword_only","blocked_keywords":["current"],"auto_ban_enabled":false,"email_on_hit":false,"block_status":422})),jwt).await.0,200);
    assert_eq!(submit("current").await.unwrap().status(), 422);
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            if sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM prompt_audit_jobs WHERE mode='async_audit' AND status='done'",
            )
            .fetch_one(&db)
            .await
            .unwrap()
                > 0
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM prompt_audit_payloads")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    let (_, page) = api(&app, "GET", path, None, jwt).await;
    let async_id = page["data"]["items"][0]["id"].as_str().unwrap();
    let (_, read) = api(&app, "GET", &format!("{path}/{async_id}"), None, jwt).await;
    assert_eq!(
        read["data"]["snapshot"]["full_prompt"],
        "current\n\nearly\n\nprior"
    );
    let (_, runtime) = api(&app, "GET", "admin/prompt-audit/runtime", None, jwt).await;
    let rt = &runtime["data"];
    assert_eq!(rt["effective_mode"], "async_audit");
    assert_eq!(rt["enqueued_total"], 1);
    assert_eq!(rt["queue"]["done"], 1);
    assert!(rt["guard_metrics"]["failovers"].as_u64().unwrap() > 0);
    let _ = shutdown.send(());
    worker.await.unwrap();
    server.abort();
}
