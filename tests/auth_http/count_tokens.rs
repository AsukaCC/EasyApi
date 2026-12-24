use super::*;

const PATH: &str = "/v1/messages/count_tokens";
const GROUP: &str = "00000000-0000-7000-8000-000000000001";

pub(super) async fn count(app: &Router, key: &str, body: &str) -> (u16, Value) {
    let res = app
        .clone()
        .oneshot(
            Request::post(PATH)
                .header("x-api-key", key)
                .header("cookie", "panel=not-upstream")
                .body(Body::from(body.to_owned()))
                .unwrap(),
        )
        .await
        .unwrap();
    (
        res.status().as_u16(),
        serde_json::from_slice(&to_bytes(res.into_body(), 32768).await.unwrap())
            .unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn count_tokens_requires_key_before_parsing_and_reserve_before_routing() {
    let (_dir, app, db) = fixture().await;
    assert_eq!(count(&app, "unknown", "bad json").await.0, 401);
    let jwt = login(&app, "b").await;
    let (_, key) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"count","group_id":GROUP})),
        jwt["access_token"].as_str(),
    )
    .await;
    let key = key["data"]["key"].as_str().unwrap();
    let body = r#"{"model":"gpt-4.1-mini","messages":[{"role":"user","content":"demo"}]}"#;
    assert_eq!(
        count(&app, key, body).await.1["code"],
        "INSUFFICIENT_BALANCE"
    );
    sqlx::query("UPDATE wallet_balances SET bonus_balance='0.00000099' WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(count(&app, key, body).await.0, 403);
    sqlx::query(
        "UPDATE groups SET config=json_set(config,'$.allow_messages_dispatch',json('true'))",
    )
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(
        count(&app, key, "{}").await.1["error"]["message"],
        "model is required"
    );
    // Older installations and candidates have no attestation of complete routing policy.
    assert_eq!(count(&app, key, body).await.0, 503);
    let (_native, app, db) = native_fixture().await;
    sqlx::raw_sql("UPDATE groups SET config=json_set(config,'$.allow_messages_dispatch',json('true')); UPDATE wallet_balances SET bonus_balance='0.00000099' WHERE user_id='b'").execute(&db).await.unwrap();
    let user = login(&app, "b").await;
    let (_, key) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"native count","group_id":GROUP})),
        user["access_token"].as_str(),
    )
    .await;
    let key = key["data"]["key"].as_str().unwrap();
    assert_eq!(
        count(&app, key, body).await.1["error"]["type"],
        "billing_error"
    );
    sqlx::query("UPDATE wallet_balances SET bonus_balance='0.00000100' WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(count(&app, key, body).await.1["error"]["type"], "api_error");
}

pub(super) async fn api_setup(app: &Router) -> u16 {
    app.clone().oneshot(Request::post("/setup/install").header("content-type","application/json").body(Body::from(json!({"admin":{"email":"installer@example.test","password":"test-password-only"}}).to_string())).unwrap()).await.unwrap().status().as_u16()
}

#[tokio::test]
async fn count_tokens_uses_stricter_subscription_limit_than_scoped_read() {
    let (_dir, app, db) = native_fixture().await;
    let user = login(&app, "b").await;
    let (_, k) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"sub","group_id":GROUP})),
        user["access_token"].as_str(),
    )
    .await;
    let key = k["data"]["key"].as_str().unwrap();
    sqlx::query("UPDATE groups SET subscription_type='subscription',config=? WHERE id=?")
        .bind(json!({"daily_limit_usd":2,"allow_messages_dispatch":true}).to_string())
        .bind(GROUP)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO user_subscriptions(id,user_id,group_id,starts_at_us,expires_at_us,daily_usage) VALUES('sub','b',?,unixepoch()*1000000,(unixepoch()+100000)*1000000,'2.0000000000')").bind(GROUP).execute(&db).await.unwrap();
    let req = Request::get("/v1/usage")
        .header("x-api-key", key)
        .body(Body::empty())
        .unwrap();
    assert_eq!(app.clone().oneshot(req).await.unwrap().status(), 200);
    let body = r#"{"model":"gpt-4.1-mini","messages":[{"role":"user","content":"demo"}]}"#;
    assert_eq!(
        count(&app, key, body).await.1["error"]["type"],
        "billing_error"
    );
    sqlx::query("UPDATE user_subscriptions SET daily_usage='1.9999999999' WHERE id='sub'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(count(&app, key, body).await.1["error"]["type"], "api_error");
}

#[tokio::test]
async fn ops_filters_count_errors_without_changing_history_or_billing() {
    let (_dir, app, db) = native_fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let (a, b) = (
        admin["access_token"].as_str(),
        user["access_token"].as_str(),
    );
    let put = async |path: &str, body: Value| api(&app, "PUT", path, Some(body), a).await.0;
    let (_, key) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"count","group_id":GROUP})),
        b,
    )
    .await;
    let key = key["data"]["key"].as_str().unwrap();
    let fail = async || {
        assert_eq!(
            count(&app, key, "{}").await.1["code"],
            "INSUFFICIENT_BALANCE"
        )
    };
    let rows = async || {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM user_error_events")
            .fetch_one(&db)
            .await
            .unwrap()
    };
    let settings = "admin/ops/advanced-settings";
    let cfg = |ignore| json!({"auto_refresh_interval_seconds":30,"ignore_count_tokens_errors":false,"ignore_insufficient_balance_errors":ignore});
    fail().await;
    assert_eq!(rows().await, 0);
    assert_eq!(put(settings, cfg(true)).await, 200);
    fail().await;
    assert_eq!(rows().await, 0);
    assert_eq!(put(settings, cfg(false)).await, 200);
    fail().await;
    let (id,endpoint,counted,up): (String,String,bool,Option<i64>) = sqlx::query_as("SELECT id, endpoint, is_count_tokens, upstream_status_code FROM user_error_events WHERE user_id='b'").fetch_one(&db).await.unwrap();
    assert_eq!(endpoint, PATH);
    assert!(counted);
    assert_eq!(up, None);
    assert_eq!(
        put(
            "admin/settings",
            json!({"ops_monitoring_enabled":false,"allow_user_view_error_requests":true})
        )
        .await,
        200
    );
    fail().await;
    assert_eq!(rows().await, 2);
    let detail = format!("usage/errors/{id}");
    assert_eq!(api(&app, "GET", &detail, None, b).await.0, 200);
    assert_eq!(api(&app, "GET", &detail, None, a).await.0, 404);
    assert_eq!(
        api(&app, "GET", "usage/errors", None, b).await.1["data"]["total"],
        0
    );
    assert_eq!(
        put("admin/settings", json!({"ops_monitoring_enabled":true})).await,
        200
    );
    fail().await;
    assert_eq!(rows().await, 3);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM message_calls")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn archived_anthropic_count() {
    crate::archived_gateway::denied(
        "anthropic",
        "/v1/messages/count_tokens",
        json!({"model": "alias", "messages": [{"role": "user", "content": "fixture"}]}),
    )
    .await;
}

#[tokio::test]
async fn archived_antigravity_count() {
    crate::archived_gateway::denied(
        "antigravity",
        "/v1/messages/count_tokens",
        json!({"model": "alias", "messages": [{"role": "user", "content": "fixture"}]}),
    )
    .await;
}

#[tokio::test]
async fn archived_gemini_count() {
    crate::archived_gateway::denied(
        "gemini",
        "/v1/messages/count_tokens",
        json!({"model": "alias", "messages": [{"role": "user", "content": "fixture"}]}),
    )
    .await;
}

#[tokio::test]
async fn archived_opencode_go_count() {
    crate::archived_gateway::denied(
        "opencode_go",
        "/v1/messages/count_tokens",
        json!({"model": "alias", "messages": [{"role": "user", "content": "fixture"}]}),
    )
    .await;
}

#[tokio::test]
async fn archived_minimax_count() {
    crate::archived_gateway::denied(
        "minimax",
        "/v1/messages/count_tokens",
        json!({"model": "alias", "messages": [{"role": "user", "content": "fixture"}]}),
    )
    .await;
}
