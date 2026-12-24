use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};

#[tokio::test]
async fn logout_clears_scoped_cookies_and_consumes_only_matching_pending_registration() {
    use sha2::{Digest, Sha256};
    let (_dir, app, db) = fixture().await;
    sqlx::query("INSERT INTO pending_email_registrations(session_digest,browser_digest,provider,subject,email,metadata,redirect,frontend_callback,expires_at) VALUES(?,?,'github','fixture','new@example.test','{}','/dashboard','/auth/oauth/callback',unixepoch()+900)")
        .bind(Sha256::digest(b"logout").to_vec()).bind(Sha256::digest(b"browser").to_vec()).execute(&db).await.unwrap();
    for (browser, expected) in [
        (None, false),
        (Some("another"), false),
        (Some("browser"), true),
        (Some("browser"), true),
    ] {
        let mut req = Request::builder()
            .method("POST")
            .uri("/api/v1/auth/logout")
            .header("x-forwarded-proto", "https");
        if let Some(key) = browser {
            req = req.header(
                "cookie",
                format!(
                    "oauth_pending_session={}; oauth_pending_browser_session={}",
                    URL_SAFE_NO_PAD.encode("logout"),
                    URL_SAFE_NO_PAD.encode(key)
                ),
            );
        }
        let res = app
            .clone()
            .oneshot(req.body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), 200);
        let cookies: Vec<_> = res
            .headers()
            .get_all("set-cookie")
            .iter()
            .map(|v| v.to_str().unwrap())
            .collect();
        // Also clear the four scoped DingTalk cookies on logout.
        assert_eq!(cookies.len(), 18 + 4);
        for (name, path) in [
            ("oauth_pending_session", "/api/v1/auth/oauth"),
            ("oauth_pending_browser_session", "/api/v1/auth/oauth"),
            ("dingtalk_oauth_state", "/api/v1/auth/oauth/dingtalk"),
            ("dingtalk_oauth_redirect", "/api/v1/auth/oauth/dingtalk"),
            ("dingtalk_oauth_intent", "/api/v1/auth/oauth/dingtalk"),
            ("dingtalk_oauth_bind_user", "/api/v1/auth/oauth/dingtalk"),
            ("oidc_oauth_verifier", "/api/v1/auth/oauth/oidc"),
            ("wechat_oauth_bind_user", "/api/v1/auth/oauth/wechat"),
            (
                "wechat_payment_oauth_context",
                "/api/v1/auth/oauth/wechat/payment",
            ),
        ] {
            let line = cookies
                .iter()
                .find(|line| line.starts_with(&format!("{name}=;")))
                .unwrap();
            for attr in [
                format!("Path={path}"),
                "Max-Age=0".into(),
                "HttpOnly".into(),
                "SameSite=Lax".into(),
                "Secure".into(),
            ] {
                assert!(line.split("; ").any(|part| part == attr));
            }
        }
        assert_eq!(
            sqlx::query_scalar::<_, bool>(
                "SELECT consumed_at IS NOT NULL FROM pending_email_registrations"
            )
            .fetch_one(&db)
            .await
            .unwrap(),
            expected
        );
    }
}

#[tokio::test]
async fn pending_invitation_requirement_follows_live_signup_policy() {
    use sha2::{Digest, Sha256};
    let (_dir, app, db) = fixture().await;
    sqlx::query("INSERT INTO pending_email_registrations(session_digest,browser_digest,provider,subject,email,metadata,redirect,frontend_callback,expires_at) VALUES(?,?,'github','fixture','new@example.test','{}','/dashboard','/auth/oauth/callback',unixepoch()+900)")
        .bind(Sha256::digest(b"invitation").to_vec()).bind(Sha256::digest(b"browser").to_vec()).execute(&db).await.unwrap();
    let cookie = format!(
        "oauth_pending_session={}; oauth_pending_browser_session={}",
        URL_SAFE_NO_PAD.encode("invitation"),
        URL_SAFE_NO_PAD.encode("browser")
    );
    let request = |path: &str, input: Value| {
        let req = Request::builder()
            .method("POST")
            .uri(format!("/api/v1/auth/oauth/{path}"))
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(input.to_string()))
            .unwrap();
        app.clone().oneshot(req)
    };
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1);
        INSERT OR REPLACE INTO registration_settings VALUES('registration_enabled','true'),('invitation_code_enabled','true'),('affiliate_user_visible','true');
        INSERT INTO user_affiliates(user_id,aff_code,created_us,updated_us) VALUES('a','INVITER',0,0);").execute(&db).await.unwrap();
    for (enabled, visible, rate, required) in [
        (true, true, "0", false),
        (false, true, "8", true),
        (true, false, "8", true),
        (false, false, "8", true),
    ] {
        sqlx::query(
            "INSERT OR REPLACE INTO affiliate_reward_settings VALUES('affiliate_rebate_rate',?)",
        )
        .bind(rate)
        .execute(&db)
        .await
        .unwrap();
        sqlx::query("UPDATE wallet_recharge_policy SET affiliate_enabled=?")
            .bind(enabled)
            .execute(&db)
            .await
            .unwrap();
        sqlx::query("UPDATE registration_settings SET value=? WHERE name='affiliate_user_visible'")
            .bind(visible.to_string())
            .execute(&db)
            .await
            .unwrap();
        let res = request("pending/exchange", json!({})).await.unwrap();
        assert_eq!(res.status(), 200);
        let doc: Value =
            serde_json::from_slice(&to_bytes(res.into_body(), 8192).await.unwrap()).unwrap();
        assert_eq!(doc["data"]["invitation_required"], required);
    }
    let submit = |input| request("github/complete-registration", input);
    for (code, reason) in [
        ("", "INVITATION_CODE_REQUIRED"),
        ("UNASSIGNED", "INVITATION_CODE_INVALID"),
    ] {
        let res = submit(json!({"password":"fixture-password","invitation_code":code}))
            .await
            .unwrap();
        assert_eq!(res.status(), 400);
        let doc: Value =
            serde_json::from_slice(&to_bytes(res.into_body(), 8192).await.unwrap()).unwrap();
        assert_eq!(doc["reason"], reason);
    }
    let res = submit(json!({"password":"fixture-password","invitation_code":"INVITER"}))
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    let inviter:String=sqlx::query_scalar("SELECT inviter_id FROM user_affiliates JOIN users ON users.id=user_id WHERE email='new@example.test'").fetch_one(&db).await.unwrap();
    assert_eq!(inviter, "a");
}

#[tokio::test]
async fn provider_registration_consumes_once_and_rolls_back_session_errors() {
    use sha2::{Digest, Sha256};
    let (_dir, app, db) = fixture().await;
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT OR REPLACE INTO registration_settings VALUES('registration_enabled','true')",
    )
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO pending_email_registrations(session_digest,browser_digest,provider,subject,email,metadata,redirect,frontend_callback,expires_at) VALUES(?,?,'google','verified','new@example.test','{}','/dashboard','/auth/oauth/callback',unixepoch()+900)")
        .bind(Sha256::digest(b"registration").to_vec()).bind(Sha256::digest(b"browser").to_vec()).execute(&db).await.unwrap();
    let submit = |provider: &str| {
        let req = Request::builder()
            .method("POST")
            .uri(format!(
                "/api/v1/auth/oauth/{provider}/complete-registration"
            ))
            .header(
                "cookie",
                format!(
                    "oauth_pending_session={}; oauth_pending_browser_session={}",
                    URL_SAFE_NO_PAD.encode("registration"),
                    URL_SAFE_NO_PAD.encode("browser")
                ),
            )
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"password":"fixture-password","email":"other@example.test"}"#,
            ))
            .unwrap();
        app.clone().oneshot(req)
    };
    assert_eq!(submit("github").await.unwrap().status(), 400);
    sqlx::query("CREATE TRIGGER reject_registered_session BEFORE INSERT ON auth_sessions BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    assert!(submit("google").await.unwrap().status().is_server_error());
    let count = || {
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM users WHERE email IN ('new@example.test','other@example.test')",
        )
        .fetch_one(&db)
    };
    assert_eq!(count().await.unwrap(), 0);
    sqlx::query("DROP TRIGGER reject_registered_session")
        .execute(&db)
        .await
        .unwrap();
    let (a, b) = tokio::join!(submit("google"), submit("google"));
    let (a, b) = (a.unwrap(), b.unwrap());
    let (success, replay) = if a.status() == 200 { (a, b) } else { (b, a) };
    assert_eq!(success.status(), 200);
    assert_eq!(replay.status(), 401);
    assert_eq!(success.headers().get_all("set-cookie").iter().count(), 2);
    let doc: Value =
        serde_json::from_slice(&to_bytes(success.into_body(), 8192).await.unwrap()).unwrap();
    assert!(doc["access_token"].is_string() && doc["refresh_token"].is_string());
    assert_eq!(count().await.unwrap(), 1);
    let email:String=sqlx::query_scalar("SELECT email FROM users JOIN email_oauth_identities ON users.id=user_id WHERE provider_type='google' AND provider_subject='verified'").fetch_one(&db).await.unwrap();
    assert_eq!(email, "new@example.test");
}

#[tokio::test]
async fn pending_registration_exchange_is_browser_bound_and_repeatable() {
    use sha2::{Digest, Sha256};
    let (_dir, app, db) = fixture().await;
    sqlx::query("INSERT INTO pending_email_registrations(session_digest,browser_digest,provider,subject,email,metadata,redirect,frontend_callback,expires_at) VALUES(?,?,'github','fixture','new@example.test',?, '/dashboard','/auth/oauth/callback',unixepoch()+900)")
        .bind(Sha256::digest(b"session").to_vec()).bind(Sha256::digest(b"browser").to_vec())
        .bind(r#"{"display_name":"Suggested","email_verified":true}"#).execute(&db).await.unwrap();
    let exchange = |browser: &str| {
        let req = Request::builder()
            .method("POST")
            .uri("/api/v1/auth/oauth/pending/exchange")
            .header(
                "cookie",
                format!(
                    "oauth_pending_session={}; oauth_pending_browser_session={}",
                    URL_SAFE_NO_PAD.encode("session"),
                    URL_SAFE_NO_PAD.encode(browser)
                ),
            )
            .header("content-type", "application/json")
            .body(Body::from(r#"{"adopt_display_name":true}"#))
            .unwrap();
        app.clone().oneshot(req)
    };
    for _ in 0..2 {
        let res = exchange("browser").await.unwrap();
        assert_eq!(res.status(), 200);
        let doc: Value =
            serde_json::from_slice(&to_bytes(res.into_body(), 8192).await.unwrap()).unwrap();
        assert_eq!(doc["data"]["step"], "choose_account_action_required");
        assert_eq!(doc["data"]["suggested_display_name"], "Suggested");
        assert!(doc["data"].get("access_token").is_none());
    }
    let mismatch = exchange("other").await.unwrap();
    assert_eq!(mismatch.status(), 401);
    assert_eq!(mismatch.headers().get_all("set-cookie").iter().count(), 2);
    sqlx::query("UPDATE pending_email_registrations SET expires_at=unixepoch()-1")
        .execute(&db)
        .await
        .unwrap();
    let expired = exchange("browser").await.unwrap();
    assert_eq!(expired.status(), 401);
    let doc: Value =
        serde_json::from_slice(&to_bytes(expired.into_body(), 8192).await.unwrap()).unwrap();
    assert_eq!(doc["reason"], "PENDING_AUTH_SESSION_EXPIRED");
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM auth_sessions")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn callback_validates_browser_state_before_exchange() {
    let (_dir, app, db) = fixture().await;
    sqlx::query("UPDATE email_oauth_settings SET enabled='true',client_id='fixture',secret_envelope=randomblob(40),secret_configured=1,redirect_url='https://example.test/api/v1/auth/oauth/github/callback' WHERE provider='github'").execute(&db).await.unwrap();
    for (query, cookie, reason, clears) in [
        ("error=access_denied", "", "provider_error", false),
        ("code=test", "", "missing_params", false),
        ("code=test&state=test", "", "invalid_state", true),
        (
            "code=test&state=test",
            "email_oauth_state=dGVzdA; email_oauth_provider=Z29vZ2xl",
            "invalid_state",
            true,
        ),
    ] {
        let req = Request::builder()
            .uri(format!("/api/v1/auth/oauth/github/callback?{query}"))
            .header("cookie", cookie)
            .body(Body::empty())
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status(), 302);
        let (path, fragment) = res.headers()["location"]
            .to_str()
            .unwrap()
            .split_once('#')
            .unwrap();
        assert_eq!(path, "/auth/oauth/callback");
        assert!(
            form_urlencoded::parse(fragment.as_bytes())
                .any(|(key, val)| key == "error" && val == reason)
        );
        let cookies = res.headers().get_all("set-cookie");
        assert_eq!(cookies.iter().count(), if clears { 5 } else { 0 });
        assert!(
            cookies
                .iter()
                .all(|v| v.to_str().unwrap().contains("Max-Age=0"))
        );
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM auth_sessions")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn start_guards_run_before_issuing_cookies() {
    let (_dir, app, db) = fixture().await;
    sqlx::query("INSERT OR REPLACE INTO captcha_public_settings(name,value) VALUES('tencent_captcha_enabled','true')").execute(&db).await.unwrap();
    for backend_only in [false, true] {
        sqlx::query("UPDATE panel_settings SET backend_mode_enabled=?")
            .bind(backend_only)
            .execute(&db)
            .await
            .unwrap();
        for method in ["POST", "GET"] {
            let req = Request::builder()
                .method(method)
                .uri("/api/v1/auth/oauth/google/start")
                .body(Body::empty())
                .unwrap();
            let res = app.clone().oneshot(req).await.unwrap();
            assert_eq!(res.status().as_u16(), if backend_only { 403 } else { 503 });
            assert!(!res.headers().contains_key("set-cookie"));
        }
    }
}

#[tokio::test]
async fn email_oauth_start_returns_provider_url_and_scoped_cookies() {
    let (_dir, app, _) = fixture().await;
    let path = "auth/oauth/github/start";
    assert_eq!(
        api(&app, "POST", path, Some(json!({})), None).await.1["reason"],
        "OAUTH_DISABLED"
    );
    let admin = login(&app, "a").await;
    let save = |input| {
        api(
            &app,
            "PUT",
            "admin/settings",
            Some(input),
            admin["access_token"].as_str(),
        )
    };
    assert_eq!(
        save(json!({"github_oauth_enabled":true,"github_oauth_client_id":"example"}))
            .await
            .0,
        200
    );
    assert_eq!(
        api(&app, "POST", path, None, None).await.1["reason"],
        "OAUTH_CONFIG_INVALID"
    );
    assert_eq!(save(json!({"github_oauth_client_secret":"synthetic","github_oauth_redirect_url":"https://panel.example.test/api/v1/auth/oauth/github/callback"})).await.0,200);
    let mut states = Vec::new();
    for method in ["POST", "GET"] {
        let req = Request::builder()
            .method(method)
            .uri("/api/v1/auth/oauth/github/start?redirect=%2Fsettings&aff=CODE&promo_code=TEST")
            .header("x-forwarded-proto", "https")
            .body(Body::empty())
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        let mut cookies = std::collections::HashMap::new();
        for raw in res.headers().get_all("set-cookie") {
            let line = raw.to_str().unwrap();
            for attr in [
                "Path=/api/v1/auth/oauth",
                "Max-Age=600",
                "HttpOnly",
                "SameSite=Lax",
                "Secure",
            ] {
                assert!(line.contains(attr));
            }
            let (name, value) = line.split(';').next().unwrap().split_once('=').unwrap();
            cookies.insert(
                name.to_string(),
                String::from_utf8(URL_SAFE_NO_PAD.decode(value).unwrap()).unwrap(),
            );
        }
        assert_eq!(cookies["email_oauth_redirect"], "/settings");
        assert_eq!(cookies["email_oauth_provider"], "github");
        assert_eq!(cookies["email_oauth_affiliate"], "CODE");
        assert_eq!(cookies["oauth_promo_code"], "TEST");
        let url = if method == "GET" {
            assert_eq!(res.status(), 302);
            res.headers()["location"].to_str().unwrap().to_owned()
        } else {
            assert_eq!(res.status(), 200);
            let doc: Value =
                serde_json::from_slice(&to_bytes(res.into_body(), 8192).await.unwrap()).unwrap();
            doc["data"]["authorize_url"].as_str().unwrap().to_owned()
        };
        let uri: axum::http::Uri = url.parse().unwrap();
        assert_eq!(uri.host(), Some("github.com"));
        let axum::extract::Query(params) =
            axum::extract::Query::<std::collections::HashMap<String, String>>::try_from_uri(&uri)
                .unwrap();
        assert_eq!(params["state"], cookies["email_oauth_state"]);
        assert_eq!(params["response_type"], "code");
        assert_eq!(params["scope"], "read:user user:email");
        assert_eq!(params["client_id"], "example");
        assert_eq!(
            params["redirect_uri"],
            "https://panel.example.test/api/v1/auth/oauth/github/callback"
        );
        assert!(!params.contains_key("client_secret"));
        states.push(params["state"].clone());
    }
    assert_ne!(states[0], states[1]);
    for _ in 3..20 {
        assert_eq!(api(&app, "POST", path, None, None).await.0, 200);
    }
    assert_eq!(api(&app, "POST", path, None, None).await.0, 429);
    assert_eq!(api(&app, "GET", path, None, None).await.0, 302);
    assert_eq!(
        api(&app, "POST", "auth/oauth/google/start", None, None)
            .await
            .0,
        404
    );
}
