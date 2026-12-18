use super::*;

const PATH: &str = "admin/subscriptions/bulk-action";

async fn post(app: &Router, token: &str, key: &str, v: Value) -> (u16, bool, Value) {
    let r = app
        .clone()
        .oneshot(
            Request::post(format!("/api/v1/{PATH}"))
                .header("authorization", format!("Bearer {token}"))
                .header("content-type", "application/json")
                .header("idempotency-key", key)
                .body(Body::from(v.to_string()))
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
async fn validates_before_any_item_and_applies_source_and_session_gates() {
    let (_dir, app, db) = fixture().await;
    reset_card::seed(&db).await;
    let a = login_only(&app, "a").await;
    let t = a["access_token"].as_str();
    let b = login_only(&app, "b").await;
    let legal = json!({"subscription_ids":["s"],"action":"revoke"});
    for (token, code) in [(None, 401), (b["access_token"].as_str(), 403), (t, 423)] {
        assert_eq!(
            api(&app, "POST", PATH, Some(legal.clone()), token).await.0,
            code
        );
    }
    admin_compliance::acknowledge_fixture(&app, t).await;
    for (v, reason) in [
        (json!({}), "INVALID_BULK_SUBSCRIPTIONS"),
        (
            json!({"subscription_ids":vec!["s";101],"action":"revoke"}),
            "INVALID_BULK_SUBSCRIPTIONS",
        ),
        (
            json!({"subscription_ids":["s","  "],"action":"revoke"}),
            "INVALID_SUBSCRIPTION_ID",
        ),
        (
            json!({"subscription_ids":["s"],"action":"delete"}),
            "INVALID_SUBSCRIPTION_ACTION",
        ),
        (
            json!({"subscription_ids":["s"],"action":"extend","days":36501}),
            "INVALID_ADJUSTMENT_DAYS",
        ),
        (
            json!({"subscription_ids":["s"],"action":"reset_quota"}),
            "INVALID_INPUT",
        ),
    ] {
        let (s, r) = api(&app, "POST", PATH, Some(v), t).await;
        assert_eq!(s, 400);
        assert_eq!(r["reason"], reason);
    }
    assert_eq!(
        api(
            &app,
            "POST",
            PATH,
            Some(json!({"subscription_ids":["s"],"daily":"yes","action":"revoke"})),
            t
        )
        .await
        .0,
        400
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM user_subscriptions WHERE deleted_at IS NOT NULL"
        )
        .fetch_one(&db)
        .await
        .unwrap(),
        0
    );
    let v = json!({"subscription_ids":vec!["missing";100],"action":"revoke"});
    assert_eq!(
        api(&app, "POST", PATH, Some(v), t).await.1["data"]["failed_count"],
        1
    );
    sqlx::query("UPDATE installation SET native_dispatch=0")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "POST", PATH, Some(legal), t).await.0, 503);
}

#[tokio::test]
async fn four_actions_preserve_order_snapshots_and_exactly_once_results() {
    let (_dir, app, db) = fixture().await;
    reset_card::seed(&db).await;
    let a = login(&app, "a").await;
    let t = a["access_token"].as_str().unwrap();
    let expiry = || {
        sqlx::query_scalar::<_, i64>("SELECT expires_at_us FROM user_subscriptions WHERE id='s'")
            .fetch_one(&db)
    };
    let initial = expiry().await.unwrap();
    let days = json!({"subscription_ids":[" s ","missing","s"],"action":"extend","days":-3});
    let (x, y) = tokio::join!(
        post(&app, t, "confirm", days.clone()),
        post(&app, t, "confirm", days.clone())
    );
    let (x, y) = if x.0 == 200 { (x, y) } else { (y, x) };
    assert_eq!(x.0, 200);
    if y.0 == 409 {
        assert_eq!(y.2["reason"], "IDEMPOTENCY_IN_PROGRESS");
    } else {
        assert_eq!(y.0, 200);
        assert_eq!(x.2, y.2);
        assert_ne!(x.1, y.1);
    }
    assert_eq!(
        x.2["data"],
        json!({"success_count":1,"failed_count":1,"results":[{"subscription_id":"s","success":true},{"subscription_id":"missing","success":false,"error":"subscription not found"}]})
    );
    assert_eq!(expiry().await.unwrap(), initial - 3 * 86_400_000_000);
    assert!(post(&app, t, "confirm", days).await.1);
    assert_eq!(
        post(
            &app,
            t,
            "confirm",
            json!({"action":"extend","days":-3,"subscription_ids":["s","missing"]})
        )
        .await
        .0,
        409
    );
    let reset = json!({"SUBSCRIPTION_IDS":["s"],"ACTION":"reset_quota","DAILY":true,"weekly":false,"monthly":null});
    assert_eq!(
        post(&app, t, "reset", reset.clone()).await.2["data"]["success_count"],
        1
    );
    sqlx::query("UPDATE user_subscriptions SET daily_usage='3' WHERE id='s' AND daily_usage='0'")
        .execute(&db)
        .await
        .unwrap();
    assert!(post(&app, t, "reset", reset).await.1);
    for action in ["revoke", "restore"] {
        let v = json!({"subscription_ids":["s"],"action":action});
        let r = post(&app, t, action, v.clone()).await;
        assert_eq!(r.2["data"]["success_count"], 1, "{r:?}");
        assert!(post(&app, t, action, v).await.1);
    }
    assert_eq!(sqlx::query_as::<_,(String,String,String,i64,i64)>("SELECT daily_usage,weekly_usage,monthly_usage,(SELECT count(*) FROM subscription_admin_events),(SELECT count(*) FROM subscription_reset_cards) FROM user_subscriptions WHERE id='s' AND deleted_at IS NULL").fetch_one(&db).await.unwrap(),("3".into(),"3.3".into(),"4.1".into(),2,5));
}

#[tokio::test]
async fn disconnected_unkeyed_request_finishes_after_the_first_item_commits() {
    let (_dir, app, db) = fixture().await;
    reset_card::seed(&db).await;
    let session = login(&app, "a").await;
    let mut ids = vec!["s".to_string()];
    ids.extend((0..98).map(|n| format!("missing-{n}")));
    ids.push("a-sub".into());
    let caller = tokio::spawn(async move {
        api(
            &app,
            "POST",
            PATH,
            Some(json!({"subscription_ids":ids,"action":"revoke"})),
            session["access_token"].as_str(),
        )
        .await
    });
    let events = || {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM subscription_admin_events")
            .fetch_one(&db)
    };
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        while events().await.unwrap() == 0 {
            tokio::task::yield_now().await;
        }
        caller.abort();
        match caller.await {
            Err(error) => assert!(error.is_cancelled()),
            Ok((status, _)) => assert_eq!(status, 200),
        }
        while events().await.unwrap() != 2 {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM admin_bulk_action_requests")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn same_confirmation_in_flight_returns_processing_then_replays_durably() {
    let (_dir, app, db) = fixture().await;
    reset_card::seed(&db).await;
    let session = login(&app, "a").await;
    let token = session["access_token"].as_str().unwrap();
    let payload = json!({"subscription_ids":["s","a-sub"],"action":"revoke"});
    // No request can finish while we own the database writer. Whichever
    // request reaches the local reservation first wins; scheduling is irrelevant.
    let writer = db.begin_with("BEGIN IMMEDIATE").await.unwrap();
    let send = || {
        let (router, bearer, body) = (app.clone(), token.to_owned(), payload.clone());
        tokio::spawn(async move { post(&router, &bearer, "in-flight", body).await })
    };
    let (mut a, mut b) = (send(), send());
    let (other, owner) = tokio::time::timeout(std::time::Duration::from_secs(3), async {
        tokio::select! {r=&mut a=>(r.unwrap(),b), r=&mut b=>(r.unwrap(),a)}
    })
    .await
    .expect("live retry must not wait for SQLite's writer");
    assert_eq!(other.0, 409);
    assert_eq!(other.2["reason"], "IDEMPOTENCY_IN_PROGRESS");
    let conflict = post(
        &app,
        token,
        "in-flight",
        json!({"subscription_ids":["s"],"action":"revoke"}),
    )
    .await;
    assert_eq!(conflict.2["reason"], "IDEMPOTENCY_KEY_CONFLICT");
    writer.rollback().await.unwrap();
    let completed = owner.await.unwrap();
    assert_eq!(completed.0, 200);
    assert_eq!(completed.2["data"]["success_count"], 2);
    let replay = post(&app, token, "in-flight", payload).await;
    assert!(replay.1);
    assert_eq!(replay.2, completed.2);
}

#[tokio::test]
async fn item_savepoint_and_confirmation_resume_after_a_late_failure() {
    let (_dir, app, db) = fixture().await;
    reset_card::seed(&db).await;
    let a = login(&app, "a").await;
    let t = a["access_token"].as_str().unwrap();
    let v = json!({"subscription_ids":["s","a-sub"],"action":"revoke"});
    assert_eq!(
        post(
            &app,
            t,
            "baseline",
            json!({"subscription_ids":["missing"],"action":"revoke"})
        )
        .await
        .0,
        200
    );
    sqlx::raw_sql("CREATE TRIGGER stop_receipt BEFORE INSERT ON admin_bulk_action_items WHEN NEW.ordinal=1 BEGIN SELECT RAISE(ABORT,'unreported fixture'); END").execute(&db).await.unwrap();
    assert_eq!(post(&app, t, "resume", v.clone()).await.0, 503);
    let count = || {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM subscription_admin_events")
            .fetch_one(&db)
    };
    assert_eq!(count().await.unwrap(), 1);
    sqlx::query("DROP TRIGGER stop_receipt")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        post(&app, t, "resume", v).await.2["data"]["success_count"],
        2
    );
    assert_eq!(count().await.unwrap(), 2);
    sqlx::raw_sql("CREATE TRIGGER fail_event BEFORE INSERT ON subscription_admin_events WHEN NEW.subscription_id='s' BEGIN SELECT RAISE(ABORT,'unreported fixture'); END").execute(&db).await.unwrap();
    let r = post(
        &app,
        t,
        "restore",
        json!({"subscription_ids":["s","a-sub"],"action":"restore"}),
    )
    .await;
    assert_eq!(r.2["data"]["success_count"], 1);
    assert_eq!(r.2["data"]["results"][0]["error"], "internal error");
    assert_eq!(count().await.unwrap(), 3);
    assert!(
        sqlx::query_scalar::<_, bool>(
            "SELECT deleted_at IS NOT NULL FROM user_subscriptions WHERE id='s'"
        )
        .fetch_one(&db)
        .await
        .unwrap()
    );
}
