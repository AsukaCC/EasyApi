use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};

#[tokio::test]
async fn public_client_consent_and_one_time_credentials() {
    let (_dir, router, db) = fixture().await;
    let resource = "https://panel.example.test/api/v1/mcp";
    let app = router.layer(axum::Extension(
        easyapi::McpResource::parse(resource).unwrap().unwrap(),
    ));
    let access = login(&app, "b").await;
    let jwt = access["access_token"].as_str();
    let redirect = "http://127.0.0.1:8200/callback?existing=1&code=old";
    let (status, registration) = api(
        &app,
        "POST",
        "mcp/oauth/register",
        Some(json!({"redirect_uris":[redirect,redirect]})),
        None,
    )
    .await;
    assert_eq!(status, 201);
    assert_eq!(registration["redirect_uris"], json!([redirect]));
    let client = registration["client_id"].as_str().unwrap();
    let verifier = "v".repeat(43);
    let input = json!({"client_id":client,"response_type":"code","scope":"mcp","state":"example","resource":resource,
        "redirect_uri":redirect,"code_challenge_method":"S256","code_challenge":URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier))});
    let authorize = |approved: bool, scope: &str| {
        api(
            &app,
            "POST",
            "user/mcp/authorize",
            Some(json!({"authorization":input,"approved":approved,"scope":scope})),
            jwt,
        )
    };
    assert_eq!(authorize(true, "admin").await.0, 403);
    let denied = authorize(false, "user").await;
    assert_eq!(denied.0, 200);
    assert_eq!(
        denied.1["data"]["redirect_url"],
        "http://127.0.0.1:8200/callback?error=access_denied&existing=1&state=example"
    );
    let approved = authorize(true, "user").await;
    let url = reqwest::Url::parse(approved.1["data"]["redirect_url"].as_str().unwrap()).unwrap();
    let code = url
        .query_pairs()
        .find(|(key, _)| key == "code")
        .unwrap()
        .1
        .into_owned();
    let post = |kind: &str, secret: &str| {
        let mut form = form_urlencoded::Serializer::new(String::new());
        form.append_pair("grant_type", kind)
            .append_pair("client_id", client)
            .append_pair("resource", resource);
        if kind == "authorization_code" {
            form.append_pair("code", secret)
                .append_pair("code_verifier", &verifier)
                .append_pair("redirect_uri", redirect);
        } else {
            form.append_pair("refresh_token", secret);
        }
        let req = Request::builder()
            .method("POST")
            .uri("/api/v1/mcp/oauth/token")
            .header("content-type", "application/x-www-form-urlencoded")
            .body(Body::from(form.finish()))
            .unwrap();
        let app = app.clone();
        async move {
            let res = app.oneshot(req).await.unwrap();
            assert_eq!(res.headers()["cache-control"], "no-store");
            assert_eq!(res.headers()["access-control-allow-origin"], "*");
            let status = res.status().as_u16();
            let data =
                serde_json::from_slice::<Value>(&to_bytes(res.into_body(), 8192).await.unwrap())
                    .unwrap();
            (status, data)
        }
    };
    let first = post("authorization_code", &code).await;
    assert_eq!(first.0, 200);
    let bearer = first.1["access_token"].as_str().unwrap();
    for method in ["GET", "DELETE"] {
        assert_eq!(api(&app, method, "mcp", None, None).await.0, 401);
        let req = Request::builder()
            .method(method)
            .uri("/api/v1/mcp")
            .header("authorization", format!("Bearer {bearer}"))
            .body(Body::empty())
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status(), 405);
        assert_eq!(res.headers()["allow"], "POST");
    }
    let rpc = async |token: &str, method: &str, params: Value| {
        let req = Request::builder()
            .method("POST")
            .uri("/api/v1/mcp")
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/json; charset=utf-8")
            .header("accept", "application/json, text/event-stream")
            .body(Body::from(
                json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}).to_string(),
            ))
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        assert_eq!(res.headers()["cache-control"], "no-store");
        let status = res.status().as_u16();
        let payload: Value =
            serde_json::from_slice(&to_bytes(res.into_body(), 256 << 10).await.unwrap()).unwrap();
        (status, payload)
    };
    let init = rpc(bearer,"initialize",json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}})).await;
    assert_eq!(init.1["result"]["serverInfo"]["name"], "sub2api-management");
    let (_, list) = rpc(bearer, "tools/list", json!({})).await;
    let tools = list["result"]["tools"].as_array().unwrap();
    assert!(tools.iter().any(|tool| tool["name"] == "user_get_profile"));
    assert!(
        tools
            .iter()
            .all(|tool| tool["annotations"]["readOnlyHint"] == true
                && tool["name"].as_str().unwrap().starts_with("user_"))
    );
    let (_, profile) = rpc(
        bearer,
        "tools/call",
        json!({"name":"user_get_profile","arguments":{}}),
    )
    .await;
    let profile: Value =
        serde_json::from_str(profile["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(profile["http_status"], 200);
    assert_eq!(profile["result"]["data"]["email"], "b@example.test");
    for params in [
        json!({"name":"user_create_api_key","arguments":{"body":{"name":"test"}}}),
        json!({"name":"admin_list_users"}),
        json!({"name":"user_get_profile","arguments":{"id":"a"}}),
    ] {
        assert_eq!(
            rpc(bearer, "tools/call", params).await.1["error"]["code"],
            -32602
        );
    }
    let calls:i64=sqlx::query_scalar("SELECT count(*) FROM audit_logs WHERE auth_method='mcp_oauth' AND actor_user_id='b' AND action='user_get_profile'").fetch_one(&db).await.unwrap();
    assert_eq!(calls, 1);
    let refresh = first.1["refresh_token"].as_str().unwrap();
    let second = post("refresh_token", refresh).await;
    assert_eq!(second.0, 200);
    assert_ne!(first.1["access_token"], second.1["access_token"]);
    assert_eq!(
        post("refresh_token", refresh).await.1["error"],
        "invalid_grant"
    );
    assert_eq!(
        post("refresh_token", second.1["refresh_token"].as_str().unwrap())
            .await
            .0,
        400
    );
    let revoked: bool = sqlx::query_scalar(
        "SELECT revoked_at_us IS NOT NULL FROM mcp_oauth_grants WHERE client_id=?",
    )
    .bind(client)
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(revoked);
    assert_eq!(
        rpc(
            second.1["access_token"].as_str().unwrap(),
            "tools/list",
            json!({})
        )
        .await
        .0,
        401
    );
}
