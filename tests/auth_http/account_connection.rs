use super::*;
use axum::{
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
};
use std::sync::Arc;

// Environment-backed transport policy is read when the store opens.
pub(super) fn isolated(test_name: &str, read_limit: &str) -> bool {
    const CASE: &str = "EASYAPI_ACCOUNT_TEST_HTTP_FIXTURE";
    if std::env::var(CASE).ok().as_deref() == Some(test_name) {
        return false;
    }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test_name])
        .env(CASE, test_name)
        .env("SECURITY_URL_ALLOWLIST_ENABLED", "true")
        .env("SECURITY_URL_ALLOWLIST_UPSTREAM_HOSTS", "127.0.0.1")
        .env("SECURITY_URL_ALLOWLIST_ALLOW_PRIVATE_HOSTS", "true")
        .env("SECURITY_URL_ALLOWLIST_ALLOW_INSECURE_HTTP", "true")
        .env("GATEWAY_UPSTREAM_RESPONSE_READ_MAX_BYTES", read_limit)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
    true
}

#[tokio::test]
async fn compact_probe_updates_the_original_editor_and_discards_stale_results() {
    if isolated(
        "account_connection::compact_probe_updates_the_original_editor_and_discards_stale_results",
        "134217728",
    ) {
        return;
    }
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let waiting = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let upstream = {
        let (waiting, release, calls) = (waiting.clone(), release.clone(), calls.clone());
        move |headers: HeaderMap, axum::Json(body): axum::Json<Value>| {
            let (waiting, release) = (waiting.clone(), release.clone());
            calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            async move {
                assert_eq!(headers["authorization"], "Bearer synthetic-key");
                if body["input"].as_array().is_some_and(|v| v.len() == 1) {
                    if body["input"][0]["content"][0]["text"] == "truncated" {
                        return "data: {\"type\":\"response.output_text.delta\",\"delta\":\"partial\"}\n\n".into_response();
                    }
                    assert_eq!(body["input"][0]["content"][0]["text"], "plain");
                    assert_eq!(body["model"], "gpt-4.1-mini");
                    assert!(headers.get("x-codex-beta-features").is_none());
                    use futures_util::{StreamExt, stream};
                    let first = stream::iter([Ok::<_, std::convert::Infallible>(
                        "data: {\"type\":\"response.output_text.delta\",\"delta\":\"hello\"}\n\n",
                    )]);
                    let last = stream::once(async move {
                        release.notified().await;
                        Ok(
                            "data: {\"type\":\"response.completed\",\"response\":{\"model\":\"gpt-4.1-mini\",\"usage\":{\"input_tokens\":9,\"output_tokens\":2}}}\n\n",
                        )
                    });
                    return Body::from_stream(first.chain(last)).into_response();
                }
                assert_eq!(headers["session_id"], headers["conversation_id"]);
                assert_eq!(headers["x-codex-beta-features"], "remote_compaction_v2");
                assert_eq!(body["model"], "gpt-4.1-mini");
                assert_eq!(body["stream"], true);
                assert_eq!(body["input"][1]["type"], "compaction_trigger");
                let prompt = body["input"][0]["content"].as_str().unwrap();
                match prompt{
                    "limited"=>(StatusCode::TOO_MANY_REQUESTS,axum::Json(json!({"error":{"type":"usage_limit_reached","resets_in_seconds":120,"plan_type":"team","message":"synthetic-key"}}))).into_response(),
                    "echo"=>(StatusCode::TOO_MANY_REQUESTS,axum::Json(json!({"error":{"type":"usage_limit_reached","plan_type":"SYNTHETIC-KEY"}}))).into_response(),
                    "missing"=>axum::Json(json!({"output":[{"type":"message"}]})).into_response(),
                    "auth"=>(StatusCode::UNAUTHORIZED,"synthetic-key").into_response(),
                    "race"=>{waiting.notify_one();release.notified().await; axum::Json(json!({"output":[]})).into_response()},
                    _=>([("content-type","text/event-stream"),("x-codex-primary-used-percent","71"),("x-codex-primary-window-minutes","300")],
                        "data: {\"type\":\"response.output_item.done\",\"item\":{\"type\":\"compaction\",\"encrypted_content\":\"synthetic-private\"}}\n\n").into_response()
                }
            }
        }
    };
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new().route("/prefix/v1/responses", axum::routing::post(upstream)),
        )
        .await
        .unwrap()
    });
    let creds = json!({"api_key":"synthetic-key","base_url":format!("{origin}/prefix"),"model_forwarding":{"pub*":"gpt-4.1-mini"},"model_mapping":{"public":"gpt-4.1","gpt-4.1-mini":"wrong"},"compact_model_mapping":{"gpt-4.1-mini":"wrong"}});
    let (s,row)=api(&app,"POST","admin/accounts",Some(json!({"name":"probe","type":"apikey","platform":"openai","credentials":creds,"extra":{"openai_responses_mode":"force_responses","openai_compact_mode":"force_off"}})),jwt).await;
    assert_eq!(s, 200);
    let id = row["data"]["id"].as_str().unwrap();
    let path = format!("admin/accounts/{id}");
    let send = |token: &str, prompt: &str| {
        app.clone().oneshot(
            Request::post(format!("/api/v1/{path}/test"))
                .header("authorization", format!("Bearer {token}"))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"mode":"compact","model_id":"public","prompt":prompt}).to_string(),
                ))
                .unwrap(),
        )
    };
    assert_eq!(
        send(user["access_token"].as_str().unwrap(), "ignored")
            .await
            .unwrap()
            .status(),
        403
    );
    for (prompt, expected, supported) in [
        ("ok", "test_complete", true),
        ("limited", "error", true),
        ("echo", "error", true),
        ("missing", "error", false),
        ("auth", "error", false),
        ("ok", "test_complete", true),
    ] {
        let res = send(jwt.unwrap(), prompt).await.unwrap();
        assert_eq!(res.status(), 200);
        assert_eq!(res.headers()["content-type"], "text/event-stream");
        let bytes = to_bytes(res.into_body(), 8192).await.unwrap();
        let wire = std::str::from_utf8(&bytes).unwrap();
        assert!(!wire.contains("synthetic-key") && !wire.contains("synthetic-private"));
        let events: Vec<Value> = wire
            .lines()
            .filter_map(|l| l.strip_prefix("data: "))
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert!(
            events[0]["request_id"]
                .as_str()
                .unwrap()
                .starts_with("test:")
        );
        assert_eq!(
            events[0],
            json!({"type":"test_start","model":"gpt-4.1-mini","system_test":true,"request_id":events[0]["request_id"]})
        );
        assert_eq!(events.last().unwrap()["type"], expected);
        let (_, detail) = api(&app, "GET", &path, None, jwt).await;
        let row = &detail["data"];
        assert_eq!(row["extra"]["openai_compact_supported"], supported);
        assert!(row["extra"]["openai_compact_checked_at"].is_string());
        assert!(row["extra"].get("openai_compact_mode").is_none());
        if prompt == "limited" {
            assert!(row["rate_limit_reset_at"].is_string());
            assert_eq!(row["credentials"]["plan_type"], "team");
            assert_eq!(row["subscription_tier"], "team");
        }
        if prompt == "echo" {
            assert_eq!(row["credentials"]["plan_type"], "team");
            assert_eq!(row["subscription_tier"], "team");
        }
        if prompt == "auth" {
            assert_eq!(row["status"], "error");
        }
        if prompt == "ok" {
            assert_eq!(row["status"], "active");
            assert_eq!(row["extra"]["codex_5h_used_percent"].as_f64(), Some(71.0));
        }
    }
    for (mode, prompt, terminal) in [
        ("force_responses", "plain", "test_complete"),
        ("force_chat_completions", "plain", "test_complete"),
        ("force_chat_completions", "truncated", "error"),
    ] {
        let response = api(
            &app,
            "PUT",
            &path,
            Some(json!({"extra":{"openai_responses_mode":mode,"openai_compact_mode":"force_off"}})),
            jwt,
        )
        .await;
        assert_eq!(response.0, 200);
        let previous = response.1["data"]["extra"]["openai_compact_checked_at"].clone();
        let response = app
            .clone()
            .oneshot(
                Request::post(format!("/api/v1/{path}/test"))
                    .header("authorization", format!("Bearer {}", jwt.unwrap()))
                    .body(Body::from(
                        json!({"model_id":"public","prompt":prompt}).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        let mut stream = response.into_body().into_data_stream();
        let mut bytes = Vec::new();
        let mut released = false;
        while let Some(frame) = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            futures_util::StreamExt::next(&mut stream),
        )
        .await
        .unwrap()
        {
            bytes.extend_from_slice(&frame.unwrap());
            assert!(bytes.len() < 8192);
            if prompt == "plain" && !released && String::from_utf8_lossy(&bytes).contains("hello") {
                release.notify_one();
                released = true;
            }
        }
        let events: Vec<Value> = std::str::from_utf8(&bytes)
            .unwrap()
            .lines()
            .filter_map(|l| l.strip_prefix("data: "))
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(events[0]["model"], "gpt-4.1-mini");
        assert!(events.iter().any(|v| v["type"] == "content"
            && v["text"]
                == if prompt == "plain" {
                    "hello"
                } else {
                    "partial"
                }));
        assert_eq!(events.last().unwrap()["type"], terminal);
        // API key editors ignore old endpoint overrides. Both values use Responses.
        assert!(!events.iter().any(|v| v["type"] == "status"));
        assert_eq!(events[0]["system_test"], true);
        let (_, row) = api(&app, "GET", &path, None, jwt).await;
        assert_eq!(row["data"]["extra"]["openai_compact_checked_at"], previous);
    }
    // Management keys are denied before the server creates a test stream.
    let before = calls.load(std::sync::atomic::Ordering::SeqCst);
    let management = issue_admin_key(&app, jwt, json!({"full_access":true})).await;
    let key_id = management
        .strip_prefix("adm_sc_")
        .unwrap()
        .split_once('_')
        .unwrap()
        .0;
    let pending = app
        .clone()
        .oneshot(
            Request::post(format!("/api/v1/{path}/test"))
                .header("x-api-key", &management)
                .body(Body::from(
                    json!({"mode":"compact","model_id":"public","prompt":"ok"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(pending.status(), 403);
    assert_eq!(
        api(
            &app,
            "DELETE",
            &format!("admin/settings/admin-api-keys/{key_id}"),
            None,
            jwt
        )
        .await
        .0,
        200
    );
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), before);
    let res = send(jwt.unwrap(), "race").await.unwrap();
    let body = tokio::spawn(to_bytes(res.into_body(), 8192));
    tokio::time::timeout(std::time::Duration::from_secs(5), waiting.notified())
        .await
        .unwrap();
    let mut replacement = creds.clone();
    replacement["api_key"] = "synthetic-replacement".into();
    assert_eq!(
        api(
            &app,
            "PUT",
            &path,
            Some(json!({"credentials":replacement})),
            jwt
        )
        .await
        .0,
        200
    );
    release.notify_one();
    let bytes = body.await.unwrap().unwrap();
    assert!(std::str::from_utf8(&bytes).unwrap().contains("changed"));
    let (_, detail) = api(&app, "GET", &path, None, jwt).await;
    assert_ne!(detail["data"]["extra"]["openai_compact_supported"], false);
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 10);
    let completed: i64=sqlx::query_scalar("SELECT count(*) FROM system_test_requests WHERE actor_id='system-test' AND purpose='connection' AND measured_us IS NOT NULL AND account_id=?").bind(id).fetch_one(&db).await.unwrap();
    assert_eq!(completed, 10);
    let totals: (i64, i64) = sqlx::query_as(
        "SELECT sum(input_tokens),sum(output_tokens) FROM system_test_requests
        WHERE actor_id='system-test' AND account_id=?",
    )
    .bind(id)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(totals, (18, 4));
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM message_calls")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    server.abort();
}

#[tokio::test]
async fn image_probe_ignores_retired_tiers_and_returns_original_preview_events() {
    if isolated(
        "account_connection::image_probe_ignores_retired_tiers_and_returns_original_preview_events",
        "1024",
    ) {
        return;
    }
    let (dir, _, db) = fixture().await;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap()
        .with_legacy_gemini_config()
        .unwrap();
    let app = easyapi::router(store);
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jWZkAAAAASUVORK5CYII=";
    let upstream = |headers: HeaderMap,
                    axum::extract::Query(query): axum::extract::Query<
        std::collections::HashMap<String, String>,
    >,
                    axum::Json(body): axum::Json<Value>| async move {
        assert_eq!(query.get("tenant").map(String::as_str), Some("demo"));
        assert_eq!(headers["authorization"], "Bearer synthetic-image");
        assert_eq!(body["model"], "gpt-image-2");
        assert_eq!(body["n"], 1);
        assert!(body.get("stream").is_none() && body.get("response_format").is_none());
        match body["prompt"].as_str().unwrap() {
            "Generate a cute orange cat astronaut sticker on a clean pastel background." => assert!(body.get("size").is_none()),
            "custom" => assert!(body.get("size").is_none()),
            "unrestricted" => assert!(body.get("size").is_none()),
            "empty" => return axum::Json(json!({"data":[]})).into_response(),
            "invalid" => return axum::Json(json!({"data":[{"b64_json":false}]})).into_response(),
            "oversize" => return axum::Json(json!({"data":[{"b64_json":"A".repeat(1024)}]})).into_response(),
            "denied" => return (StatusCode::UNAUTHORIZED,"synthetic-image").into_response(),
            "limited" => return (StatusCode::TOO_MANY_REQUESTS, axum::Json(json!({"error":{"type":"usage_limit_reached","plan_type":"team","resets_in_seconds":300}}))).into_response(),
            _ => panic!("unexpected prompt"),
        }
        axum::Json(json!({"data":[{"revised_prompt":"drawing","b64_json":PNG}]})).into_response()
    };
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new().route(
                "/prefix/v1/images/generations",
                axum::routing::post(upstream),
            ),
        )
        .await
        .unwrap();
    });
    let (status, created) = api(&app,"POST","admin/accounts",Some(json!({
        "name":"image-probe","platform":"openai","type":"apikey",
        "credentials":{"api_key":"synthetic-image","base_url":format!("{origin}/prefix?tenant=demo"),"model_forwarding":{"drawing":"gpt-image-2","draw*":"gpt-4.1"},"model_mapping":{"drawing":"gpt-4.1"}},
        "extra":{"openai_responses_mode":"force_chat_completions","openai_image_size_tiers":["4K","2K"]}
    })),jwt).await;
    assert_eq!(status, 200);
    let id = created["data"]["id"].as_str().unwrap();
    let path = format!("admin/accounts/{id}");
    for prompt in [
        "",
        "custom",
        "unrestricted",
        "empty",
        "invalid",
        "oversize",
        "denied",
        "limited",
    ] {
        if prompt == "custom" {
            let (status, result) = api(&app,"PUT",&path,Some(json!({"extra":{"openai_image_size_tiers":["4K"],"openai_responses_mode":"force_chat_completions"}})),jwt).await;
            assert_eq!(status, 200);
            assert!(
                result["data"]["extra"]
                    .get("openai_image_size_tiers")
                    .is_none()
            );
        }
        if prompt == "unrestricted" {
            let (status, _) = api(
                &app,
                "POST",
                "admin/accounts/bulk-update",
                Some(json!({"account_ids":[id],"extra":{"openai_image_size_tiers":[]}})),
                jwt,
            )
            .await;
            assert_eq!(status, 200);
        }
        let response = app
            .clone()
            .oneshot(
                Request::post(format!("/api/v1/{path}/test"))
                    .header("authorization", format!("Bearer {}", jwt.unwrap()))
                    .body(Body::from(
                        json!({"model_id":"drawing","prompt":prompt}).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        let bytes = to_bytes(response.into_body(), 8192).await.unwrap();
        let wire = std::str::from_utf8(&bytes).unwrap();
        assert!(!wire.contains("synthetic-image"));
        let events: Vec<Value> = wire
            .lines()
            .filter_map(|l| l.strip_prefix("data: "))
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert!(
            events[0]["request_id"]
                .as_str()
                .unwrap()
                .starts_with("test:")
        );
        assert_eq!(
            events[0],
            json!({"type":"test_start","model":"gpt-image-2","system_test":true,"request_id":events[0]["request_id"]})
        );
        if matches!(prompt, "" | "custom" | "unrestricted") {
            assert_eq!(
                events[1..],
                [
                    json!({"type":"content","text":"drawing"}),
                    json!({"type":"image","mime_type":"image/png","image_url":format!("data:image/png;base64,{PNG}")}),
                    json!({"type":"test_complete","success":true}),
                ]
            );
        } else {
            assert_eq!(events.len(), 2);
            assert_eq!(events[1]["type"], "error");
            if prompt == "oversize" {
                assert_eq!(events[1]["error"], "Upstream response too large");
            }
        }
    }
    let (_, data) = api(&app, "GET", &path, None, jwt).await;
    assert_eq!(data["data"]["status"], "active");
    assert!(data["data"]["rate_limit_reset_at"].is_null());
    assert!(data["data"]["credentials"]["plan_type"].is_null());
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM message_calls")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    server.abort();
}

#[tokio::test]
async fn synthetic_ui_test_marker_precedes_platform_and_credentials() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    for marker in [json!(true), json!("true"), json!(false)] {
        let (status, row) = api(
            &app,
            "POST",
            "admin/accounts",
            Some(json!({
                "name":"synthetic-ui","platform":"openai","type":"setup-token",
                "credentials":{},"extra":{"synthetic_ui_test":marker}
            })),
            jwt,
        )
        .await;
        assert_eq!(status, 200);
        let id = row["data"]["id"].as_str().unwrap();
        sqlx::query("UPDATE upstream_account_data SET status='error',rate_limit_reset_at=unixepoch()+120 WHERE account_id=?").bind(id).execute(&db).await.unwrap();
        let res = app
            .clone()
            .oneshot(
                Request::post(format!("/api/v1/admin/accounts/{id}/test"))
                    .header("authorization", format!("Bearer {}", jwt.unwrap()))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let bytes = to_bytes(res.into_body(), 8192).await.unwrap();
        let events: Vec<Value> = std::str::from_utf8(&bytes)
            .unwrap()
            .lines()
            .filter_map(|line| line.strip_prefix("data: "))
            .map(|data| serde_json::from_str(data).unwrap())
            .collect();
        // A legacy marker cannot fake a successful connection or clear an error.
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["type"], "error");
        assert!(events[0].to_string().contains("No access token available"));
        let (status, reset): (String, Option<i64>) = sqlx::query_as(
            "SELECT status,rate_limit_reset_at FROM upstream_account_data WHERE account_id=?",
        )
        .bind(id)
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(status, "error");
        assert!(reset.is_some());
    }
}

pub(super) async fn import_archived_account(
    app: &Router,
    db: &sqlx::SqlitePool,
    jwt: Option<&str>,
    row: Value,
) -> String {
    use sha2::{Digest, Sha256};
    let platform = row["platform"].as_str().unwrap();
    let kind = row["type"].as_str().unwrap();
    let data = json!({"accounts":[row],"proxies":[]});
    let mut payload = json!({"data":data});
    if matches!(kind, "bedrock" | "service_account") {
        let source = uuid::Uuid::now_v7().to_string();
        sqlx::query("INSERT INTO legacy_account_profit_manifest VALUES(1,?,0,0)")
            .bind(&source)
            .execute(db)
            .await
            .unwrap();
        payload["migration_origin"] = json!({"source_id":source,"source_account_id":uuid::Uuid::now_v7(),"sha256":hex::encode(Sha256::digest(data.to_string().as_bytes()))});
    }
    let (code, receipt) = api(app, "POST", "admin/accounts/data", Some(payload), jwt).await;
    assert_eq!(code, 200);
    assert_eq!(receipt["data"]["account_created"], 1);
    sqlx::query_scalar("SELECT id FROM upstream_accounts WHERE platform=? AND account_type=?")
        .bind(platform)
        .bind(kind)
        .fetch_one(db)
        .await
        .unwrap()
}

// A historical credential can be restored and exported, but may never start
// a connection, even with a valid token, model mapping or synthetic marker.
async fn archived_probe(platform: &str, kind: &str, modes: &[(&str, &str)]) {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let secret = uuid::Uuid::now_v7().to_string();
    let field = match kind {
        "bedrock" => "aws_secret_access_key",
        "service_account" => "service_account_json",
        "oauth" | "setup-token" => "access_token",
        _ => "api_key",
    };
    let mut credentials = json!({"base_url":origin,"model_mapping":{"custom":"mapped"}});
    credentials[field] = json!(secret);
    if kind == "oauth" {
        credentials["refresh_token"] = json!(uuid::Uuid::now_v7());
    }
    let row = json!({"name":"archive","platform":platform,"type":kind,"credentials":credentials,"extra":{"synthetic_ui_test":true}});
    let base = "admin/accounts";
    let data_path = "admin/accounts/data";
    let (code, error) = api(&app, "POST", base, Some(row.clone()), jwt).await;
    assert_eq!(code, 400);
    assert!(!error.to_string().contains(&secret));
    let id = import_archived_account(&app, &db, jwt, row).await;
    let path = format!("{base}/{id}");
    let probe = format!("{path}/test");
    let state = async || {
        sqlx::query_as::<_,(Vec<u8>,String,String,i64,i64)>("SELECT envelope,status,updated_at,(SELECT count(*) FROM message_calls),(SELECT count(*) FROM account_scheduler_events) FROM upstream_account_data WHERE account_id=?").bind(&id).fetch_one(&db).await.unwrap()
    };
    let before = state().await;
    assert_eq!(api(&app, "GET", &path, None, jwt).await.0, 404);
    assert_eq!(
        api(
            &app,
            "PUT",
            &path,
            Some(json!({"credentials":{"base_url":"https://example.invalid"}})),
            jwt
        )
        .await
        .0,
        404
    );
    assert_eq!(api(&app, "POST", &probe, None, None).await.0, 401);
    assert_eq!(
        api(&app, "POST", &probe, None, member["access_token"].as_str())
            .await
            .0,
        403
    );
    for (mode, model) in modes {
        let req = Request::post(format!("/api/v1/{probe}"))
            .header("authorization", format!("Bearer {}", jwt.unwrap()))
            .header("content-type", "application/json")
            .body(Body::from(
                json!({"mode":mode,"model_id":model,"prompt":"test"}).to_string(),
            ))
            .unwrap();
        let response = app.clone().oneshot(req).await.unwrap();
        assert_eq!(response.status(), 200);
        assert_eq!(response.headers()["content-type"], "text/event-stream");
        let bytes = to_bytes(response.into_body(), 4096).await.unwrap();
        let event = std::str::from_utf8(&bytes)
            .unwrap()
            .trim()
            .strip_prefix("data: ")
            .unwrap();
        assert!(
            serde_json::from_str::<Value>(event).unwrap()
                == json!({"type":"error","error":"Account not found"})
        );
    }
    assert!(state().await == before);
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(10), listener.accept())
            .await
            .is_err()
    );
    let export = format!("{data_path}?ids={id}");
    assert_eq!(
        api(&app, "GET", &export, None, member["access_token"].as_str())
            .await
            .0,
        403
    );
    let (code, backup) = api(&app, "GET", &export, None, jwt).await;
    assert_eq!(code, 200);
    let item = &backup["data"]["accounts"][0];
    assert_eq!(item["platform"], platform);
    assert_eq!(item["type"], kind);
    assert!(item["credentials"] == credentials);
}

macro_rules! archive_case {
    ($name:ident, $platform:literal, $kind:literal, $modes:expr) => {
        #[tokio::test]
        async fn $name() {
            archived_probe($platform, $kind, $modes).await;
        }
    };
}
archive_case!(
    archive_gemini_key,
    "gemini",
    "apikey",
    &[("text", "custom"), ("image", "gemini-image")]
);
archive_case!(
    archive_anthropic_oauth,
    "anthropic",
    "oauth",
    &[("", "custom")]
);
archive_case!(archive_typesafe, "typesafe", "apikey", &[("", "custom")]);
archive_case!(
    archive_gemini_oauth,
    "gemini",
    "oauth",
    &[("", "gemini-pro")]
);
archive_case!(
    archive_vertex,
    "gemini",
    "service_account",
    &[("", "gemini-pro")]
);
archive_case!(
    archive_vertex_claude,
    "anthropic",
    "service_account",
    &[("", "claude")]
);
archive_case!(archive_claude_key, "anthropic", "apikey", &[("", "custom")]);
archive_case!(archive_bedrock, "anthropic", "bedrock", &[("", "claude")]);
archive_case!(archive_opencode, "opencode_go", "apikey", &[("", "custom")]);
archive_case!(
    archive_cn_quota,
    "deepseek",
    "apikey",
    &[("", "deepseek-chat")]
);
archive_case!(archive_grok_text, "grok", "apikey", &[("text", "grok")]);
archive_case!(archive_grok_refresh, "grok", "oauth", &[("", "custom")]);
archive_case!(
    archive_grok_media,
    "grok",
    "apikey",
    &[
        ("image", "grok"),
        ("video", "grok"),
        ("speech", "grok"),
        ("realtime", "grok")
    ]
);
