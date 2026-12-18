use super::*;
use axum::http::HeaderMap;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};

async fn configure(app: &Router) {
    let admin = login(app, "a").await;
    let (status, _) = api(
        app,
        "PUT",
        "admin/settings",
        Some(json!({
            "wechat_connect_enabled": true,
            "wechat_connect_open_enabled": true,
            "wechat_connect_open_app_id": "fixture-open",
            "wechat_connect_open_app_secret": "synthetic-only",
            "wechat_connect_mp_enabled": true,
            "wechat_connect_mp_app_id": "fixture-mp",
            "wechat_connect_mp_app_secret": "synthetic-only",
            "wechat_connect_mode": "mp",
            "wechat_connect_scopes": "snsapi_base",
            "wechat_connect_redirect_url": "https://panel.example.test/callback"
        })),
        admin["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200);
}

fn cookie<'a>(headers: &'a HeaderMap, name: &str) -> &'a str {
    headers
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|v| v.split_once('=').is_some_and(|(key, _)| key == name))
        .unwrap()
}

fn value(line: &str) -> String {
    let (_, encoded) = line.split(';').next().unwrap().split_once('=').unwrap();
    String::from_utf8(URL_SAFE_NO_PAD.decode(encoded).unwrap()).unwrap()
}

#[tokio::test]
async fn wechat_start_selects_channel_and_correlates_authorization_state() {
    let (_dir, app, _) = fixture().await;
    let submit = |method: &str, user_agent: &str, query: &str| {
        app.clone().oneshot(
            Request::builder()
                .method(method)
                .uri(format!("/api/v1/auth/oauth/wechat/start?{query}"))
                .header("user-agent", user_agent)
                .header("x-forwarded-proto", "https")
                .body(Body::empty())
                .unwrap(),
        )
    };
    assert_eq!(submit("GET", "desktop", "").await.unwrap().status(), 404);
    configure(&app).await;
    assert_eq!(
        submit("GET", "desktop", "mode=mobile")
            .await
            .unwrap()
            .status(),
        400
    );
    for (method, agent, query, endpoint, id, scope) in [
        (
            "GET",
            "desktop",
            "",
            "/connect/qrconnect",
            "fixture-open",
            "snsapi_login",
        ),
        (
            "POST",
            "MicroMessenger",
            "",
            "/connect/oauth2/authorize",
            "fixture-mp",
            "snsapi_base",
        ),
        (
            "GET",
            "MicroMessenger",
            "mode=open",
            "/connect/qrconnect",
            "fixture-open",
            "snsapi_login",
        ),
    ] {
        let res = submit(method, agent, query).await.unwrap();
        let state_cookie = cookie(res.headers(), "wechat_oauth_state");
        let browser = cookie(res.headers(), "oauth_pending_browser_session");
        for (line, path) in [
            (state_cookie, "Path=/api/v1/auth/oauth/wechat"),
            (browser, "Path=/api/v1/auth/oauth"),
        ] {
            for attr in [path, "Secure", "SameSite=Lax", "Max-Age=600", "HttpOnly"] {
                assert!(line.split("; ").any(|v| v == attr));
            }
        }
        let state = value(state_cookie);
        assert!(!state.is_empty());
        let target = if method == "GET" {
            assert_eq!(res.status(), 302);
            res.headers()["location"].to_str().unwrap().to_owned()
        } else {
            assert_eq!(res.status(), 200);
            let doc: Value =
                serde_json::from_slice(&to_bytes(res.into_body(), 8192).await.unwrap()).unwrap();
            doc["data"]["authorize_url"].as_str().unwrap().to_owned()
        };
        let url = reqwest::Url::parse(&target).unwrap();
        assert_eq!(
            url.origin().ascii_serialization(),
            "https://open.weixin.qq.com"
        );
        assert_eq!(url.path(), endpoint);
        assert_eq!(url.fragment(), Some("wechat_redirect"));
        let fields: std::collections::HashMap<_, _> = url.query_pairs().collect();
        for (k, expected) in [
            ("state", state.as_str()),
            ("redirect_uri", "https://panel.example.test/callback"),
            ("appid", id),
            ("scope", scope),
            ("response_type", "code"),
        ] {
            assert_eq!(fields[k], expected);
        }
    }
}

#[tokio::test]
async fn wechat_binding_requires_current_session_even_with_login_query() {
    let (_dir, app, _) = fixture().await;
    configure(&app).await;
    let start = |cookie_pair: &str| {
        app.clone().oneshot(
            Request::builder()
                .uri("/api/v1/auth/oauth/wechat/bind/start?intent=login")
                .header("cookie", cookie_pair)
                .body(Body::empty())
                .unwrap(),
        )
    };
    for pair in ["", "oauth_bind_access_token=synthetic-invalid"] {
        let res = start(pair).await.unwrap();
        assert_eq!(res.status(), 401);
        assert!(cookie(res.headers(), "oauth_bind_access_token").contains("Max-Age=0"));
    }
    let session = login(&app, "b").await;
    let prepared = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/oauth/bind-token")
                .header(
                    "authorization",
                    format!("Bearer {}", session["access_token"].as_str().unwrap()),
                )
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(prepared.status(), 204);
    let pair = cookie(prepared.headers(), "oauth_bind_access_token")
        .split(';')
        .next()
        .unwrap();
    let res = start(pair).await.unwrap();
    assert_eq!(res.status(), 302);
    assert_eq!(
        value(cookie(res.headers(), "wechat_oauth_intent")),
        "bind_current_user"
    );
    assert!(!value(cookie(res.headers(), "wechat_oauth_bind_user")).is_empty());
    assert!(cookie(res.headers(), "oauth_bind_access_token").contains("Max-Age=0"));
}

#[tokio::test]
async fn wechat_start_guard_precedes_post_limit_and_get_does_not_consume_it() {
    let (_dir, app, db) = fixture().await;
    let start = |method: &str, path: &str| {
        app.clone().oneshot(
            Request::builder()
                .method(method)
                .uri(format!("/api/v1/auth/oauth/wechat/{path}"))
                .body(Body::empty())
                .unwrap(),
        )
    };
    sqlx::query("UPDATE panel_settings SET backend_mode_enabled=1")
        .execute(&db)
        .await
        .unwrap();
    for (method, path) in [("POST", "start"), ("GET", "start"), ("GET", "bind/start")] {
        assert_eq!(start(method, path).await.unwrap().status(), 403);
    }
    sqlx::query("UPDATE panel_settings SET backend_mode_enabled=0")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        start("GET", "start?mode=mobile").await.unwrap().status(),
        400
    );
    for _ in 0..20 {
        assert_eq!(start("GET", "start").await.unwrap().status(), 404);
        assert_eq!(start("POST", "start").await.unwrap().status(), 404);
    }
    assert_eq!(start("POST", "start").await.unwrap().status(), 429);
    assert_eq!(start("GET", "start").await.unwrap().status(), 404);
}

#[tokio::test]
async fn callback_returns_to_original_page_and_clears_only_attempted_flows() {
    let (_dir, app, _) = fixture().await;
    configure(&app).await;
    for (query, browser_cookies, expected, cleared) in [
        ("error=access_denied", "", "provider_error", false),
        ("state=state", "", "missing_params", false),
        ("code=fixture&state=state", "", "invalid_state", true),
        (
            "code=fixture&state=state",
            "wechat_oauth_state=c3RhdGU",
            "missing_browser_session",
            true,
        ),
    ] {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/auth/oauth/wechat/callback?{query}"))
                    .header("cookie", browser_cookies)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), 302);
        let location = res.headers()["location"].to_str().unwrap();
        let (page, fragment) = location.split_once('#').unwrap();
        assert_eq!(page, "/auth/wechat/callback");
        assert!(
            form_urlencoded::parse(fragment.as_bytes())
                .any(|(name, value)| name == "error" && value == expected)
        );
        assert_eq!(
            res.headers().get_all("set-cookie").iter().count(),
            if cleared { 6 } else { 0 }
        );
        assert_eq!(res.headers()["cache-control"], "no-store");
    }
}
