use super::*;
use serde_json::json;

#[test]
fn renewal_keeps_an_unrotated_refresh_token_and_rejects_empty_success() {
    let mut raw = json!({"access_token":"fixture-new","refresh_token":"  ","expires_in":900});
    let tokens: Tokens = serde_json::from_value(raw.clone()).unwrap();
    let patch = tokens.patch(" custom ", 1000).ok().unwrap();
    assert_eq!(patch["expires_at"], "1970-01-01T00:31:40Z");
    assert_eq!(patch["client_id"], "custom");
    assert!(!patch.contains_key("refresh_token"));
    raw["access_token"] = "".into();
    assert!(
        serde_json::from_value::<Tokens>(raw)
            .unwrap()
            .patch("", 1000)
            .is_err()
    );
}

#[test]
fn personal_validation_requires_provider_identity_and_removes_only_oauth_keys() {
    let token = "at-synthetic";
    let mut raw = json!({"email":" user@example.test ","chatgpt_account_id":"account","chatgpt_user_id":"user","chatgpt_plan_type":"plus"});
    assert!(
        serde_json::from_value::<Whoami>(raw.clone())
            .unwrap()
            .patch(token)
            .is_err()
    );
    raw["chatgpt_account_is_fedramp"] = false.into();
    let patch = serde_json::from_value::<Whoami>(raw)
        .unwrap()
        .patch(token)
        .ok()
        .unwrap();
    let mut existing=json!({"openai_auth_mode":" personal_ACCESS_token ","refresh_token":"fixture","client_id":"old","expires_at":"1",
        "model_mapping":{"a":"b"},"organization_id":"local"}).as_object().unwrap().clone();
    assert!(personal(&existing));
    clear_oauth(&mut existing);
    existing.extend(patch);
    assert_eq!(existing["email"], "user@example.test");
    assert_eq!(existing["auth_mode"], "personalAccessToken");
    assert_eq!(existing["token_type"], "Bearer");
    assert_eq!(existing["model_mapping"]["a"], "b");
    assert_eq!(existing["organization_id"], "local");
    assert!(OAUTH_FIELDS.iter().all(|k| !existing.contains_key(*k)));
}

#[test]
fn workspace_expiry_does_not_replace_a_known_personal_plan() {
    let response = json!({"accounts":{
        "old":{"account":{"is_default":true,"disabled":true,"plan_type":"enterprise"}},
        "workspace":{"account":{"account_id":"team","plan_type":"business"},"entitlement":{"expires_at":"2090-01-01T00:00:00Z"}}}});
    let info = account_info::select(
        &response,
        "workspace",
        DateTime::from_timestamp(1000, 0).unwrap(),
    )
    .unwrap();
    let mut patch = json!({"plan_type":"pro","chatgpt_account_id":"personal"})
        .as_object()
        .unwrap()
        .clone();
    assert!(account_info::merge(&mut patch, info));
    assert_eq!(patch["plan_type"], "pro");
    assert!(!patch.contains_key("subscription_expires_at"));
}

#[tokio::test]
async fn exchange_posts_form_and_preserves_an_omitted_refresh_token() {
    use axum::{Form, Json, Router, routing::post};
    use std::collections::HashMap;
    let endpoint = Router::new().route(
        "/token",
        post(|Form(fields): Form<HashMap<String, String>>| async move {
            assert_eq!(fields.len(), 4);
            assert_eq!(fields["grant_type"], "refresh_token");
            assert_eq!(fields["scope"], "openid profile email");
            assert_eq!(fields["client_id"], CLIENT_ID);
            assert_eq!(fields["refresh_token"], "synthetic +/&");
            Json(json!({"access_token":"synthetic-access","expires_in":120}))
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/token", listener.local_addr().unwrap());
    let task = tokio::spawn(async move { axum::serve(listener, endpoint).await.unwrap() });
    let client = Client::builder().no_proxy().build().unwrap();
    let mut fields = json!({"refresh_token":"synthetic +/&"})
        .as_object()
        .unwrap()
        .clone();
    fields.extend(exchange(&client, &fields, false, &url).await.ok().unwrap());
    assert_eq!(fields["access_token"], "synthetic-access");
    assert_eq!(fields["refresh_token"], "synthetic +/&");
    task.abort();
}

#[tokio::test]
async fn rotation_is_durable_while_optional_lookup_holds_the_lease() {
    use super::super::Attempt;
    use crate::{
        Store,
        accounts::{crypto, import},
    };

    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("db")).await.unwrap();
    let operator = import::fixture_operator();
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('admin','admin@example.test','fixture','admin');
        INSERT INTO auth_sessions(sid,user_id,token_version,refresh_hash,refresh_expires) VALUES('fixture','admin',0,randomblob(32),unixepoch()+300);
        INSERT INTO admin_compliance_receipts(admin_user_id,version,document_zh,document_en,accepted_at_us) VALUES('admin','v2026.06.10','docs/legal/admin-compliance.zh.md','docs/legal/admin-compliance.en.md',1);")
        .execute(&store.0).await.unwrap();
    let request = serde_json::from_value(
        json!({"data":{"accounts":[{"name":"example","platform":"openai","type":"oauth",
        "credentials":{"refresh_token":"fixture-initial"}}],"proxies":[]}}),
    )
    .unwrap();
    import::ImportTransaction::begin(&store, &operator, request, None)
        .await
        .unwrap()
        .run(&store)
        .await
        .ok()
        .unwrap();
    let id: String = sqlx::query_scalar("SELECT id FROM upstream_accounts")
        .fetch_one(&store.0)
        .await
        .unwrap();
    let actor =
        crate::accounts::connection_test::ProbeActor::Admin(crate::accounts::FullAdmin(operator));
    let mut attempt = Attempt::acquire(
        &store,
        &actor,
        &id,
        crate::accounts::refresh::Endpoint::OpenAI,
    )
    .await
    .ok()
    .unwrap();
    let patch = json!({"access_token":"fixture-new-access","refresh_token":"fixture-new-refresh"})
        .as_object()
        .unwrap()
        .clone();
    attempt
        .checkpoint(&store, &actor, &id, &patch)
        .await
        .ok()
        .unwrap();
    assert!(matches!(
        Attempt::acquire(
            &store,
            &actor,
            &id,
            crate::accounts::refresh::Endpoint::OpenAI
        )
        .await,
        Err(Error::ProxyFailure(
            StatusCode::CONFLICT,
            "ACCOUNT_REFRESH_IN_PROGRESS",
            _
        ))
    ));
    let envelope: Vec<u8> =
        sqlx::query_scalar("SELECT envelope FROM upstream_account_data WHERE account_id=?")
            .bind(&id)
            .fetch_one(&store.0)
            .await
            .unwrap();
    assert!(!envelope.windows(b"fixture".len()).any(|s| s == b"fixture"));
    let mut saved = crypto::open(&store.1, &id, &envelope).ok().unwrap();
    assert_eq!(saved.credentials["refresh_token"], "fixture-new-refresh");
    saved
        .credentials
        .insert("access_token".into(), "fixture-manual".into());
    let edited = crypto::seal(&store.1, &id, &saved).ok().unwrap();
    sqlx::query("UPDATE upstream_account_data SET envelope=? WHERE account_id=?")
        .bind(&edited)
        .bind(&id)
        .execute(&store.0)
        .await
        .unwrap();
    let metadata = json!({"plan_type":"team"}).as_object().unwrap().clone();
    let result = attempt
        .finish_for_actor(&store, &actor, &id, metadata)
        .await;
    assert!(matches!(
        result,
        Err(Error::ProxyFailure(
            StatusCode::CONFLICT,
            "ACCOUNT_REFRESH_CONFLICT",
            _
        ))
    ));
    attempt.lease.cleanup().await.ok().unwrap();
    let after: Vec<u8> =
        sqlx::query_scalar("SELECT envelope FROM upstream_account_data WHERE account_id=?")
            .bind(&id)
            .fetch_one(&store.0)
            .await
            .unwrap();
    assert!(after == edited);
}

#[tokio::test]
async fn personal_token_validation_reads_identity_and_redacts_provider_rejection() {
    use axum::{Json, Router, http::HeaderMap, routing::get};
    let app = Router::new().route("/whoami", get(|headers:HeaderMap| async move {
        let ok = headers["authorization"] == "Bearer at-local-valid";
        if ok {
            (StatusCode::OK, Json(json!({"email":"person@example.test","chatgpt_user_id":"local-user","chatgpt_account_id":"local-account","chatgpt_plan_type":"pro","chatgpt_account_is_fedramp":false})))
        } else {
            (StatusCode::UNAUTHORIZED, Json(json!({"message":"do not echo this fixture"})))
        }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/whoami", listener.local_addr().unwrap());
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = Client::builder().no_proxy().build().unwrap();
    let patch = validate_personal(&client, " at-local-valid ", &url)
        .await
        .ok()
        .unwrap();
    assert_eq!(patch["chatgpt_account_id"], "local-account");
    assert_eq!(patch["access_token"], "at-local-valid");
    assert!(matches!(
        validate_personal(&client, "at-local-invalid", &url).await,
        Err(Error::ProxyFailure(
            StatusCode::BAD_REQUEST,
            "OPENAI_CODEX_PAT_INVALID",
            "Codex personal access token is invalid or expired"
        ))
    ));
    task.abort();
}

#[test]
fn caller_exchange_returns_numeric_expiry_and_empty_unrotated_token() {
    let tokens: Tokens =
        serde_json::from_value(json!({"access_token":"synthetic","expires_in":120})).unwrap();
    let reply = tokens.info(CLIENT_ID, 1000).ok().unwrap();
    assert_eq!(reply["refresh_token"], "");
    assert_eq!(reply["expires_at"], 1120);
    assert_eq!(reply["expires_in"], 120);
    assert_eq!(reply["client_id"], CLIENT_ID);
    assert!(!reply.contains_key("id_token"));
}

#[tokio::test]
async fn authorization_code_form_uses_pkce_verifier_and_callback_not_refresh_scope() {
    use crate::accounts::pkce::Pkce;
    use axum::{Form, Json, Router, routing::post};
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use sha2::{Digest, Sha256};
    use std::collections::HashMap;
    let pkce = Pkce::openai().ok().unwrap();
    assert_eq!(pkce.verifier.len(), 128);
    assert!(pkce.verifier.bytes().all(|b| b.is_ascii_hexdigit()));
    let endpoint=Router::new().route("/token",post(move |Form(form):Form<HashMap<String,String>>|async move {
        assert_eq!(form.len(),5);
        assert_eq!(form["grant_type"],"authorization_code");
        assert_eq!(form["client_id"],CLIENT_ID);
        assert_eq!(form["code"],"local / + fixture");
        assert_eq!(form["redirect_uri"],"http://localhost/custom?test=1");
        assert_eq!(URL_SAFE_NO_PAD.encode(Sha256::digest(form["code_verifier"].as_bytes())),pkce.challenge);
        Json(json!({"access_token":"local-access","refresh_token":"local-refresh","expires_in":120}))
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/token", listener.local_addr().unwrap());
    let task = tokio::spawn(async move { axum::serve(listener, endpoint).await.unwrap() });
    let client = Client::builder().no_proxy().build().unwrap();
    let info = code_at(
        &client,
        "local / + fixture",
        &pkce.verifier,
        "http://localhost/custom?test=1",
        false,
        &url,
    )
    .await
    .ok()
    .unwrap();
    assert_eq!(info["refresh_token"], "local-refresh");
    assert_eq!(info["expires_in"], 120);
    assert!(info["expires_at"].is_i64());
    task.abort();
}
