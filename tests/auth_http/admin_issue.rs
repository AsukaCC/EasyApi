use super::*;

const PATH: &str = "admin/subscriptions/reset-cards/issue";

#[tokio::test]
async fn previous_ledger_sequences_outlive_the_confirmation_even_when_already_used() {
    let (_dir, app, db) = fixture().await;
    reset_card::seed(&db).await;
    let a = login(&app, "a").await;
    let t = a["access_token"].as_str().unwrap();
    sqlx::raw_sql("UPDATE subscription_reset_cards SET source_type='admin_issue',source_id='prior-operation',status=CASE WHEN grant_index=0 THEN 'consumed' ELSE 'revoked' END WHERE grant_index IN (0,2)").execute(&db).await.unwrap();
    let req = json!({"subscription_ids":["s"],"quantity":1000,"validity_days":1});
    let r = post(&app, t, "prior-operation", &req).await;
    assert_eq!(
        (r.0, r.2["data"]["total_issued"].as_i64()),
        (200, Some(998))
    );
    let row:(i64,i64,i64,i64)=sqlx::query_as("SELECT count(*),count(DISTINCT grant_index),sum(status='available'),sum(issued_by='a') FROM subscription_reset_cards WHERE source_type='admin_issue' AND source_id='prior-operation'").fetch_one(&db).await.unwrap();
    assert_eq!(row, (1000, 1000, 998, 998));
    assert_eq!(sqlx::query_as::<_,(i64,String)>("SELECT grant_index,status FROM subscription_reset_cards WHERE source_type='admin_issue' AND grant_index IN (0,2) ORDER BY grant_index").fetch_all(&db).await.unwrap(),[(0,"consumed".to_owned()),(2,"revoked".to_owned())]);
}

#[tokio::test]
async fn issue_receipt_failure_rolls_back_one_subscription_and_resumes_the_batch() {
    let (_dir, app, db) = fixture().await;
    reset_card::seed(&db).await;
    let a = login(&app, "a").await;
    let t = a["access_token"].as_str().unwrap();
    let req = json!({"subscription_ids":["s","a-sub"],"quantity":3,"validity_days":2});
    sqlx::query("CREATE TRIGGER stop_second BEFORE INSERT ON admin_issue_items WHEN NEW.ordinal=1 BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    assert_eq!(post(&app, t, "resume", &req).await.0, 503);
    let before=sqlx::query_as::<_,(String,String,i64)>("SELECT id,grant_batch_id,grant_index FROM subscription_reset_cards WHERE source_type='admin_issue' ORDER BY grant_index").fetch_all(&db).await.unwrap();
    assert_eq!(before.len(), 3);
    assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*) FROM subscription_reset_cards WHERE subscription_id='a-sub' AND source_type='admin_issue'").fetch_one(&db).await.unwrap(),0);
    sqlx::query("DROP TRIGGER stop_second")
        .execute(&db)
        .await
        .unwrap();
    let r = post(&app, t, "resume", &req).await;
    assert_eq!(r.2["data"]["total_issued"], 6);
    assert_eq!(post(&app, t, "resume", &req).await, (200, true, r.2));
    assert_eq!(before,sqlx::query_as::<_,(String,String,i64)>("SELECT id,grant_batch_id,grant_index FROM subscription_reset_cards WHERE source_type='admin_issue' AND subscription_id='s' ORDER BY grant_index").fetch_all(&db).await.unwrap());
    let unkeyed = json!({"subscription_ids":["s"],"quantity":1,"validity_days":3650});
    for _ in 0..2 {
        assert_eq!(
            api(&app, "POST", PATH, Some(unkeyed.clone()), Some(t))
                .await
                .1["data"]["total_issued"],
            1
        );
    }
    assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(DISTINCT source_id) FROM subscription_reset_cards WHERE source_type='admin_issue' AND expires_us-issued_us=315360000000000").fetch_one(&db).await.unwrap(),2);
}
async fn post(app: &Router, t: &str, key: &str, body: &Value) -> (u16, bool, Value) {
    let res = app
        .clone()
        .oneshot(
            Request::post(format!("/api/v1/{PATH}"))
                .header("authorization", format!("Bearer {t}"))
                .header("idempotency-key", key)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let (parts, b) = res.into_parts();
    (
        parts.status.as_u16(),
        parts.headers.contains_key("x-idempotency-replayed"),
        serde_json::from_slice(&to_bytes(b, 262144).await.unwrap()).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn admin_issue_preserves_quota_and_pays_each_non_revoked_target() {
    let (_dir, app, db) = fixture().await;
    reset_card::seed(&db).await;
    let a = login_only(&app, "a").await;
    let t = a["access_token"].as_str();
    let b = login(&app, "b").await;
    let req = json!({"subscription_ids":[" s ","missing","a-sub","gone","s"],"quantity":2});
    for (token, code) in [(None, 401), (b["access_token"].as_str(), 403), (t, 423)] {
        assert_eq!(
            api(&app, "POST", PATH, Some(req.clone()), token).await.0,
            code
        );
    }
    admin_compliance::acknowledge_fixture(&app, t).await;
    for body in [
        json!({"quantity":1}),
        json!({"subscription_ids":[],"quantity":2}),
        json!({"subscription_ids":[" "],"quantity":1}),
        json!({"subscription_ids":["s"],"quantity":1001}),
        json!({"subscription_ids":["s"],"quantity":0}),
        json!({"subscription_ids":["s"],"quantity":1,"validity_days":3651}),
    ] {
        assert_eq!(api(&app, "POST", PATH, Some(body), t).await.0, 400);
    }
    sqlx::raw_sql("UPDATE user_subscriptions SET status='expired',expires_at_us=2 WHERE id='s'; UPDATE user_subscriptions SET status='suspended' WHERE id='a-sub'; INSERT INTO groups(id,name) VALUES('old','old'); INSERT INTO user_subscriptions(id,user_id,group_id,starts_at_us,expires_at_us,deleted_at) VALUES('gone','a','old',1,9,3)").execute(&db).await.unwrap();
    let t = t.unwrap();
    let (x, y) = tokio::join!(
        post(&app, t, "manual-issue", &req),
        post(&app, t, "manual-issue", &req)
    );
    assert_eq!((x.0, y.0), (200, 200));
    assert_eq!(x.2, y.2);
    let r = &x.2["data"];
    assert_eq!(
        (
            r["success_count"].as_u64(),
            r["failed_count"].as_u64(),
            r["total_issued"].as_u64()
        ),
        (Some(2), Some(2), Some(4))
    );
    let items = r["items"].as_array().unwrap();
    assert_eq!(items.len(), 4);
    for (row, (id, count, reason)) in items.iter().zip([
        ("s", 2, None),
        ("missing", 0, Some("SUBSCRIPTION_NOT_FOUND")),
        ("a-sub", 2, None),
        ("gone", 0, Some("RESET_CARD_FORBIDDEN")),
    ]) {
        assert_eq!(row["subscription_id"], id);
        assert_eq!(row["issued_count"], count);
        assert_eq!(row["success"], reason.is_none());
        assert_eq!(row["error_code"].as_str(), reason);
    }
    assert_eq!(sqlx::query_as::<_,(i64,i64,i64,i64)>("SELECT count(*),count(DISTINCT grant_batch_id),sum(grant_index),min(expires_us-issued_us) FROM subscription_reset_cards c JOIN user_subscriptions s ON c.subscription_id=s.id AND c.user_id=s.user_id AND c.group_id=s.group_id WHERE c.issued_by='a' AND c.source_type='admin_issue' AND c.source_id='manual-issue' AND c.status='available'").fetch_one(&db).await.unwrap(),(4,2,2,30*86_400_000_000));
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT weekly_usage FROM user_subscriptions WHERE id='s'")
            .fetch_one(&db)
            .await
            .unwrap(),
        "3.3"
    );
    assert!(post(&app, t, "manual-issue", &req).await.1);
    let mut changed = req.clone();
    changed["validity_days"] = json!(30);
    assert_eq!(post(&app, t, "manual-issue", &changed).await.0, 409);
    sqlx::query("UPDATE admin_issue_requests SET expires_us=1")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        post(&app, t, "manual-issue", &req).await.2["data"]["total_issued"],
        0
    );
    sqlx::query("UPDATE installation SET native_dispatch=0")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(post(&app, t, "manual-issue", &req).await.0, 503);
}
