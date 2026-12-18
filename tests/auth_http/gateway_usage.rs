use super::*;
use axum::extract::ConnectInfo;
use std::net::SocketAddr;

pub(super) const GROUP: &str = "00000000-0000-7000-8000-000000000001";

pub(super) async fn get(app: &Router, query: &str, headers: &[(&str, &str)]) -> (u16, Value) {
    get_from(app, query, headers, "192.0.2.17:4321").await
}
async fn get_from(app: &Router, query: &str, headers: &[(&str, &str)], peer: &str) -> (u16, Value) {
    let mut req = Request::get(format!("/v1/usage{query}"))
        .extension(ConnectInfo(peer.parse::<SocketAddr>().unwrap()));
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let res = app
        .clone()
        .oneshot(req.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = res.status().as_u16();
    let value = serde_json::from_slice(&to_bytes(res.into_body(), 8192).await.unwrap())
        .unwrap_or(Value::Null);
    (status, value)
}

#[tokio::test]
async fn recent_queries_do_not_need_a_wal_writer_or_touch_an_unrelated_key() {
    let (_d, app, db) = fixture().await;
    let t = login(&app, "b").await;
    let jwt = t["access_token"].as_str().unwrap();
    let (id, key) = create(&app, jwt, json!({"name":"read","group_id":GROUP})).await;
    let (other, _) = create(&app, jwt, json!({"name":"not-read","group_id":GROUP})).await;
    let h = [("x-api-key", key.as_str())];
    assert_eq!(get(&app, "", &h).await.0, 200);
    let stamp: String = sqlx::query_scalar("SELECT last_used_at FROM personal_keys WHERE id=?")
        .bind(&id)
        .fetch_one(&db)
        .await
        .unwrap();
    let lock = db.begin_with("BEGIN IMMEDIATE").await.unwrap();
    let result = tokio::time::timeout(std::time::Duration::from_secs(2), get(&app, "", &h)).await;
    lock.rollback().await.unwrap();
    assert_eq!(
        result
            .expect("recent reads should not wait for WAL writer")
            .0,
        200
    );
    let persisted: String = sqlx::query_scalar("SELECT last_used_at FROM personal_keys WHERE id=?")
        .bind(&id)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(stamp, persisted);
    let untouched: Option<String> =
        sqlx::query_scalar("SELECT last_used_at FROM personal_keys WHERE id=?")
            .bind(other)
            .fetch_one(&db)
            .await
            .unwrap();
    assert!(untouched.is_none());
}

#[tokio::test]
async fn auth_failure_budget_is_per_peer_and_does_not_count_valid_requests() {
    let (_d, app, _) = fixture().await;
    let t = login(&app, "b").await;
    let (_, key) = create(
        &app,
        t["access_token"].as_str().unwrap(),
        json!({"name":"query","group_id":GROUP}),
    )
    .await;
    let h = [("x-api-key", key.as_str())];
    for _ in 0..119 {
        assert_eq!(get(&app, "", &[]).await.0, 401);
    }
    for _ in 0..2 {
        assert_eq!(get(&app, "", &h).await.0, 200);
    }
    assert_eq!(get(&app, "", &[]).await.0, 401);
    let (s, e) = get(&app, "", &h).await;
    assert_eq!(
        (s, e["code"].as_str()),
        (429, Some("INVALID_AUTH_RATE_LIMITED"))
    );
    assert_eq!(get_from(&app, "", &h, "[2001:db8::18]:9876").await.0, 200);
    let admin = login(&app, "a").await;
    let path = "admin/ops/auth-cache-invalidation/health";
    assert_eq!(
        api(&app, "GET", path, None, t["access_token"].as_str())
            .await
            .0,
        403
    );
    let (status, response) = api(&app, "GET", path, None, admin["access_token"].as_str()).await;
    assert_eq!(status, 200);
    let health = &response["data"];
    assert_eq!(health["lookup"]["total"], 3);
    assert_eq!(health["lookup"]["in_flight"], 0);
    assert_eq!(health["invalid_abuse"]["recorded"], 120);
    assert_eq!(health["invalid_abuse"]["blocks"], 1);
    assert_eq!(health["invalid_abuse"]["rejected"], 1);
    assert_eq!(health["outbox"]["running"], false);
    assert_eq!(health["subscriber"]["connected"], false);
}
pub(super) async fn create(app: &Router, t: &str, body: Value) -> (String, String) {
    let (s, v) = api(app, "POST", "keys", Some(body), Some(t)).await;
    assert_eq!(s, 200);
    (
        v["data"]["id"].as_str().unwrap().to_owned(),
        v["data"]["key"].as_str().unwrap().to_owned(),
    )
}

#[tokio::test]
async fn public_usage_reads_exact_limits_for_an_exhausted_key_but_never_another_key() {
    let (_d, app, db) = fixture().await;
    assert_eq!(get(&app, "", &[]).await.1["code"], "API_KEY_REQUIRED");
    let t = login(&app, "b").await;
    let (id, key) = create(
        &app,
        t["access_token"].as_str().unwrap(),
        json!({"name":"test","group_id":GROUP,"quota":3,"rate_limit_5h":7,"rate_limit_1d":2}),
    )
    .await;
    sqlx::query("UPDATE personal_keys SET quota_used='2.99999999',status='quota_exhausted',usage_5h='0.00000001',window_5h_us=unixepoch()*1000000,usage_1d='2',window_1d_us=(unixepoch()-90000)*1000000 WHERE id=?").bind(&id).execute(&db).await.unwrap();
    let auth = [("x-api-key", key.as_str())];
    let (s, v) = get(&app, "?days=90&user_id=a&api_key_id=another", &auth).await;
    assert_eq!(s, 200);
    assert_eq!(v["status"], "quota_exhausted");
    assert_eq!(v["isValid"], true);
    assert_eq!(
        v["quota"]["remaining"].as_number().unwrap().as_str(),
        "0.00000001"
    );
    assert_eq!(
        v["rate_limits"][0]["remaining"]
            .as_number()
            .unwrap()
            .as_str(),
        "6.99999999"
    );
    assert_eq!(v["rate_limits"][1]["used"], 0);
    assert!(v["rate_limits"][1].get("reset_at").is_none());
    assert!(
        !v.to_string().contains(&key) && v.get("data").is_none() && v.get("daily_usage").is_none()
    );
    assert_eq!(get(&app, "?days=91", &auth).await.0, 400);
    assert_eq!(
        get(&app, "?%6bey=ignored", &auth).await.1["code"],
        "api_key_in_query_deprecated"
    );
    assert_eq!(
        get(&app, "", &[("authorization", "Bearer invalid"), auth[0]])
            .await
            .1["code"],
        "INVALID_API_KEY"
    );
    assert_eq!(
        get(
            &app,
            "",
            &[("authorization", t["access_token"].as_str().unwrap())]
        )
        .await
        .0,
        401
    );
    sqlx::query("UPDATE personal_keys SET status='inactive' WHERE id=?")
        .bind(&id)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(get(&app, "", &auth).await.1["code"], "API_KEY_DISABLED");
    assert_eq!(
        api(
            &app,
            "DELETE",
            &format!("keys/{id}"),
            None,
            t["access_token"].as_str()
        )
        .await
        .0,
        200
    );
    assert_eq!(get(&app, "", &auth).await.1["code"], "INVALID_API_KEY");
}

#[tokio::test]
async fn public_subscription_reads_only_owners_active_terms_and_never_wallet_fallback() {
    let (_d, app, db) = fixture().await;
    let t = login(&app, "b").await;
    let (_, key) = create(
        &app,
        t["access_token"].as_str().unwrap(),
        json!({"name":"plan","group_id":GROUP}),
    )
    .await;
    sqlx::query("UPDATE groups SET subscription_type='subscription',name='Original plan',config='{\"daily_limit_usd\":10,\"weekly_limit_usd\":14}' WHERE id=?").bind(GROUP).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO user_subscriptions(id,user_id,group_id,starts_at_us,expires_at_us,daily_usage,weekly_usage) VALUES('other','a',?,0,(unixepoch()+3600)*1000000,'111','222')").bind(GROUP).execute(&db).await.unwrap();
    let h = [("x-api-key", key.as_str())];
    let (_, v) = get(&app, "", &h).await;
    assert_eq!(
        v,
        json!({"mode":"unrestricted","isValid":true,"planName":"Original plan","unit":"points"})
    );
    sqlx::query("INSERT INTO user_subscriptions(id,user_id,group_id,starts_at_us,expires_at_us,daily_usage,weekly_usage) VALUES('mine','b',?,0,(unixepoch()+3600)*1000000,'9.9999999999','7')").bind(GROUP).execute(&db).await.unwrap();
    let (s, v) = get(&app, "", &h).await;
    assert_eq!(s, 200);
    assert_eq!(v["remaining"].as_number().unwrap().as_str(), "0.0000000001");
    assert_eq!(
        v["subscription"]["daily_usage_points"],
        v["subscription"]["daily_usage_usd"]
    );
    assert_eq!(v["subscription"]["monthly_limit_points"], Value::Null);
    sqlx::query("UPDATE user_subscriptions SET expires_at_us=1 WHERE id='mine'")
        .execute(&db)
        .await
        .unwrap();
    let (_, v) = get(&app, "", &h).await;
    assert!(v.get("subscription").is_none() && v.get("balance").is_none());
}

#[tokio::test]
async fn public_usage_checks_current_owner_group_acl_and_ungrouped_setting() {
    let (_d, app, db) = fixture().await;
    let t = login(&app, "b").await;
    let jwt = t["access_token"].as_str().unwrap();
    let (id,key)=create(&app,jwt,json!({"name":"wallet","group_id":GROUP,"ip_whitelist":["192.0.2.0/24"],"ip_blacklist":["192.0.2.17"]})).await;
    let bearer = format!("Bearer {key}");
    let h = [
        ("authorization", bearer.as_str()),
        ("x-forwarded-for", "192.0.2.18"),
    ];
    assert_eq!(get(&app, "", &h).await.1["code"], "ACCESS_DENIED");
    sqlx::query("UPDATE personal_keys SET policy='{}',status='expired' WHERE id=?")
        .bind(&id)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE wallet_balances SET recharge_balance='1.00000002',bonus_balance='-1.00000001' WHERE user_id='b'").execute(&db).await.unwrap();
    assert_eq!(
        get(&app, "", &h).await.1["balance"]
            .as_number()
            .unwrap()
            .as_str(),
        "0.00000001"
    );
    sqlx::query("UPDATE groups SET is_exclusive=1")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(get(&app, "", &h).await.1["code"], "GROUP_NOT_ALLOWED");
    sqlx::query("UPDATE groups SET status='disabled'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(get(&app, "", &h).await.1["code"], "GROUP_DISABLED");
    sqlx::query("UPDATE groups SET deleted_at=1")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(get(&app, "", &h).await.1["code"], "GROUP_DELETED");
    sqlx::query("UPDATE personal_keys SET group_id=NULL WHERE id=?")
        .bind(&id)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        get(&app, "", &h).await.1["error"]["type"],
        "permission_error"
    );
    let admin = login(&app, "a").await;
    assert_eq!(
        api(
            &app,
            "PUT",
            "admin/settings",
            Some(json!({"allow_ungrouped_key_scheduling":true})),
            admin["access_token"].as_str()
        )
        .await
        .0,
        200
    );
    assert_eq!(get(&app, "", &h).await.0, 200);
    sqlx::query("UPDATE users SET status='disabled' WHERE id='b'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(get(&app, "", &h).await.1["code"], "USER_INACTIVE");
}

#[tokio::test]
async fn rejected_requests_reach_only_admin_ingress_history_after_final_flush() -> anyhow::Result<()>
{
    let (dir, _, db) = fixture().await;
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await?;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite")).await?;
    let (stop, worker) = store.start_ingress_rejections()?;
    let app = easyapi::router(store);
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let admin = admin["access_token"].as_str();
    let user = user["access_token"].as_str();
    let (key_id, key) = create(
        &app,
        user.unwrap(),
        json!({"name":"disabled","group_id":GROUP}),
    )
    .await;
    sqlx::query("UPDATE personal_keys SET status='inactive' WHERE id=?")
        .bind(&key_id)
        .execute(&db)
        .await?;
    assert_eq!(get(&app, "", &[("x-api-key", &key)]).await.0, 401);
    for ip in ["[2001:db8::1]:1", "[2001:db8::2]:2"] {
        assert_eq!(get_from(&app, "", &[], ip).await.0, 401);
    }
    assert_eq!(
        get(&app, "", &[("authorization", "unrecognized")]).await.0,
        401
    );
    let health = "admin/ops/ingress-rejections/health";
    assert_eq!(
        api(&app, "GET", health, None, admin).await.1["data"]["accepting"],
        true
    );
    assert_eq!(api(&app, "GET", health, None, user).await.0, 403);
    stop.send(()).unwrap();
    worker.await??;
    let result = api(&app, "GET", health, None, admin).await.1;
    assert_eq!(result["data"]["flushed_request_count"], 4);
    assert_eq!(result["data"]["accepting"], false);
    let path =
        "admin/ops/ingress-rejections?client_ip=2001:db8::abcd&reason=api_key_required&limit=999";
    let (status, data) = api(&app, "GET", path, None, admin).await;
    assert_eq!(status, 200);
    let data = &data["data"];
    assert_eq!(data["page_size"], 200);
    let rows = data["items"].as_array().unwrap();
    assert_eq!(
        rows.iter()
            .map(|r| r["request_count"].as_i64().unwrap())
            .sum::<i64>(),
        2
    );
    for row in rows {
        assert_eq!(row["client_ip"], "2001:db8::");
        assert!(row.get("user_id").is_none() && row.get("api_key_id").is_none());
    }
    let query = format!("admin/ops/ingress-rejections?api_key_id={key_id}&reason=api_key_disabled");
    let row = api(&app, "GET", &query, None, admin).await.1;
    assert_eq!(row["data"]["items"][0]["api_key_id"], key_id);
    assert_eq!(row["data"]["items"][0]["user_id"], "b");
    assert_eq!(
        api(
            &app,
            "GET",
            "admin/ops/ingress-rejections?protocol=bad",
            None,
            admin
        )
        .await
        .0,
        400
    );
    Ok(())
}
