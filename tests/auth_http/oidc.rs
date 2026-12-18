use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};

#[tokio::test]
async fn settings_drive_oidc_authorization_and_preserve_the_secret_on_partial_updates() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let b = login_only(&app, "b").await;
    let save = |input| {
        api(
            &app,
            "PUT",
            "admin/settings",
            Some(input),
            a["access_token"].as_str(),
        )
    };
    let cfg = json!({
        "oidc_connect_enabled":true,"oidc_connect_provider_name":"Example","oidc_connect_client_id":"example-client",
        "oidc_connect_issuer_url":"https://issuer.example.test","oidc_connect_client_secret":"fixture-secret",
        "oidc_connect_authorize_url":"https://issuer.example.test/auth?display=page&state=old",
        "oidc_connect_token_url":"https://issuer.example.test/token","oidc_connect_jwks_url":"https://issuer.example.test/jwks",
        "oidc_connect_redirect_url":"https://panel.example.test/api/v1/auth/oauth/oidc/callback",
        "oidc_connect_use_pkce":true,"oidc_connect_validate_id_token":true
    });
    assert_eq!(
        api(
            &app,
            "PUT",
            "admin/settings",
            Some(cfg.clone()),
            b["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    let (status, saved) = save(cfg).await;
    assert_eq!(status, 200);
    assert!(saved["data"].get("oidc_connect_client_secret").is_none());
    assert_eq!(saved["data"]["oidc_connect_client_secret_configured"], true);
    assert_eq!(
        save(json!({"oidc_connect_client_secret":"","oidc_connect_scopes":"profile"}))
            .await
            .0,
        400
    );
    assert_eq!(
        save(json!({"oidc_connect_client_secret":"","oidc_connect_provider_name":"New Name"}))
            .await
            .1["data"]["oidc_connect_client_secret_configured"],
        true
    );
    let public = api(&app, "GET", "settings/public", None, None).await.1;
    assert_eq!(public["data"]["oidc_oauth_provider_name"], "New Name");
    assert!(public["data"].get("oidc_connect_client_id").is_none());
    let secret: Vec<u8> = sqlx::query_scalar(
        "SELECT envelope FROM oidc_connect_settings WHERE name='oidc_connect_client_secret'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(
        !secret
            .windows(b"fixture-secret".len())
            .any(|w| w == b"fixture-secret")
    );
    for method in ["GET", "POST"] {
        let req = Request::builder()
            .method(method)
            .uri("/api/v1/auth/oauth/oidc/start?redirect=%2Fprofile")
            .header("x-forwarded-proto", "https")
            .body(Body::empty())
            .unwrap();
        let response = app.clone().oneshot(req).await.unwrap();
        let mut cookies = std::collections::HashMap::new();
        for c in response.headers().get_all("set-cookie") {
            let line = c.to_str().unwrap();
            assert!(line.contains("HttpOnly") && line.contains("Secure"));
            let (k, v) = line.split(';').next().unwrap().split_once('=').unwrap();
            cookies.insert(
                k.to_owned(),
                String::from_utf8(URL_SAFE_NO_PAD.decode(v).unwrap()).unwrap(),
            );
        }
        let target = if method == "GET" {
            assert_eq!(response.status(), 302);
            response.headers()["location"].to_str().unwrap().to_owned()
        } else {
            assert_eq!(response.status(), 200);
            let body: Value =
                serde_json::from_slice(&to_bytes(response.into_body(), 8192).await.unwrap())
                    .unwrap();
            body["data"]["authorize_url"].as_str().unwrap().to_owned()
        };
        let url = reqwest::Url::parse(&target).unwrap();
        let query: std::collections::HashMap<_, _> = url.query_pairs().collect();
        assert_eq!(query["display"], "page");
        assert_eq!(query["client_id"], "example-client");
        assert_eq!(query["state"], cookies["oidc_oauth_state"]);
        assert_eq!(query["nonce"], cookies["oidc_oauth_nonce"]);
        assert_eq!(
            query["code_challenge"],
            URL_SAFE_NO_PAD.encode(Sha256::digest(&cookies["oidc_oauth_verifier"]))
        );
        assert_eq!(query["code_challenge_method"], "S256");
        assert_eq!(cookies["oidc_oauth_redirect"], "/profile");
        assert!(!query.contains_key("client_secret"));
    }
    assert_eq!(
        api(&app, "GET", "auth/oauth/oidc/bind/start", None, None)
            .await
            .0,
        401
    );
    assert_eq!(save(json!({"oidc_connect_enabled":false})).await.0, 200);
    assert_eq!(
        api(&app, "GET", "auth/oauth/oidc/start", None, None)
            .await
            .1["reason"],
        "OAUTH_DISABLED"
    );
}

#[tokio::test]
async fn profile_unbind_preserves_last_method_and_revokes_sessions_only_after_removal() {
    let (_dir, app, db) = fixture().await;
    let first = login_only(&app, "b").await;
    let jwt = first["access_token"].as_str();
    let path = "user/account-bindings/oidc";
    assert_eq!(api(&app, "DELETE", path, None, None).await.0, 401);
    assert_eq!(
        api(&app, "DELETE", "user/account-bindings/email", None, jwt)
            .await
            .0,
        400
    );
    assert_eq!(api(&app, "DELETE", path, None, jwt).await.0, 200);
    for (key, owner) in [("own", "b"), ("other", "a")] {
        sqlx::query("INSERT INTO profile_identity_sources(identity_id,user_id,provider,provider_key,sort_time_us,display_name_hash,avatar_url_hash)
            VALUES(?,?,'oidc','fixture',1,zeroblob(32),zeroblob(32))")
            .bind(key).bind(owner).execute(&db).await.unwrap();
    }
    sqlx::query(
        "UPDATE users SET email='b@oidc-connect.invalid',signup_source='oidc' WHERE id='b'",
    )
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(api(&app, "DELETE", path, None, jwt).await.0, 401);
    let synthetic = login_with_address(&app, "b", "b@oidc-connect.invalid").await;
    let jwt = synthetic["access_token"].as_str();
    let (status, blocked) = api(&app, "DELETE", path, None, jwt).await;
    assert_eq!(status, 409);
    assert_eq!(blocked["reason"], "IDENTITY_UNBIND_LAST_METHOD");
    let before = api(&app, "GET", "user/profile", None, jwt).await.1;
    assert_eq!(before["data"]["oidc_bound"], true);
    assert_eq!(before["data"]["identities"]["oidc"]["can_unbind"], false);
    sqlx::query("UPDATE users SET email='b@example.test',signup_source='email' WHERE id='b'")
        .execute(&db)
        .await
        .unwrap();
    let first = login_only(&app, "b").await;
    let second = login_only(&app, "b").await;
    let jwt = first["access_token"].as_str();
    let (status, after) = api(&app, "DELETE", path, None, jwt).await;
    assert_eq!(status, 200);
    assert_eq!(after["data"]["oidc_bound"], false);
    assert_eq!(after["data"]["identities"]["oidc"]["bound_count"], 0);
    for token in [jwt, second["access_token"].as_str()] {
        assert_eq!(api(&app, "GET", "user/profile", None, token).await.0, 401);
    }
    let owners: Vec<String> = sqlx::query_scalar(
        "SELECT user_id FROM profile_identity_sources WHERE provider='oidc' ORDER BY user_id",
    )
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(owners, ["a"]);
}

#[tokio::test]
async fn signed_oidc_callback_requires_password_before_using_a_matching_local_email() {
    use axum::{
        Form, Json,
        routing::{get, post},
    };
    use ring::{
        rand::SystemRandom,
        signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair},
    };
    use std::collections::HashMap;
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let issuer = format!("http://{}", listener.local_addr().unwrap());
    let rng = SystemRandom::new();
    let bytes = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
    let key =
        EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, bytes.as_ref(), &rng).unwrap();
    let point = key.public_key().as_ref();
    let jwks = json!({"keys":[{"kty":"EC","kid":"fixture","crv":"P-256","alg":"ES256","use":"sig","x":URL_SAFE_NO_PAD.encode(&point[1..33]),"y":URL_SAFE_NO_PAD.encode(&point[33..])}]});
    let head = URL_SAFE_NO_PAD.encode(br#"{"alg":"ES256","kid":"fixture"}"#);
    let claims = json!({"iss":issuer,"sub":"fixture-subject","aud":["fixture-client","audience-2"],"azp":"fixture-client",
        "nonce":"fixture-nonce","exp":jsonwebtoken::get_current_timestamp()+600,"email":"b@example.test","email_verified":true});
    let input = format!(
        "{}.{}",
        head,
        URL_SAFE_NO_PAD.encode(serde_json::to_vec(&claims).unwrap())
    );
    let signed = format!(
        "{input}.{}",
        URL_SAFE_NO_PAD.encode(key.sign(&rng, input.as_bytes()).unwrap().as_ref())
    );
    let provider = Router::new()
        .route("/keys", get(move || async move { Json(jwks) }))
        .route(
            "/token",
            post(move |Form(f): Form<HashMap<String, String>>| {
                let signed = signed.clone();
                async move {
                    assert_eq!(f["code_verifier"], "fixture-verifier");
                    assert_eq!(f["client_id"], "fixture-client");
                    assert!(!f.contains_key("client_secret"));
                    format!("token_type=Bearer&id_token={signed}")
                }
            }),
        );
    let server = tokio::spawn(async move {
        axum::serve(listener, provider).await.unwrap();
    });
    let config = json!({"oidc_connect_enabled":true,"oidc_connect_client_id":"fixture-client","oidc_connect_token_auth_method":"none",
        "oidc_connect_issuer_url":issuer,"oidc_connect_authorize_url":format!("{issuer}/authorize"),"oidc_connect_token_url":format!("{issuer}/token"),
        "oidc_connect_jwks_url":format!("{issuer}/keys"),"oidc_connect_redirect_url":"http://panel.example.test/api/v1/auth/oauth/oidc/callback",
        "oidc_connect_validate_id_token":true,"oidc_connect_use_pkce":true,"oidc_connect_require_email_verified":true});
    assert_eq!(
        api(
            &app,
            "PUT",
            "admin/settings",
            Some(config),
            admin["access_token"].as_str()
        )
        .await
        .0,
        200
    );
    let callback = |nonce: &str| {
        let cookies = [
            ("oidc_oauth_state", "fixture-state"),
            ("oidc_oauth_nonce", nonce),
            ("oidc_oauth_verifier", "fixture-verifier"),
            ("oauth_pending_browser_session", "fixture-browser"),
        ]
        .map(|(k, v)| format!("{k}={}", URL_SAFE_NO_PAD.encode(v)))
        .join("; ");
        app.clone().oneshot(
            Request::builder()
                .uri("/api/v1/auth/oauth/oidc/callback?state=fixture-state&code=fixture-code")
                .header("cookie", cookies)
                .body(Body::empty())
                .unwrap(),
        )
    };
    let rejected = callback("wrong-nonce").await.unwrap();
    assert_eq!(rejected.status(), 302);
    assert!(
        rejected.headers()["location"]
            .to_str()
            .unwrap()
            .contains("error=invalid_id_token")
    );
    let response = callback("fixture-nonce").await.unwrap();
    assert_eq!(response.headers()["location"], "/auth/oidc/callback");
    let session = response
        .headers()
        .get_all("set-cookie")
        .iter()
        .find_map(|v| {
            v.to_str()
                .unwrap()
                .split(';')
                .next()
                .unwrap()
                .strip_prefix("oauth_pending_session=")
        })
        .unwrap();
    let cookies = format!(
        "oauth_pending_session={session}; oauth_pending_browser_session={}",
        URL_SAFE_NO_PAD.encode("fixture-browser")
    );
    let submit = |path: &str, body: Value| {
        app.clone().oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/auth/oauth/{path}"))
                .header("cookie", &cookies)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
    };
    let choice = submit("pending/exchange", json!({})).await.unwrap();
    let data: Value =
        serde_json::from_slice(&to_bytes(choice.into_body(), 32768).await.unwrap()).unwrap();
    assert_eq!(data["data"]["choice_reason"], "compat_email_match");
    assert!(data["data"].get("access_token").is_none());
    let credentials = json!({"email":"b@example.test","password":"test-password-only"});
    assert_eq!(
        submit("wechat/bind-login", credentials.clone())
            .await
            .unwrap()
            .status(),
        400
    );
    let bound = submit("oidc/bind-login", credentials).await.unwrap();
    assert_eq!(bound.status(), 200);
    let owner:String=sqlx::query_scalar("SELECT user_id FROM profile_identity_sources JOIN oidc_oauth_identities USING(identity_id)").fetch_one(&db).await.unwrap();
    assert_eq!(owner, "b");
    assert_ne!(
        submit("pending/exchange", json!({}))
            .await
            .unwrap()
            .status(),
        200
    );
    server.abort();
}
