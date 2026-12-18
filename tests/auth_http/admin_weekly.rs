use super::*;

const PATH: &str = "admin/subscriptions/reset-weekly";
async fn keyed(app: &Router, t: &str, key: &str, ids: Value) -> (u16, bool, Value) {
    let r = app
        .clone()
        .oneshot(
            Request::post(format!("/api/v1/{PATH}"))
                .header("authorization", format!("Bearer {t}"))
                .header("content-type", "application/json")
                .header("idempotency-key", key)
                .body(Body::from(json!({"subscription_ids":ids}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let (p, b) = r.into_parts();
    (
        p.status.as_u16(),
        p.headers.contains_key("x-idempotency-replayed"),
        serde_json::from_slice(&to_bytes(b, 262144).await.unwrap()).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn weekly_mixed_results_preserve_input_order_daily_monthly_and_cards() {
    let (_dir, app, db) = fixture().await;
    reset_card::seed(&db).await;
    let a = login_only(&app, "a").await;
    let t = a["access_token"].as_str();
    let b = login(&app, "b").await;
    let ids = json!({"subscription_ids":[" s ","missing","s","a-sub","unlimited","hidden"]});
    for (token, code) in [(None, 401), (b["access_token"].as_str(), 403), (t, 423)] {
        assert_eq!(
            api(&app, "POST", PATH, Some(ids.clone()), token).await.0,
            code
        );
    }
    admin_compliance::acknowledge_fixture(&app, t).await;
    for body in [
        json!({}),
        json!({"subscription_ids":[]}),
        json!({"subscription_ids":["s"," "]}),
        json!({"subscription_ids":[1]}),
    ] {
        assert_eq!(api(&app, "POST", PATH, Some(body), t).await.0, 400);
    }
    sqlx::raw_sql("UPDATE user_subscriptions SET deleted_at=2 WHERE id='a-sub'; INSERT INTO groups(id,name) VALUES('u','unlimited'),('h','hidden'); INSERT INTO user_subscriptions(id,user_id,group_id,starts_at_us,expires_at_us) VALUES('unlimited','a','u',1,4102444800000000),('hidden','a','h',1,4102444800000000); UPDATE groups SET deleted_at=1 WHERE id='h'").execute(&db).await.unwrap();
    let (code, v) = api(&app, "POST", PATH, Some(ids), t).await;
    assert_eq!(code, 200);
    let v = &v["data"];
    assert_eq!(
        (&v["success_count"], &v["failed_count"]),
        (&json!(1), &json!(4))
    );
    let items = v["items"].as_array().unwrap();
    assert_eq!(items[0]["subscription_id"], "s");
    assert_eq!(items[0]["success"], true);
    let us = |k: &str| {
        chrono::DateTime::parse_from_rfc3339(items[0][k].as_str().unwrap())
            .unwrap()
            .timestamp_micros()
    };
    assert_eq!(us("weekly_window_end") - us("reset_at"), 604800000000);
    for (r, (id, reason)) in items[1..].iter().zip([
        ("missing", "SUBSCRIPTION_NOT_FOUND"),
        ("a-sub", "SUBSCRIPTION_INACTIVE"),
        ("unlimited", "WEEKLY_LIMIT_NOT_CONFIGURED"),
        ("hidden", "RESET_CARD_FORBIDDEN"),
    ]) {
        assert_eq!(r["subscription_id"], id);
        assert_eq!(r["error_code"], reason);
        assert_eq!(r["success"], false);
        assert!(r.get("reset_at").is_none());
    }
    assert_eq!(sqlx::query_as::<_,(i64,String,String,String,i64)>("SELECT weekly_window_start_us,weekly_usage,daily_usage,monthly_usage,(SELECT count(*) FROM subscription_reset_cards WHERE status='available') FROM user_subscriptions WHERE id='s'").fetch_one(&db).await.unwrap(),(us("reset_at"),"0".into(),"2.0000000001".into(),"4.1".into(),5));
}

#[tokio::test]
async fn weekly_key_replays_partial_results_without_erasing_later_usage() {
    let (_dir, app, db) = fixture().await;
    reset_card::seed(&db).await;
    let a = login(&app, "a").await;
    let t = a["access_token"].as_str().unwrap();
    let ids = json!(["missing", "s", "s"]);
    let (x, y) = tokio::join!(
        keyed(&app, t, "one", ids.clone()),
        keyed(&app, t, "one", ids.clone())
    );
    assert_eq!((x.0, y.0), (200, 200));
    assert_eq!(x.2, y.2);
    sqlx::query("UPDATE user_subscriptions SET weekly_usage='4.0000000001' WHERE id='s'")
        .execute(&db)
        .await
        .unwrap();
    let r = keyed(&app, t, "one", ids.clone()).await;
    assert_eq!(r, (200, true, x.2));
    assert_eq!(keyed(&app, t, "one", json!(["missing", "s"])).await.0, 409);
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT weekly_usage FROM user_subscriptions WHERE id='s'")
            .fetch_one(&db)
            .await
            .unwrap(),
        "4.0000000001"
    );
    assert_eq!(keyed(&app, t, "bad key", ids.clone()).await.0, 400);
    sqlx::query("UPDATE installation SET native_dispatch=0")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(keyed(&app, t, "one", ids).await.0, 503);
}

#[tokio::test]
async fn interrupted_batch_resumes_only_uncommitted_items() {
    let (_dir, app, db) = fixture().await;
    reset_card::seed(&db).await;
    let a = login(&app, "a").await;
    let t = a["access_token"].as_str().unwrap();
    let ids = json!(["s", "a-sub"]);
    sqlx::query("CREATE TRIGGER stop_second BEFORE INSERT ON admin_weekly_items WHEN NEW.ordinal=1 BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    assert_eq!(keyed(&app, t, "resume", ids.clone()).await.0, 503);
    let first = sqlx::query_scalar::<_, i64>(
        "SELECT weekly_window_start_us FROM user_subscriptions WHERE id='s'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(first > 0);
    assert_eq!(
        sqlx::query_scalar::<_, Option<i64>>(
            "SELECT weekly_window_start_us FROM user_subscriptions WHERE id='a-sub'"
        )
        .fetch_one(&db)
        .await
        .unwrap(),
        None
    );
    sqlx::raw_sql("DROP TRIGGER stop_second; UPDATE user_subscriptions SET weekly_usage='1.0000000001' WHERE id='s';").execute(&db).await.unwrap();
    let r = keyed(&app, t, "resume", ids.clone()).await;
    assert_eq!(
        (r.0, r.1, r.2["data"]["success_count"].as_u64()),
        (200, false, Some(2))
    );
    assert_eq!(
        sqlx::query_as::<_, (i64, String)>(
            "SELECT weekly_window_start_us,weekly_usage FROM user_subscriptions WHERE id='s'"
        )
        .fetch_one(&db)
        .await
        .unwrap(),
        (first, "1.0000000001".into())
    );
    assert!(keyed(&app, t, "resume", ids.clone()).await.1);
    sqlx::query("UPDATE admin_weekly_requests SET expires_us=1")
        .execute(&db)
        .await
        .unwrap();
    assert!(!keyed(&app, t, "resume", ids).await.1);
    assert_eq!(sqlx::query_as::<_,(String,i64)>("SELECT weekly_usage,(SELECT count(*) FROM admin_weekly_items) FROM user_subscriptions WHERE id='s'").fetch_one(&db).await.unwrap(),("0".into(),2));
}
