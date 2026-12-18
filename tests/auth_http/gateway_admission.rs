use super::*;

const GROUP: &str = "00000000-0000-7000-8000-000000000001";
const CATALOG: &str = "/v1/models";
const USAGE: &str = "/v1/usage";

#[tokio::test]
async fn web_server_never_serves_spa_for_unknown_antigravity_api() {
    let (dir, app, _) = fixture().await;
    std::fs::write(dir.path().join("index.html"), "panel").unwrap();
    let app = easyapi::web::with_web(app, dir.path().into());
    for (path, expected) in [("/key-usage", 200), ("/antigravity/v1beta/unknown", 404)] {
        let res = app
            .clone()
            .oneshot(
                Request::get(path)
                    .header("accept", "text/html")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status().as_u16(), expected);
    }
}

#[tokio::test]
async fn bare_gateway_aliases_bypass_the_html_fallback() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("index.html"), "panel").unwrap();
    let app = easyapi::web::with_web(Router::new(), dir.path().into());
    for (path, expected) in [
        ("/alpha/search?source=codex", 404),
        ("/backend-api/codex/alpha/search", 404),
        ("/v1/alpha/search", 404),
        ("/models/available", 404),
        ("/responses/compact/detail", 404),
        ("/images/tasks/pending", 404),
        ("/v3/contents/generations/tasks/job", 404),
        ("/alpha/search-settings", 200),
        ("/model-plaza", 200),
        ("/setup", 200),
    ] {
        for method in ["GET", "HEAD"] {
            let req = Request::builder()
                .method(method)
                .uri(path)
                .header("accept", "text/html")
                .body(Body::empty())
                .unwrap();
            let res = app.clone().oneshot(req).await.unwrap();
            assert_eq!(res.status().as_u16(), expected, "{method} {path}");
        }
    }
}

async fn key(app: &Router) -> String {
    let jwt = login(app, "b").await;
    let (s, v) = api(
        app,
        "POST",
        "keys",
        Some(json!({"name":"admission","group_id":GROUP})),
        jwt["access_token"].as_str(),
    )
    .await;
    assert_eq!(s, 200);
    v["data"]["key"].as_str().unwrap().into()
}
async fn get(app: &Router, path: &str, key: &str) -> (u16, Value) {
    let r = app
        .clone()
        .oneshot(
            Request::get(path)
                .header("x-api-key", key)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    (
        r.status().as_u16(),
        serde_json::from_slice(&to_bytes(r.into_body(), 16384).await.unwrap())
            .unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn openai_codex_empty_pool_honors_pin_fallback() {
    let (_d, app, db) = native_fixture().await;
    let key = key(&app).await;
    sqlx::query("UPDATE wallet_balances SET bonus_balance='1.00000000' WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    for (enabled, fallback, message) in [
        (true, false, "No available pinned OpenAI accounts"),
        (true, true, "No available OpenAI accounts"),
        (false, false, "No available OpenAI accounts"),
    ] {
        let cfg = json!({"models_list_config":{"enabled":false},
                         "codex_models_manifest_config":{"enabled":enabled,"account_ids":["removed"],"fallback_to_scheduler":fallback}});
        sqlx::query("UPDATE groups SET platform='openai',admin_config=? WHERE id=?")
            .bind(cfg.to_string())
            .bind(GROUP)
            .execute(&db)
            .await
            .unwrap();
        assert_eq!(
            get(&app, "/backend-api/codex/models", &key).await,
            (
                503,
                json!({"error":{"type":"upstream_error","message":message}})
            )
        );
    }
}

#[tokio::test]
async fn pinned_manifest_fetches_in_config_order_and_negotiates_client_etag() {
    // Run the loopback allowlist in an isolated process so other tests keep their URL policy.
    const CHILD: &str = "EASYAPI_PINNED_MANIFEST_FIXTURE";
    if std::env::var_os(CHILD).is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "gateway_admission::pinned_manifest_fetches_in_config_order_and_negotiates_client_etag"])
            .env(CHILD, "1")
            .env("SECURITY_URL_ALLOWLIST_ENABLED", "true")
            .env("SECURITY_URL_ALLOWLIST_UPSTREAM_HOSTS","127.0.0.1")
            .env("SECURITY_URL_ALLOWLIST_ALLOW_PRIVATE_HOSTS","true")
            .env("SECURITY_URL_ALLOWLIST_ALLOW_INSECURE_HTTP","true")
            .status().unwrap();
        assert!(status.success());
        return;
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let requests = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    async fn serve_manifest(
        axum::extract::Path(source): axum::extract::Path<String>,
        axum::extract::State(requests): axum::extract::State<
            std::sync::Arc<std::sync::atomic::AtomicUsize>,
        >,
        request: Request<Body>,
    ) -> (axum::http::StatusCode, axum::Json<Value>) {
        requests.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(
            request.headers()["authorization"],
            "Bearer synthetic-upstream"
        );
        assert!(request.headers().get("if-none-match").is_none());
        assert_eq!(request.headers()["version"], "0.157.2");
        assert_eq!(request.uri().query(), Some("keep=1&client_version=0.157.2"));
        let (status, doc) = match source.as_str() {
            "first" => {
                tokio::time::sleep(std::time::Duration::from_millis(30)).await;
                (
                    200,
                    json!({"origin":"first","models":[
                        {"slug":"shared","vendor_extension":"first","model_messages":{"extra":true}}, {"slug":"gpt-image-1"}
                    ]}),
                )
            }
            "failed" => (503, json!({})),
            "last" => (
                200,
                json!({"data":[{"id":"shared"},{"id":"second","supports_search_tool":false}]}),
            ),
            _ => unreachable!(),
        };
        (
            axum::http::StatusCode::from_u16(status).unwrap(),
            axum::Json(doc),
        )
    }
    let upstream = Router::new()
        .route("/{source}/v1/models", axum::routing::get(serve_manifest))
        .with_state(requests.clone());
    let mock = tokio::spawn(async move { axum::serve(listener, upstream).await.unwrap() });
    let (_dir, app, db) = native_fixture().await;
    let key = key(&app).await;
    sqlx::query("UPDATE wallet_balances SET bonus_balance='1.00000000' WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE groups SET platform='openai',model_forwarding='{}' WHERE id=?")
        .bind(GROUP)
        .execute(&db)
        .await
        .unwrap();
    let jwt = login(&app, "a").await;
    let mut ids = Vec::new();
    for source in ["first", "failed", "last"] {
        let (status,account) = api(&app,"POST","admin/accounts",Some(json!({
            "platform":"openai","name":source,"type":"apikey","group_ids":[GROUP],
            "credentials":{"api_key":"synthetic-upstream","base_url":format!("http://{addr}/{source}?keep=1&client_version=old")},
            "extra":{"openai_responses_mode":"force_responses"}
        })),jwt["access_token"].as_str()).await;
        assert_eq!(status, 200);
        ids.push(account["data"]["id"].clone());
    }
    let cfg = json!({"models_list_config":{"enabled":false},"codex_models_manifest_config":{"enabled":true,"account_ids":ids,"fallback_to_scheduler":false}});
    sqlx::query("UPDATE groups SET admin_config=? WHERE id=?")
        .bind(cfg.to_string())
        .bind(GROUP)
        .execute(&db)
        .await
        .unwrap();
    let req = || Request::get("/models?client_version=0.157.2").header("x-api-key", &key);
    let response = app
        .clone()
        .oneshot(req().body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status().as_u16(), 200);
    let tag = response.headers()["etag"].clone();
    let bytes = to_bytes(response.into_body(), 256 * 1024).await.unwrap();
    let doc: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(doc["origin"], "first");
    let rows = doc["models"].as_array().unwrap();
    assert_eq!(
        rows.iter()
            .map(|r| r["slug"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["shared", "second"]
    );
    assert_eq!(rows[0]["vendor_extension"], "first");
    assert_eq!(rows[0]["model_messages"]["extra"], true);
    assert!(rows[0]["model_messages"]["instructions_template"].is_string());
    assert_eq!(rows[1]["supports_search_tool"], false);
    let cached = app
        .oneshot(
            req()
                .header("if-none-match", tag)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cached.status().as_u16(), 304);
    // Two successful accounts are fresh on the second call. The failed account is retried.
    assert_eq!(requests.load(std::sync::atomic::Ordering::SeqCst), 4);
    mock.abort();
}

#[tokio::test]
async fn pinned_manifest_rejects_official_api_key_endpoint_before_network() {
    let (_dir, app, db) = native_fixture().await;
    let key = key(&app).await;
    sqlx::query("UPDATE wallet_balances SET bonus_balance='1.00000000' WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE groups SET platform='openai',model_forwarding='{}' WHERE id=?")
        .bind(GROUP)
        .execute(&db)
        .await
        .unwrap();
    let jwt = login(&app, "a").await;
    let (status, account) = api(
        &app,
        "POST",
        "admin/accounts",
        Some(json!({
            "platform":"openai","name":"Pinned official","type":"apikey","group_ids":[GROUP],
            "credentials":{"api_key":"synthetic"}
        })),
        jwt["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200);
    let cfg = json!({"models_list_config":{"enabled":false},"codex_models_manifest_config":{
        "enabled":true,"account_ids":[account["data"]["id"]],"fallback_to_scheduler":false}});
    sqlx::query("UPDATE groups SET admin_config=? WHERE id=?")
        .bind(cfg.to_string())
        .bind(GROUP)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        get(&app, "/backend-api/codex/models", &key).await,
        (
            502,
            json!({"error":{"type":"upstream_error","message":"Codex models manifest requires a custom API key upstream base URL"}})
        )
    );
}

#[tokio::test]
async fn multi_group_codex_catalog_preserves_order_and_primary_visibility() {
    let (_d, app, db) = native_fixture().await;
    let key = key(&app).await;
    let other = "00000000-0000-7000-8000-000000000099";
    sqlx::query("UPDATE wallet_balances SET bonus_balance='1.00000000' WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    let config =
        |models: Value| json!({"models_list_config":{"enabled":true,"models":models}}).to_string();
    sqlx::query("UPDATE groups SET platform='openai',admin_config=?,model_forwarding=? WHERE id=?")
        .bind(config(json!(["first", "shared"])))
        .bind(json!({"hidden":"shared"}).to_string())
        .bind(GROUP)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO groups(id,name,platform,admin_config,model_forwarding) VALUES(?,'second','openai',?,'{}')").bind(other).bind(config(json!(["shared","hidden","gpt-5.6-sol"]))).execute(&db).await.unwrap();
    sqlx::query("UPDATE personal_keys SET ordered_groups=?")
        .bind(json!([GROUP, other, other]).to_string())
        .execute(&db)
        .await
        .unwrap();
    let jwt = login(&app, "a").await;
    for (platform, group, mapping) in [
        (
            "openai",
            GROUP,
            json!({"first":"gpt-6.2-sol","shared":"gpt-6.1-sol"}),
        ),
        (
            "openai",
            other,
            json!({"shared":"gpt-6.1-sol","hidden":"gpt-6.2-astra","gpt-5.6-sol":"gpt-5.6-sol"}),
        ),
    ] {
        let (status,_)=api(&app,"POST","admin/accounts",Some(json!({"name":group,"platform":platform,"type":"apikey","group_ids":[group],"credentials":{"api_key":"synthetic","model_mapping":mapping}})),jwt["access_token"].as_str()).await;
        assert_eq!(status, 200);
    }
    let request = Request::get("/backend-api/codex/models")
        .header("x-api-key", key)
        .body(Body::empty())
        .unwrap();
    let r = app.oneshot(request).await.unwrap();
    assert_eq!(r.status().as_u16(), 200);
    let bytes = to_bytes(r.into_body(), 256 * 1024).await.unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    let rows = value["models"].as_array().unwrap();
    assert_eq!(
        rows.iter()
            .map(|r| r["slug"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["first", "shared", "gpt-5.6-sol"]
    );
    assert_eq!(rows[1]["context_window"], 272000);
    assert_eq!(rows[2]["default_reasoning_level"], "low");
    assert_eq!(rows[2]["max_context_window"], 872000);
}

#[tokio::test]
async fn configured_codex_list_keeps_known_and_custom_gpt_aliases_together() {
    let (_dir, app, db) = native_fixture().await;
    let key = key(&app).await;
    sqlx::query("UPDATE wallet_balances SET bonus_balance='1.00000000' WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE groups SET platform='openai', model_forwarding='{}', admin_config=? WHERE id=?",
    )
    .bind(json!({"models_list_config":{"enabled":false}}).to_string())
    .bind(GROUP)
    .execute(&db)
    .await
    .unwrap();
    let jwt = login(&app, "a").await;
    let (status, _) = api(
        &app,
        "POST",
        "admin/accounts",
        Some(json!({
            "name":"Mixed GPT catalog", "platform":"openai", "type":"apikey", "group_ids":[GROUP],
            "credentials":{"api_key":"synthetic","model_mapping":{
                "current":"gpt-6.1-sol","custom":"gpt-6-preview","dated":"gpt-5.6-2026-11-20"
            }}
        })),
        jwt["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200);
    let request = Request::get("/v1/models?client_version=1")
        .header("x-api-key", key)
        .body(Body::empty())
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status().as_u16(), 200);
    let bytes = to_bytes(response.into_body(), 512 * 1024).await.unwrap();
    let manifest: Value = serde_json::from_slice(&bytes).unwrap();
    let rows = manifest["models"].as_array().unwrap();
    assert_eq!(
        rows.iter()
            .map(|row| row["slug"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["current", "custom", "dated"]
    );
    assert_eq!(rows[0]["context_window"], 500000);
    assert_eq!(rows[1]["default_reasoning_level"], "none");
    assert_eq!(rows[2]["max_context_window"], 872000);
}

#[tokio::test]
async fn configured_codex_alias_returns_official_model_fields_and_local_etag() {
    let (_d, app, db) = native_fixture().await;
    let key = key(&app).await;
    sqlx::query("UPDATE wallet_balances SET bonus_balance='1.00000000' WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE groups SET platform='openai',model_forwarding='{}' WHERE id=?")
        .bind(GROUP)
        .execute(&db)
        .await
        .unwrap();
    let jwt = login(&app, "a").await;
    let (status, _) = api(&app,"POST","admin/accounts",Some(json!({
        "name":"Catalog aliases","platform":"openai","type":"apikey","group_ids":[GROUP],
        "extra":{"upstream_model_metadata":{"models":{"provider/GPT61_TERRA_HIGH":{"context_window":96000,"input_modalities":["text"]}}}},
        "credentials":{"api_key":"synthetic-only","model_mapping":{"team-model":"provider/GPT61-SOL-2024-02-29","terra":"provider/GPT61_TERRA_HIGH","media":"gpt-image-1","shared":"gpt-6.2-sol"}}
    })),jwt["access_token"].as_str()).await;
    assert_eq!(status, 200);
    let (status,_) = api(&app,"POST","admin/accounts",Some(json!({
        "name":"Second catalog account","platform":"openai","type":"apikey","group_ids":[GROUP],
        "credentials":{"api_key":"second-synthetic","model_mapping":{"shared":"deepseek-v4-pro","assistant":"gpt-6.2-astra"}}
    })),jwt["access_token"].as_str()).await;
    assert_eq!(status, 200);
    let request = Request::get("/models?client_version=1")
        .header("x-api-key", &key)
        .body(Body::empty())
        .unwrap();
    let result = app.clone().oneshot(request).await.unwrap();
    assert_eq!(result.status().as_u16(), 200);
    let tag = result.headers()["etag"].clone();
    let body = to_bytes(result.into_body(), 512 * 1024).await.unwrap();
    let manifest: Value = serde_json::from_slice(&body).unwrap();
    let rows = manifest["models"].as_array().unwrap();
    assert_eq!(rows.len(), 4);
    for (model, slug) in rows
        .iter()
        .zip(["assistant", "shared", "team-model", "terra"])
    {
        assert_eq!(model["slug"], slug);
        assert_eq!(model["display_name"], slug);
        assert!(
            model["model_messages"]["instructions_template"]
                .as_str()
                .is_some_and(|s| !s.is_empty())
        );
    }
    assert_eq!(rows[0]["context_window"], 1050000);
    assert!(rows[1].get("default_reasoning_level").is_none());
    assert_eq!(rows[1]["input_modalities"], json!(["text"]));
    assert_eq!(rows[2]["context_window"], 500000);
    assert_eq!(rows[2]["use_responses_lite"], false);
    assert_eq!(rows[3]["use_responses_lite"], true);
    assert_eq!(rows[3]["context_window"], 96000);
    assert_eq!(rows[3]["input_modalities"], json!(["text"]));
    let conditional = Request::get("/backend-api/codex/models")
        .header("x-api-key", key)
        .header("if-none-match", tag)
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.oneshot(conditional).await.unwrap().status().as_u16(),
        304
    );
}

#[tokio::test]
async fn openai_configured_hidden_mapping_precedes_unavailable_pins() {
    let (_d, app, db) = native_fixture().await;
    let key = key(&app).await;
    sqlx::query("UPDATE wallet_balances SET bonus_balance='1.00000000' WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    let config = json!({"models_list_config":{"enabled":false},
        "codex_models_manifest_config":{"enabled":true,"account_ids":["missing"],"fallback_to_scheduler":false}});
    sqlx::query("UPDATE groups SET platform='openai',model_forwarding=?,admin_config=? WHERE id=?")
        .bind(json!({"mapped":"different"}).to_string())
        .bind(config.to_string())
        .bind(GROUP)
        .execute(&db)
        .await
        .unwrap();
    let jwt = login(&app, "a").await;
    let (status, account) = api(
        &app,
        "POST",
        "admin/accounts",
        Some(json!({
            "name":"catalog fixture","platform":"openai","type":"apikey","group_ids":[GROUP],
            "credentials":{"api_key":"synthetic-only","model_mapping":{"mapped":"gpt-5.6-sol"}}
        })),
        jwt["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        get(&app, "/models?client_version=1", &key).await,
        (200, json!({"models":[]}))
    );
    sqlx::query(
        "UPDATE upstream_account_data SET overload_until=unixepoch()+3600 WHERE account_id=?",
    )
    .bind(account["data"]["id"].as_str().unwrap())
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(
        get(&app, "/models?client_version=1", &key).await,
        (
            503,
            json!({"error":{"type":"upstream_error","message":"No available pinned OpenAI accounts"}})
        )
    );
}

#[tokio::test]
async fn model_list_aliases_use_group_policy_and_codex_validators() {
    let (_d, app, db) = native_fixture().await;
    let key = key(&app).await;
    assert_eq!(get(&app, "/models", &key).await.0, 403);
    sqlx::query("UPDATE wallet_balances SET bonus_balance='1.00000000' WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE groups SET platform='openai', model_forwarding='{}', admin_config=? WHERE id=?",
    )
    .bind(json!({"models_list_config":{"enabled":false}}).to_string())
    .bind(GROUP)
    .execute(&db)
    .await
    .unwrap();
    let plain = get(&app, "/models", &key).await;
    assert_eq!(plain.0, 200);
    assert_eq!(plain.1["data"][0]["id"], "gpt-5.6-sol");
    assert_eq!(get(&app, "/v1/models?client_version=", &key).await, plain);
    sqlx::query("UPDATE groups SET model_forwarding=NULL WHERE id=?")
        .bind(GROUP)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(get(&app, "/v1/models", &key).await.0, 503);
    // A local mapped alias hidden by forwarding produces a stable empty manifest.
    sqlx::query("UPDATE groups SET model_forwarding=? WHERE id=?")
        .bind(json!({"mapped":"different"}).to_string())
        .bind(GROUP)
        .execute(&db)
        .await
        .unwrap();
    let jwt = login(&app, "a").await;
    let (status, _) = api(
        &app,
        "POST",
        "admin/accounts",
        Some(json!({
            "name":"manifest fixture","type":"apikey","platform":"openai","group_ids":[GROUP],
            "credentials":{"api_key":"synthetic-only","model_mapping":{"mapped":"gpt-5.6-sol"}}
        })),
        jwt["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200);
    let mut tag = None;
    for path in [
        "/v1/models?client_version=1",
        "/backend-api/codex/models",
        "/models?client_version=1",
    ] {
        let mut request = Request::get(path).header("x-api-key", &key);
        if let Some(old) = &tag {
            request = request.header("if-none-match", format!("W/{old}"));
        }
        let result = app
            .clone()
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        let observed = result.headers()["etag"].to_str().unwrap().to_owned();
        if let Some(old) = &tag {
            assert_eq!(old, &observed);
            assert_eq!(result.status().as_u16(), 304);
            assert!(to_bytes(result.into_body(), 1024).await.unwrap().is_empty());
        } else {
            assert_eq!(result.status().as_u16(), 200);
            assert_eq!(
                to_bytes(result.into_body(), 1024).await.unwrap().as_ref(),
                br#"{"models":[]}"#
            );
        }
        tag = Some(observed);
    }
}

#[tokio::test]
async fn gateway_admission_is_not_the_public_usage_exception() {
    let (_d, app, db) = native_fixture().await;
    let key = key(&app).await;
    assert_eq!(get(&app, "/v1/usage", &key).await.0, 200);
    let (s, e) = get(&app, CATALOG, &key).await;
    assert_eq!((s, e["code"].as_str()), (403, Some("INSUFFICIENT_BALANCE")));
    sqlx::query("UPDATE wallet_balances SET bonus_balance='0.00000001' WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    let response = get(&app, CATALOG, &key).await;
    assert_eq!(response.0, 200);
    let list = response.1["data"].as_array().unwrap();
    assert_eq!(list.len(), 23);
    assert_eq!(
        list[0],
        json!({"id":"gpt-5.6-sol","display_name":"gpt-5.6-sol","type":"model","created_at":"2024-01-01T00:00:00Z"})
    );
    assert_eq!(get(&app, "/models", &key).await, response);
    for old in [
        "/antigravity/models",
        "/antigravity/v1/models",
        "/antigravity/v1/usage",
    ] {
        assert_eq!(get(&app, old, &key).await.0, 404);
    }
    sqlx::query("UPDATE groups SET model_forwarding=NULL WHERE id=?")
        .bind(GROUP)
        .execute(&db)
        .await
        .unwrap();
    let (status, error) = get(&app, CATALOG, &key).await;
    assert_eq!(
        (status, error["code"].as_str()),
        (503, Some("GROUP_ROUTING_UNAVAILABLE"))
    );
    sqlx::query("UPDATE groups SET model_forwarding=? WHERE id=?")
        .bind(json!({"gpt-image-*":"private-target","gpt-image-1":"gpt-image-1"}).to_string())
        .bind(GROUP)
        .execute(&db)
        .await
        .unwrap();
    let (_, list) = get(&app, CATALOG, &key).await;
    assert_eq!(list["data"].as_array().unwrap().len(), 17);
    assert!(!list.to_string().contains("private-target"));
    assert_eq!(
        get(&app, USAGE, &key).await.1["balance"]
            .as_number()
            .unwrap()
            .as_str(),
        "0.00000001"
    );
    for (change, code, status) in [
        ("status='expired'", "API_KEY_EXPIRED", 403),
        (
            "status='active',expires_at='2001-01-01T00:00:00Z'",
            "API_KEY_EXPIRED",
            403,
        ),
        ("status='quota_exhausted'", "API_KEY_QUOTA_EXHAUSTED", 429),
        (
            "status='active',expires_at=NULL,policy='{\"quota\":1}',quota_used='1.00000000'",
            "API_KEY_QUOTA_EXHAUSTED",
            429,
        ),
    ] {
        sqlx::query(&format!("UPDATE personal_keys SET {change}"))
            .execute(&db)
            .await
            .unwrap();
        let (s, e) = get(&app, CATALOG, &key).await;
        assert_eq!((s, e["code"].as_str()), (status, Some(code)));
        assert_eq!(get(&app, "/v1/usage", &key).await.0, 200);
    }
}

#[tokio::test]
async fn gateway_admission_maintains_only_current_subscription_and_rereads_usage() {
    let (_d, app, db) = native_fixture().await;
    let key = key(&app).await;
    sqlx::query("UPDATE groups SET subscription_type='subscription',config='{\"daily_limit_usd\":1,\"weekly_limit_usd\":2}'").execute(&db).await.unwrap();
    sqlx::query("UPDATE personal_keys SET status='expired'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        get(&app, CATALOG, &key).await.1["code"],
        "SUBSCRIPTION_NOT_FOUND"
    );
    sqlx::query("UPDATE personal_keys SET status='active'")
        .execute(&db)
        .await
        .unwrap();
    for user in ["a", "b"] {
        sqlx::query("INSERT INTO user_subscriptions(id,user_id,group_id,starts_at_us,expires_at_us,daily_usage,weekly_usage) VALUES(?,?,?,(unixepoch()-900000)*1000000,(unixepoch()+900000)*1000000,'1.0000000001','2')").bind(user).bind(user).bind(GROUP).execute(&db).await.unwrap();
    }
    assert_eq!(
        get(&app, CATALOG, &key).await.1["code"],
        "USAGE_LIMIT_EXCEEDED"
    );
    let state: (bool,bool)=sqlx::query_as("SELECT daily_window_start_us IS NOT NULL, (SELECT daily_window_start_us IS NULL FROM user_subscriptions WHERE id='a') FROM user_subscriptions WHERE id='b'").fetch_one(&db).await.unwrap();
    assert_eq!(state, (true, true));
    sqlx::query("UPDATE user_subscriptions SET daily_window_start_us=(unixepoch()-2*86400)*1000000 WHERE id='b'").execute(&db).await.unwrap();
    let (a, b) = tokio::join!(get(&app, USAGE, &key), get(&app, CATALOG, &key));
    assert_eq!((a.0, b.0), (200, 200));
    // /v1/usage is read-only. Its concurrent snapshot may precede maintenance,
    // but the next read after both requests must see the committed reset.
    let daily = &a.1["subscription"]["daily_usage_points"];
    assert!(*daily == 0 || *daily == json!(1.0000000001));
    let current = get(&app, USAGE, &key).await;
    assert_eq!(current.0, 200);
    assert_eq!(current.1["subscription"]["daily_usage_points"], 0);
    assert_eq!(current.1["subscription"]["weekly_usage_points"], 2);
    assert_eq!(a.1["subscription"]["weekly_usage_points"], 2);
    let counts: (String, String) =
        sqlx::query_as("SELECT daily_usage,weekly_usage FROM user_subscriptions WHERE id='a'")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(counts, ("1.0000000001".into(), "2".into()));
    // A short one-off subscription doesn't get a second daily allowance at midnight.
    sqlx::query("UPDATE user_subscriptions SET starts_at_us=(unixepoch()-21600)*1000000,expires_at_us=(unixepoch()+3600)*1000000,daily_window_start_us=(unixepoch()-2*86400)*1000000,daily_usage='1.0000000001' WHERE id='b'").execute(&db).await.unwrap();
    assert_eq!(
        get(&app, CATALOG, &key).await.1["code"],
        "USAGE_LIMIT_EXCEEDED"
    );
    sqlx::query("UPDATE groups SET config='[]'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(get(&app, CATALOG, &key).await.0, 500);
}

#[tokio::test]
async fn scheduled_manifest_reselects_live_members_after_pinned_failure() {
    const CHILD: &str = "EASYAPI_SCHEDULED_MANIFEST_FIXTURE";
    if std::env::var_os(CHILD).is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "gateway_admission::scheduled_manifest_reselects_live_members_after_pinned_failure",
            ])
            .env(CHILD, "1")
            .env("SECURITY_URL_ALLOWLIST_ENABLED", "true")
            .env("SECURITY_URL_ALLOWLIST_UPSTREAM_HOSTS", "127.0.0.1")
            .env("SECURITY_URL_ALLOWLIST_ALLOW_PRIVATE_HOSTS", "true")
            .env("SECURITY_URL_ALLOWLIST_ALLOW_INSECURE_HTTP", "true")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let (_dir, app, db) = native_fixture().await;
    let key = key(&app).await;
    let jwt = login(&app, "a").await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    sqlx::query("UPDATE wallet_balances SET bonus_balance='1.00000000' WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE groups SET platform='openai',model_forwarding='{}' WHERE id=?")
        .bind(GROUP)
        .execute(&db)
        .await
        .unwrap();
    let mut ids = Vec::new();
    for (source, priority) in [("first", 1), ("remove", 2), ("old", 3), ("unused", 3)] {
        let (status, account) = api(&app,"POST","admin/accounts",Some(json!({
            "platform":"openai","name":source,"type":"apikey","group_ids":[GROUP],"priority":priority,
            "credentials":{"api_key":"synthetic","base_url":format!("http://{addr}/{source}")}
        })),jwt["access_token"].as_str()).await;
        assert_eq!(status, 200);
        ids.push(account["data"]["id"].as_str().unwrap().to_string());
    }
    sqlx::query("UPDATE upstream_account_data SET last_used_us=1 WHERE account_id=?")
        .bind(&ids[2])
        .execute(&db)
        .await
        .unwrap();
    let cfg = json!({"models_list_config":{"enabled":false},"codex_models_manifest_config":{"enabled":true,"account_ids":[ids[0]],"fallback_to_scheduler":true}});
    sqlx::query("UPDATE groups SET admin_config=? WHERE id=?")
        .bind(cfg.to_string())
        .bind(GROUP)
        .execute(&db)
        .await
        .unwrap();
    let removed = ids[1].clone();
    let visits = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let trace = visits.clone();
    let db_copy = db.clone();
    let upstream = Router::new().route("/{source}/v1/models", axum::routing::get(move |axum::extract::Path(source):axum::extract::Path<String>| {
        let visits = trace.clone();
        let db = db_copy.clone();
        let removed = removed.clone();
        async move {
            let ordinary_attempt = {
                let mut trace = visits.lock().unwrap();
                trace.push(source.clone());
                trace.len() == 2
            };
            let (code, body) = match source.as_str() {
                "first" => {
                    if ordinary_attempt { sqlx::query("DELETE FROM upstream_account_groups WHERE account_id=? AND group_id=?").bind(removed).bind(GROUP).execute(&db).await.unwrap(); }
                    (404, json!({}))
                }
                "unused" => (200,json!({"models":[{"slug":"custom","tag":1},{"slug":"custom","tag":2}]})),
                "old" => (401,json!({})),
                _ => (500,json!({})),
            };
            (axum::http::StatusCode::from_u16(code).unwrap(), axum::Json(body))
        }
    }));
    let mock = tokio::spawn(async move { axum::serve(listener, upstream).await.unwrap() });
    let path = "/backend-api/codex/models";
    let response = app
        .clone()
        .oneshot(
            Request::get(path)
                .header("x-api-key", &key)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status().as_u16(), 200);
    let bytes = to_bytes(response.into_body(), 256 * 1024).await.unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["models"][1]["tag"], 2);
    assert_eq!(*visits.lock().unwrap(), ["first", "first", "unused"]);
    sqlx::query("UPDATE upstream_account_data SET priority=0 WHERE account_id=?")
        .bind(&ids[2])
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE groups SET admin_config=json_set(admin_config,'$.codex_models_manifest_config.enabled',json('false')) WHERE id=?").bind(GROUP).execute(&db).await.unwrap();
    let (status, body) = get(&app, path, &key).await;
    assert_eq!(status, 502);
    assert!(body["error"]["message"].as_str().unwrap().contains("401"));
    assert_eq!(*visits.lock().unwrap(), ["first", "first", "unused", "old"]);
    sqlx::query("UPDATE upstream_account_data SET schedulable=0 WHERE account_id IN (?,?)")
        .bind(&ids[2])
        .bind(&ids[3])
        .execute(&db)
        .await
        .unwrap();
    let (status, body) = get(&app, path, &key).await;
    assert_eq!(status, 502);
    assert!(body["error"]["message"].as_str().unwrap().contains("404"));
    for index in 0..11 {
        let source = format!("fail-{index}");
        let (status, _) = api(&app, "POST", "admin/accounts", Some(json!({
            "name":source,"platform":"openai","type":"apikey","group_ids":[GROUP],"priority":10+index,
            "credentials":{"api_key":"synthetic","base_url":format!("http://{addr}/{source}")}
        })),jwt["access_token"].as_str()).await;
        assert_eq!(status, 200);
    }
    visits.lock().unwrap().clear();
    let (status, _) = get(&app, path, &key).await;
    assert_eq!(status, 502);
    let attempts = visits.lock().unwrap().clone();
    assert_eq!(attempts.len(), 11);
    assert_eq!(attempts.first().unwrap(), "first");
    assert_eq!(attempts.last().unwrap(), "fail-9");
    mock.abort();
}

#[tokio::test]
async fn oauth_manifest_without_access_token_reports_same_error_for_pinned_and_scheduler() {
    let (_dir, app, db) = native_fixture().await;
    let key = key(&app).await;
    let jwt = login(&app, "a").await;
    sqlx::query("UPDATE wallet_balances SET bonus_balance='1.00000000' WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE groups SET platform='openai' WHERE id=?")
        .bind(GROUP)
        .execute(&db)
        .await
        .unwrap();
    let (status, account) = api(&app, "POST", "admin/accounts", Some(json!({
        "platform":"openai","type":"oauth","name":"missing access token","credentials":{},"group_ids":[GROUP]
    })), jwt["access_token"].as_str()).await;
    assert_eq!(status, 200);
    for pinned in [true, false] {
        let config = json!({"models_list_config":{"enabled":false},"codex_models_manifest_config":{
            "enabled":pinned,"account_ids":[account["data"]["id"]],"fallback_to_scheduler":false
        }});
        sqlx::query(
            "UPDATE groups SET platform='openai', model_forwarding='{}', admin_config=? WHERE id=?",
        )
        .bind(config.to_string())
        .bind(GROUP)
        .execute(&db)
        .await
        .unwrap();
        assert_eq!(
            get(&app, "/backend-api/codex/models", &key).await,
            (
                502,
                json!({
                    "error":{"type":"upstream_error","message":"account has no Codex backend access token"}
                })
            )
        );
    }
}

#[tokio::test]
async fn ordinary_codex_selection_persists_threshold_reason_even_when_pool_is_empty() {
    let (_dir, app, db) = native_fixture().await;
    let key = key(&app).await;
    let jwt = login(&app, "a").await;
    let token = jwt["access_token"].as_str();
    let (s, _) = api(
        &app,
        "PUT",
        "admin/settings",
        Some(json!({"account_scheduling_thresholds":{"openai":80}})),
        token,
    )
    .await;
    assert_eq!(s, 200);
    sqlx::query("UPDATE wallet_balances SET bonus_balance='1.00000000' WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE groups SET platform='openai',model_forwarding='{}',admin_config=? WHERE id=?")
        .bind(json!({"models_list_config":{"enabled":false},"codex_models_manifest_config":{"enabled":false}}).to_string()).bind(GROUP).execute(&db).await.unwrap();
    let reset: i64 = sqlx::query_scalar("SELECT unixepoch()+3600")
        .fetch_one(&db)
        .await
        .unwrap();
    let (s,v)=api(&app,"POST","admin/accounts",Some(json!({"name":"quota fixture","platform":"openai","type":"apikey","group_ids":[GROUP],
        "credentials":{"api_key":"synthetic"},
        "extra":{"codex_5h_used_percent":85,"codex_5h_reset_at":reset,"codex_7d_used_percent":"81.5","codex_7d_reset_at":reset+1}
    })),token).await;
    assert_eq!(s, 200);
    let id = v["data"]["id"].as_str().unwrap();
    let cfg = json!({"models_list_config":{"enabled":false},"codex_models_manifest_config":{"enabled":true,"account_ids":[id],"fallback_to_scheduler":false}});
    sqlx::query("UPDATE groups SET admin_config=? WHERE id=?")
        .bind(cfg.to_string())
        .bind(GROUP)
        .execute(&db)
        .await
        .unwrap();
    let path = "/backend-api/codex/models";
    assert_eq!(get(&app, path, &key).await.0, 502); // pinned lookup reaches the official API key endpoint check
    sqlx::query("UPDATE groups SET admin_config=json_set(admin_config,'$.codex_models_manifest_config.enabled',json('false')) WHERE id=?").bind(GROUP).execute(&db).await.unwrap();
    let detail = format!("admin/accounts/{id}");
    let (status, edited) = api(
        &app,
        "PUT",
        &detail,
        Some(json!({"credentials":{"account_scheduling_threshold":100}})),
        token,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        edited["data"]["credentials"]["account_scheduling_threshold"],
        100
    );
    assert_eq!(get(&app, path, &key).await.0, 502);
    let (status, _) = api(
        &app,
        "PUT",
        &detail,
        Some(json!({"credentials":{"account_scheduling_threshold":null}})),
        token,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        get(&app, path, &key).await,
        (
            503,
            json!({"error":{"type":"upstream_error","message":"No available OpenAI accounts"}})
        )
    );
    let (s, account) = api(&app, "GET", &format!("admin/accounts/{id}"), None, token).await;
    assert_eq!(s, 200);
    let reason: Value = serde_json::from_str(
        account["data"]["temp_unschedulable_reason"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(reason["source"], "account_scheduling_threshold");
    assert_eq!(reason["threshold_percent"], 80);
    assert_eq!(reason["used_percent"], 81.5);
    assert_eq!(reason["window"], "7d");
    assert_eq!(reason["until_unix"], reset + 1);
}

#[tokio::test]
async fn ops_quota_defaults_and_window_exemptions_change_ordinary_codex_selection() {
    let (_dir, app, db) = native_fixture().await;
    let key = key(&app).await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    sqlx::query("UPDATE wallet_balances SET bonus_balance='1.00000000' WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE groups SET platform='openai',model_forwarding='{}',admin_config=? WHERE id=?").bind(json!({"models_list_config":{"enabled":false},"codex_models_manifest_config":{"enabled":false}}).to_string()).bind(GROUP).execute(&db).await.unwrap();
    let (s,acct)=api(&app,"POST","admin/accounts",Some(json!({"name":"fixture","type":"apikey","platform":"openai","group_ids":[GROUP],"credentials":{"api_key":"synthetic"},"extra":{"codex_5h_used_percent":90,"codex_7d_used_percent":50}})),jwt).await;
    assert_eq!(s, 200);
    let path = format!("admin/accounts/{}", acct["data"]["id"].as_str().unwrap());
    let ops = "admin/ops/advanced-settings";
    let (_, res) = api(&app, "GET", ops, None, jwt).await;
    let mut cfg = res["data"].clone();
    cfg["openai_account_quota_auto_pause"] =
        json!({"default_threshold_5h":0.9,"default_threshold_7d":0.8});
    assert_eq!(api(&app, "PUT", ops, Some(cfg), jwt).await.0, 200);
    let run = async || get(&app, "/backend-api/codex/models", &key).await.0;
    let edit = async |v: Value| api(&app, "PUT", &path, Some(json!({"extra":v})), jwt).await;
    assert_eq!(run().await, 503);
    let (s, a) = edit(json!({"auto_pause_5h_disabled":true,"auto_pause_7d_threshold":0.4})).await;
    assert_eq!(s, 200);
    assert_eq!(a["data"]["extra"]["auto_pause_7d_threshold"], 0.4);
    assert_eq!(run().await, 503);
    assert_eq!(edit(json!({"auto_pause_5h_disabled":true})).await.0, 200);
    assert_eq!(run().await, 502); // Selected the official API-key origin; no outbound request.
    assert_eq!(edit(json!({})).await.0, 200);
    assert_eq!(run().await, 503);
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM upstream_account_data WHERE temp_unschedulable_until IS NOT NULL"
        )
        .fetch_one(&db)
        .await
        .unwrap(),
        0
    );
}

#[tokio::test]
async fn billing_probe_uses_current_plan_without_touching_or_charging_the_key() {
    let (_dir, app, db) = fixture().await;
    let key = key(&app).await;
    let rule = json!({"dynamic_rate_rules":[{"id":"fixture","enabled":true,"start_at":"2000-01-01T00:00:00Z","end_at":"2099-01-01T00:00:00Z","discount_coefficient":0.5,"personal_quota_amount":2}]});
    sqlx::query("UPDATE groups SET rate_units=7500,config=? WHERE id=?")
        .bind(rule.to_string())
        .bind(GROUP)
        .execute(&db)
        .await
        .unwrap();
    sqlx::raw_sql(
        "UPDATE user_level_tiers SET multiplier_units=8000;
        UPDATE personal_keys SET status='quota_exhausted',last_used_at=NULL WHERE user_id='b'",
    )
    .execute(&db)
    .await
    .unwrap();
    for (path, object, deprecated) in [
        ("/v1/easysub2api/billing", "easysub2api.key_billing", false),
        ("/v1/sub2api/billing", "sub2api.key_billing", true),
    ] {
        let res = app
            .clone()
            .oneshot(
                Request::get(path)
                    .header("x-api-key", &key)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), 200);
        assert_eq!(res.headers()["cache-control"], "no-store");
        assert_eq!(res.headers().contains_key("deprecation"), deprecated);
        if deprecated {
            assert_eq!(
                res.headers()["link"],
                "</v1/easysub2api/billing>; rel=\"successor-version\""
            );
        }
        let v: Value =
            serde_json::from_slice(&to_bytes(res.into_body(), 8192).await.unwrap()).unwrap();
        assert_eq!(v["object"], object);
        assert_eq!(v["user_rate_multiplier"], 1);
        for (field, n) in [
            ("group_rule_multiplier", 0.75),
            ("user_level_multiplier", 0.8),
            ("effective_base_multiplier", 0.75),
            ("dynamic_rate_multiplier", 0.5),
            ("effective_rate_multiplier", 0.375),
        ] {
            assert_eq!(v[field].as_f64(), Some(n), "{field}");
        }
        assert_eq!(v["peak_rate_enabled"], false);
        assert!(v.get("peak_start").is_none());
    }
    let (touch, usage): (Option<String>,i64) = sqlx::query_as("SELECT last_used_at,(SELECT count(*) FROM user_dynamic_rate_usage) FROM personal_keys WHERE user_id='b'").fetch_one(&db).await.unwrap();
    assert_eq!((touch, usage), (None, 0));
    sqlx::query(
        "INSERT INTO user_dynamic_rate_usage VALUES('b',?,'fixture','2000-01-01T00:00:00Z','2')",
    )
    .bind(GROUP)
    .execute(&db)
    .await
    .unwrap();
    let path = "/v1/easysub2api/billing";
    assert_eq!(
        get(&app, path, &key).await.1["effective_rate_multiplier"].as_f64(),
        Some(0.6)
    );
    sqlx::query("UPDATE personal_keys SET group_id=NULL WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    let (status, body) = get(&app, path, &key).await;
    assert_eq!(status, 403);
    assert_eq!(
        body["error"]["message"],
        "API key is not assigned to a group"
    );
}

#[tokio::test]
async fn archived_anthropic_codex_catalog() {
    crate::archived_gateway::denied("anthropic", "/backend-api/codex/models", json!(null)).await;
}

#[tokio::test]
async fn archived_composite_codex_catalog() {
    crate::archived_gateway::denied("composite", "/backend-api/codex/models", json!(null)).await;
}

#[tokio::test]
async fn archived_opencode_go_codex_catalog() {
    crate::archived_gateway::denied("opencode_go", "/backend-api/codex/models", json!(null)).await;
}

#[tokio::test]
async fn archived_grok_codex_catalog() {
    crate::archived_gateway::denied("grok", "/backend-api/codex/models", json!(null)).await;
}

#[tokio::test]
async fn archived_grok_count() {
    crate::archived_gateway::denied(
        "grok",
        "/v1/messages/count_tokens",
        json!({"model": "grok", "messages": [{"role": "user", "content": "test"}]}),
    )
    .await;
}

#[tokio::test]
async fn archived_systemone_endpoint() {
    crate::archived_gateway::removed("POST", &["/v1/systemone"]).await;
}

#[tokio::test]
async fn archived_typesafe_chat() {
    crate::archived_gateway::denied(
        "typesafe",
        "/v1/chat/completions",
        json!({"model": "alias", "messages": [{"role": "user", "content": "test"}]}),
    )
    .await;
}
