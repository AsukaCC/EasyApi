use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};

async fn pending(db: &sqlx::SqlitePool) {
    sqlx::query("INSERT INTO pending_email_registrations(session_digest,browser_digest,provider,subject,email,metadata,redirect,frontend_callback,expires_at)
        VALUES(?,?,'github','fixture-subject','new@example.test','{}','/dashboard','/auth/oauth/callback',unixepoch()+900)")
        .bind(Sha256::digest(b"pending").to_vec()).bind(Sha256::digest(b"browser").to_vec()).execute(db).await.unwrap();
}

async fn post(app: &Router, path: &str, browser: &str, input: Value) -> (u16, Value) {
    let req = Request::builder()
        .method("POST")
        .uri(format!("/api/v1/auth/oauth/{path}"))
        .header(
            "cookie",
            format!(
                "oauth_pending_session={}; oauth_pending_browser_session={}",
                URL_SAFE_NO_PAD.encode("pending"),
                URL_SAFE_NO_PAD.encode(browser)
            ),
        )
        .header("content-type", "application/json")
        .body(Body::from(input.to_string()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status().as_u16();
    (
        status,
        serde_json::from_slice(&to_bytes(res.into_body(), 16384).await.unwrap()).unwrap(),
    )
}

#[tokio::test]
async fn pending_choice_requires_the_selected_users_credentials() {
    let (_dir, app, db) = fixture().await;
    pending(&db).await;
    let selected = json!({"email":"b@example.test","password":"test-password-only"});
    assert_eq!(
        post(&app, "pending/send-verify-code", "other", selected.clone())
            .await
            .0,
        401
    );
    let (status, wrong_provider) =
        post(&app, "wechat/create-account", "browser", selected.clone()).await;
    assert_eq!(status, 400);
    assert!(wrong_provider.get("reason").is_none());
    let (_, choice) = post(
        &app,
        "pending/send-verify-code",
        "browser",
        selected.clone(),
    )
    .await;
    assert_eq!(choice["auth_result"], "pending_session");
    let (_, exchange) = post(
        &app,
        "pending/exchange",
        "browser",
        json!({"adopt_display_name":true}),
    )
    .await;
    assert_eq!(exchange["data"]["step"], "choose_account_action_required");
    assert!(exchange["data"].get("access_token").is_none());
    assert_eq!(
        post(
            &app,
            "github/complete-registration",
            "browser",
            selected.clone()
        )
        .await
        .0,
        400
    );
    assert_eq!(
        post(
            &app,
            "pending/bind-login",
            "browser",
            json!({"email":"a@example.test","password":"test-password-only"})
        )
        .await
        .1["reason"],
        "PENDING_AUTH_TARGET_USER_MISMATCH"
    );
    assert_eq!(
        post(
            &app,
            "pending/bind-login",
            "browser",
            json!({"email":"b@example.test","password":"different-password"})
        )
        .await
        .0,
        401
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM email_oauth_identities")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    let (status, reply) = post(&app, "pending/bind-login", "browser", selected.clone()).await;
    assert_eq!(status, 200);
    assert!(reply["access_token"].is_string());
    assert_eq!(
        sqlx::query_scalar::<_, String>(
            "SELECT user_id FROM email_oauth_identities WHERE provider_subject='fixture-subject'"
        )
        .fetch_one(&db)
        .await
        .unwrap(),
        "b"
    );
    assert_eq!(
        post(&app, "pending/bind-login", "browser", selected)
            .await
            .1["reason"],
        "PENDING_AUTH_SESSION_CONSUMED"
    );
}

#[tokio::test]
async fn pending_signup_consumes_code_and_session_only_when_creation_commits() {
    let (dir, app, db) = fixture().await;
    pending(&db).await;
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1);
        INSERT OR REPLACE INTO registration_settings(name,value) VALUES('registration_enabled','true'),('email_verify_enabled','false');").execute(&db).await.unwrap();
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let address = "new@example.test";
    let code = store.issue_signup_code(address).await.unwrap();
    let signup = |code: &str| {
        post(
            &app,
            "pending/create-account",
            "browser",
            json!({"email":address,"password":"fixture-password","verify_code":code}),
        )
    };
    assert_eq!(signup("").await.1["reason"], "EMAIL_VERIFY_REQUIRED");
    assert_eq!(signup("invalid").await.1["reason"], "INVALID_VERIFY_CODE");
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT attempts FROM signup_verification_codes")
            .fetch_one(&db)
            .await
            .unwrap(),
        1
    );
    sqlx::query("CREATE TRIGGER reject_pending_signup BEFORE INSERT ON auth_sessions BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    assert_eq!(signup(code.for_delivery()).await.0, 503);
    let after:(i64,i64,i64,bool)=sqlx::query_as("SELECT (SELECT count(*) FROM users WHERE email=?),(SELECT count(*) FROM email_oauth_identities),(SELECT count(*) FROM signup_verification_codes),consumed_at IS NULL FROM pending_email_registrations").bind(address).fetch_one(&db).await.unwrap();
    assert_eq!(after, (0, 0, 1, true));
    sqlx::query("DROP TRIGGER reject_pending_signup")
        .execute(&db)
        .await
        .unwrap();
    assert!(signup(code.for_delivery()).await.1["access_token"].is_string());
    assert_eq!(
        signup(code.for_delivery()).await.1["reason"],
        "PENDING_AUTH_SESSION_CONSUMED"
    );
}

#[tokio::test]
async fn binding_with_totp_defers_identity_and_consumes_once() {
    let (_dir, app, db) = fixture().await;
    pending(&db).await;
    mfa::seed_enabled_totp_policy(&db).await;
    let user = login_only(&app, "b").await;
    let otp = mfa::bind(&app, &db, user["access_token"].as_str().unwrap()).await;
    sqlx::query("UPDATE totp_factors SET last_step=last_step-4")
        .execute(&db)
        .await
        .unwrap();
    let (status, prompt) = post(
        &app,
        "pending/bind-login",
        "browser",
        json!({"email":"b@example.test","password":"test-password-only"}),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(prompt["data"]["requires_2fa"], true);
    let stage = || {
        sqlx::query_as::<_,(bool,i64)>("SELECT consumed_at IS NOT NULL,(SELECT count(*) FROM email_oauth_identities) FROM pending_email_registrations").fetch_one(&db)
    };
    assert_eq!(stage().await.unwrap(), (false, 0));
    let input =
        Some(json!({"temp_token":prompt["data"]["temp_token"],"totp_code":mfa::code(&otp,0)}));
    let (status, reply) = request(&app, "login/2fa", input.clone(), None).await;
    assert_eq!(status, 200);
    assert!(reply["data"]["access_token"].is_string());
    assert_eq!(stage().await.unwrap(), (true, 1));
    assert_eq!(request(&app, "login/2fa", input, None).await.0, 400);
}
