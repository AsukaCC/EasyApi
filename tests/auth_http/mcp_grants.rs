use super::*;
use sha2::{Digest, Sha256};

#[tokio::test]
async fn admin_frontend_url_supports_partial_update_and_explicit_clear() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let path = "admin/settings";
    let payload = json!({"frontend_url":"  https://Panel.example.test:443/base/  "});
    assert_eq!(
        api(
            &app,
            "PUT",
            path,
            Some(payload.clone()),
            user["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    let (status, body) = api(&app, "PUT", path, Some(payload), jwt).await;
    assert_eq!(status, 200);
    let expected = "https://Panel.example.test:443/base/";
    assert_eq!(body["data"]["frontend_url"], expected);
    assert_eq!(
        api(
            &app,
            "PUT",
            path,
            Some(json!({"site_name":"New site"})),
            jwt
        )
        .await
        .1["data"]["frontend_url"],
        expected
    );
    for bad in [
        "/relative",
        "ftp://example.test",
        "https:///missing",
        "https://site.test/%zz",
        "https://site.test/#fragment",
    ] {
        let (code, reply) = api(
            &app,
            "PUT",
            path,
            Some(json!({"frontend_url":bad,"site_name":"Invalid"})),
            jwt,
        )
        .await;
        assert_eq!(code, 400);
        assert_eq!(
            reply["message"],
            "Frontend URL must be an absolute http(s) URL"
        );
    }
    let saved = api(&app, "GET", path, None, jwt).await.1;
    assert_eq!(saved["data"]["frontend_url"], expected);
    assert_eq!(saved["data"]["site_name"], "New site");
    assert!(
        api(&app, "GET", "settings/public", None, None).await.1["data"]
            .get("frontend_url")
            .is_none()
    );
    for clear in [Value::Null, json!("   ")] {
        assert_eq!(
            api(
                &app,
                "PUT",
                path,
                Some(json!({"frontend_url":"http://panel.test/a?x=1"})),
                jwt
            )
            .await
            .0,
            200
        );
        assert_eq!(
            api(&app, "PUT", path, Some(json!({"frontend_url":clear})), jwt)
                .await
                .1["data"]["frontend_url"],
            ""
        );
    }
    let audits: Vec<String> =
        sqlx::query_scalar("SELECT changed_fields FROM settings_changes ORDER BY rowid")
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(
        audits
            .iter()
            .filter(|fields| fields.as_str() == r#"["frontend_url"]"#)
            .count(),
        5
    );
}

#[tokio::test]
async fn mcp_authorization_metadata_resolves_the_consent_page_separately_from_the_issuer() {
    let (_dir, app, db) = fixture().await;
    let metadata = |app: Router| async move {
        let req = Request::builder()
            .uri("/.well-known/oauth-authorization-server")
            .header("host", "ignored.example.test")
            .body(Body::empty())
            .unwrap();
        let res = app.oneshot(req).await.unwrap();
        let status = res.status().as_u16();
        let value: Value = serde_json::from_slice(&to_bytes(res.into_body(), 4096).await.unwrap())
            .unwrap_or(Value::Null);
        (status, value)
    };
    assert_eq!(metadata(app.clone()).await.0, 503);
    let app = app.layer(axum::Extension(
        easyapi::McpResource::parse("https://issuer.example.test:443/api/v1/mcp")
            .unwrap()
            .unwrap(),
    ));
    let (status, body) = metadata(app.clone()).await;
    assert_eq!(status, 200);
    assert_eq!(
        body["authorization_endpoint"],
        "https://issuer.example.test:443/oauth/mcp/authorize"
    );
    sqlx::query("UPDATE panel_settings SET frontend_url=?")
        .bind(" https://Web.example.test:443/p%61nel/a%2Fb// ")
        .execute(&db)
        .await
        .unwrap();
    let (status, body) = metadata(app.clone()).await;
    assert_eq!(status, 200);
    assert_eq!(
        body["authorization_endpoint"],
        "https://Web.example.test:443/panel/a/b/oauth/mcp/authorize"
    );
    assert_eq!(
        body["token_endpoint"],
        "https://issuer.example.test:443/api/v1/mcp/oauth/token"
    );
    sqlx::query("UPDATE panel_settings SET frontend_url=?")
        .bind("http://invalid.example.test")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        metadata(app).await,
        (
            503,
            json!({"error":"server_error","error_description":"MCP authorization page is not configured correctly"})
        )
    );
}

#[tokio::test]
async fn public_mcp_resource_metadata_uses_configured_origin_and_exact_preflight() {
    let (_dir, app, _db) = fixture().await;
    let resource = "https://mcp.example.test:443/api/v1/mcp";
    let enabled = app.clone().layer(axum::Extension(
        easyapi::McpResource::parse(resource).unwrap().unwrap(),
    ));
    for path in [
        "/.well-known/oauth-protected-resource",
        "/.well-known/oauth-protected-resource/api/v1/mcp",
    ] {
        for (router, status, expected) in [
            (
                &app,
                503,
                json!({"error":"server_error","error_description":"MCP is disabled; set MCP_PUBLIC_URL to enable it"}),
            ),
            (
                &enabled,
                200,
                json!({"resource":resource,"authorization_servers":["https://mcp.example.test:443"],"scopes_supported":["mcp"],"bearer_methods_supported":["header"],"resource_name":"Sub2API management"}),
            ),
        ] {
            let request = Request::builder()
                .uri(path)
                .header("host", "caller.example.test")
                .header("x-forwarded-host", "caller.example.test")
                .body(Body::empty())
                .unwrap();
            let res = router.clone().oneshot(request).await.unwrap();
            assert_eq!(res.status(), status);
            assert_eq!(res.headers()["access-control-allow-origin"], "*");
            assert!(
                !res.headers()
                    .contains_key("access-control-allow-credentials")
            );
            if status == 503 {
                assert_eq!(res.headers()["cache-control"], "no-store");
                assert_eq!(res.headers()["pragma"], "no-cache");
            }
            let body: Value =
                serde_json::from_slice(&to_bytes(res.into_body(), 2048).await.unwrap()).unwrap();
            assert_eq!(body, expected);
        }
        for (method, status) in [("GET", 204), ("POST", 403)] {
            let request = Request::builder()
                .method("OPTIONS")
                .uri(path)
                .header("access-control-request-method", method)
                .body(Body::empty())
                .unwrap();
            let res = app.clone().oneshot(request).await.unwrap();
            assert_eq!(res.status(), status);
            if status == 204 {
                assert_eq!(
                    res.headers()["access-control-allow-methods"],
                    "GET, OPTIONS"
                );
            }
        }
    }
}

#[test]
fn mcp_resource_url_matches_deployment_contract() {
    use easyapi::McpResource;
    assert!(McpResource::parse("  ").unwrap().is_none());
    for origin in [
        "HTTPS://API.Example.COM:443",
        "http://localhost:8080",
        "http://127.0.0.2",
        "http://[::1]:8080",
        "http://[::ffff:127.0.0.2]",
    ] {
        assert!(
            McpResource::parse(&format!("{origin}/api/v1/mcp"))
                .unwrap()
                .is_some()
        );
    }
    for raw in [
        "//example.com/api/v1/mcp",
        "https:///api/v1/mcp",
        "https://:443/api/v1/mcp",
        "https://*.example.com/api/v1/mcp",
        "http://localhost.example.com/api/v1/mcp",
        "http://10.0.0.1/api/v1/mcp",
        "http://[::2]/api/v1/mcp",
        "ftp://localhost/api/v1/mcp",
        "https://example.com/api/v1/mcp/",
        "https://example.com/api/v1/%6dcp",
        "https://example.com/api/v1/mcp?",
        "https://example.com/api/v1/mcp#",
        "https://user@example.com/api/v1/mcp",
        "https://example.com:0/api/v1/mcp",
        "https://example.com:65536/api/v1/mcp",
        "https://example.com:invalid/api/v1/mcp",
        "http://[::1%25eth0]/api/v1/mcp",
        "https://example.com/../api/v1/mcp",
    ] {
        assert!(McpResource::parse(raw).is_err(), "{raw}");
    }
}

#[tokio::test]
async fn mcp_connection_config_requires_login_and_explicit_deployment_url() {
    let (_dir, app, _db) = fixture().await;
    let path = "user/mcp/config";
    assert_eq!(api(&app, "GET", path, None, None).await.0, 401);
    let login = login(&app, "b").await;
    let (status, data) = api(&app, "GET", path, None, login["access_token"].as_str()).await;
    assert_eq!(status, 503);
    assert_eq!(
        data,
        json!({"code":503,"message":"MCP is disabled; set MCP_PUBLIC_URL to enable it"})
    );
}

#[tokio::test]
async fn own_mcp_authorizations_keep_scope_fingerprint_and_first_revocation() {
    let (_dir, app, db) = fixture().await;
    let owner = login(&app, "b").await;
    let other = login(&app, "a").await;
    let jwt = owner["access_token"].as_str();
    let (email, hash, version): (String, String, i64) =
        sqlx::query_as("SELECT email,password_hash,token_version FROM users WHERE id='b'")
            .fetch_one(&db)
            .await
            .unwrap();
    let digest = Sha256::digest(format!("{email}\n{hash}").as_bytes());
    let fingerprint = (i64::from_be_bytes(digest[..8].try_into().unwrap()) & i64::MAX) ^ version;
    for (id, scope, v) in [
        ("mine", "user", fingerprint),
        ("demoted", "admin", fingerprint),
        ("stale", "user", fingerprint ^ 1),
    ] {
        sqlx::query("INSERT INTO mcp_oauth_grants(id,client_id,client_name,user_id,token_version,resource,scope,created_at_us,expires_at_us) VALUES(?,'fixture','Fixture','b',?,'local',?,123456,2000000)").bind(id).bind(v).bind(scope).execute(&db).await.unwrap();
    }
    let path = "user/mcp/grants";
    assert_eq!(api(&app, "GET", path, None, None).await.0, 401);
    let (code, page) = api(&app, "GET", path, None, jwt).await;
    assert_eq!(code, 200);
    let rows = page["data"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    for row in rows {
        assert_eq!(row["invalidated"], row["id"] != "mine");
        assert_eq!(row["created_at"], "1970-01-01T00:00:00.123456Z");
        assert!(row.get("resource").is_none() && row.get("token_version").is_none());
    }
    assert_eq!(
        api(
            &app,
            "DELETE",
            "user/mcp/grants/mine",
            None,
            other["access_token"].as_str()
        )
        .await
        .0,
        404
    );
    let mut first = None;
    for _ in 0..2 {
        assert_eq!(
            api(&app, "DELETE", "user/mcp/grants/mine", None, jwt)
                .await
                .1["data"]["revoked"],
            true
        );
        let stamp: i64 =
            sqlx::query_scalar("SELECT revoked_at_us FROM mcp_oauth_grants WHERE id='mine'")
                .fetch_one(&db)
                .await
                .unwrap();
        assert_eq!(*first.get_or_insert(stamp), stamp);
    }
}
