use super::*;
use axum::http::HeaderMap;

async fn post(
    app: &Router,
    id: &str,
    t: Option<&str>,
    key: Option<&str>,
) -> (u16, HeaderMap, Value) {
    let mut req = Request::post(format!("/api/v1/subscriptions/{id}/reset-card"))
        .header("content-type", "application/json");
    if let Some(t) = t {
        req = req.header("authorization", format!("Bearer {t}"));
    }
    if let Some(k) = key {
        req = req.header("idempotency-key", k);
    }
    let r = app
        .clone()
        .oneshot(req.body(Body::from("{}")).unwrap())
        .await
        .unwrap();
    let (p, b) = r.into_parts();
    (
        p.status.as_u16(),
        p.headers,
        serde_json::from_slice(&to_bytes(b, 262144).await.unwrap()).unwrap_or(Value::Null),
    )
}
pub(super) async fn seed(db: &sqlx::SqlitePool) {
    sqlx::raw_sql(r#"INSERT INTO installation(singleton,native_dispatch) VALUES(1,1);
        INSERT INTO groups(id,name,config) VALUES('q','Weekly','{"weekly_limit_usd":5}');
        INSERT INTO user_subscriptions(id,user_id,group_id,starts_at_us,expires_at_us,daily_usage,weekly_usage,monthly_usage,daily_window_start_us,monthly_window_start_us) VALUES('s','b','q',1,4102444800000000,'2.0000000001','3.3','4.1',1000000,1000000),('a-sub','a','q',1,4102444800000000,'0','0','0',NULL,NULL);
        INSERT INTO subscription_reset_cards(id,subscription_id,user_id,group_id,status,issued_us,expires_us,source_type,source_id,grant_batch_id,grant_index,created_us,updated_us) SELECT value,'s','b','q','available',CASE WHEN key=1 THEN 3 ELSE 1 END,CASE WHEN key=0 THEN 1 WHEN key=4 THEN 4102444800000001 ELSE 4102444800000000 END,'manual','source','batch',key,1,1 FROM json_each('["expired","C","B","A","later"]');"#).execute(db).await.unwrap();
}

#[tokio::test]
async fn old_candidate_must_prove_confirmations_and_feature_policy_before_replay() {
    let (_dir, app, db) = fixture().await;
    seed(&db).await;
    let b = login(&app, "b").await;
    let t = b["access_token"].as_str();
    sqlx::raw_sql(
        "UPDATE installation SET native_dispatch=0;
      INSERT INTO legacy_usage_manifest VALUES(1,'src',0,NULL,NULL,'0','0','0');
      INSERT INTO legacy_grant_manifest VALUES(1,'src',0,0,0,0);
      INSERT INTO legacy_hold_manifest VALUES(1,'src',0,0,0,0,0,0);
      INSERT INTO legacy_payment_order_manifest VALUES(1,'src',0,0,0,0);
      INSERT INTO legacy_payment_config VALUES(1,'src','{}','',0,0);
      INSERT INTO legacy_payment_access_policy VALUES(1,'src',0);
      INSERT INTO legacy_pending_manifest VALUES(1,'src',0,0,0,0,0);
      INSERT INTO legacy_reset_card_manifest VALUES(1,'src',5,5,0,0,0,1);",
    )
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(api(&app, "GET", "subscriptions", None, t).await.0, 200);
    assert_eq!(post(&app, "s", t, Some("k")).await.0, 503);
    sqlx::query("INSERT INTO legacy_reset_replay_manifest VALUES(1,'other',0,0)")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(post(&app, "s", t, Some("k")).await.0, 503);
    sqlx::query("UPDATE legacy_reset_replay_manifest SET source_id='src'")
        .execute(&db)
        .await
        .unwrap();
    let receipt = post(&app, "s", t, Some("k")).await;
    assert_eq!(receipt.0, 200);
    assert_eq!(receipt.2["data"]["reset_cards"]["available_count"], 3);
    for (sql, status) in [
        (
            "UPDATE legacy_payment_config SET settings='{\"subscription_enabled\":\"false\"}'",
            404,
        ),
        (
            "UPDATE legacy_payment_config SET settings='{}'; UPDATE legacy_payment_access_policy SET admin_only=1",
            403,
        ),
        (
            "UPDATE legacy_payment_access_policy SET admin_only=0; UPDATE panel_settings SET backend_mode_enabled=1",
            403,
        ),
    ] {
        sqlx::raw_sql(sql).execute(&db).await.unwrap();
        assert_eq!(post(&app, "s", t, Some("k")).await.0, status);
    }
    sqlx::query("UPDATE panel_settings SET backend_mode_enabled=0")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(post(&app, "s", t, Some("k")).await.2, receipt.2);
    sqlx::query("UPDATE reset_card_replays SET expires_us=1")
        .execute(&db)
        .await
        .unwrap();
    let fresh = post(&app, "s", t, Some("k")).await;
    assert_eq!(fresh.0, 200);
    assert!(!fresh.1.contains_key("x-idempotency-replayed"));
    assert_eq!(fresh.2["data"]["reset_cards"]["available_count"], 2);
}

#[tokio::test]
async fn same_confirmation_only_consumes_once_and_preserves_other_windows() {
    let (_dir, app, db) = fixture().await;
    seed(&db).await;
    let b = login(&app, "b").await;
    let t = b["access_token"].as_str();
    let (x, y) = tokio::join!(
        post(&app, "s", t, Some("click")),
        post(&app, "s", t, Some("click"))
    );
    assert_eq!((x.0, y.0), (200, 200));
    assert_eq!(x.2, y.2);
    assert_ne!(
        x.1.contains_key("x-idempotency-replayed"),
        y.1.contains_key("x-idempotency-replayed")
    );
    let r = &x.2["data"];
    assert_eq!(r["subscription"]["weekly_usage_points"], 0);
    assert_eq!(r["subscription"]["weekly_window_start"], r["reset_at"]);
    assert_eq!(r["reset_cards"], r["subscription"]["reset_cards"]);
    assert_eq!(r["reset_cards"]["available_count"], 3);
    assert_eq!(
        r["subscription"]["daily_usage_usd"].to_string(),
        "2.0000000001"
    );
    let dt = |key: &str| {
        chrono::DateTime::parse_from_rfc3339(r[key].as_str().unwrap())
            .unwrap()
            .timestamp_micros()
    };
    assert_eq!(dt("weekly_window_end") - dt("reset_at"), 7 * 86_400_000_000);
    let got:(String,i64,String,String,String,i64,i64)=sqlx::query_as("SELECT c.id,c.consumed_us,c.consumed_by,s.daily_usage,s.monthly_usage,s.daily_window_start_us,s.monthly_window_start_us FROM subscription_reset_cards c JOIN user_subscriptions s ON s.id=c.subscription_id WHERE c.status='consumed'").fetch_one(&db).await.unwrap();
    assert_eq!(
        got,
        (
            "A".into(),
            dt("reset_at"),
            "b".into(),
            "2.0000000001".into(),
            "4.1".into(),
            1000000,
            1000000
        )
    );
    assert_eq!(
        post(&app, "s", t, Some("click-next")).await.2["data"]["reset_cards"]["available_count"],
        2
    );
    assert_eq!(post(&app, "s", t, Some("click")).await.2, x.2);
    assert_eq!(
        post(&app, "a-sub", t, Some("click")).await.2["reason"],
        "IDEMPOTENCY_KEY_CONFLICT"
    );
    let a = login(&app, "a").await;
    assert_eq!(
        post(&app, "s", a["access_token"].as_str(), Some("click"))
            .await
            .2["reason"],
        "IDEMPOTENCY_KEY_CONFLICT"
    );
}

#[tokio::test]
async fn unusable_card_and_late_failure_leave_both_subscription_and_card_unchanged() {
    let (_dir, app, db) = fixture().await;
    seed(&db).await;
    let b = login(&app, "b").await;
    let t = b["access_token"].as_str();
    assert_eq!(post(&app, "s", None, None).await.0, 401);
    for (id, key, status, reason) in [
        ("missing", None, 404, "SUBSCRIPTION_NOT_FOUND"),
        ("a-sub", None, 403, "RESET_CARD_FORBIDDEN"),
        ("s", Some("bad key"), 400, "IDEMPOTENCY_KEY_INVALID"),
    ] {
        let r = post(&app, id, t, key).await;
        assert_eq!((r.0, r.2["reason"].as_str()), (status, Some(reason)));
    }
    for (sql, code) in [
        (
            "UPDATE user_subscriptions SET status='paused' WHERE id='s'",
            "SUBSCRIPTION_INACTIVE",
        ),
        (
            "UPDATE user_subscriptions SET status='active'; UPDATE groups SET status='disabled' WHERE id='q'",
            "RESET_CARD_FORBIDDEN",
        ),
        (
            "UPDATE groups SET status='active',config='{}' WHERE id='q'",
            "WEEKLY_LIMIT_NOT_CONFIGURED",
        ),
        (
            "UPDATE groups SET config='{\"weekly_limit_usd\":1}' WHERE id='q'; UPDATE subscription_reset_cards SET user_id='a' WHERE id='A'",
            "RESET_CARD_FORBIDDEN",
        ),
        (
            "UPDATE subscription_reset_cards SET user_id='b',expires_us=1",
            "RESET_CARD_NOT_AVAILABLE",
        ),
    ] {
        sqlx::raw_sql(sql).execute(&db).await.unwrap();
        assert_eq!(post(&app, "s", t, None).await.2["reason"], code);
    }
    sqlx::raw_sql("UPDATE subscription_reset_cards SET expires_us=4102444800000000 WHERE id='A'; CREATE TRIGGER refuse_receipt BEFORE INSERT ON reset_card_replays BEGIN SELECT RAISE(ABORT,'fixture'); END;").execute(&db).await.unwrap();
    assert_eq!(post(&app, "s", t, Some("retry")).await.0, 503);
    let state:(String,String,i64)=sqlx::query_as("SELECT status,(SELECT weekly_usage FROM user_subscriptions WHERE id='s'),(SELECT count(*) FROM reset_card_replays) FROM subscription_reset_cards WHERE id='A'").fetch_one(&db).await.unwrap();
    assert_eq!(state, ("available".into(), "3.3".into(), 0));
    sqlx::query("DROP TRIGGER refuse_receipt")
        .execute(&db)
        .await
        .unwrap();
    let (x, y) = tokio::join!(
        post(&app, "s", t, Some("retry")),
        post(&app, "s", t, Some("other"))
    );
    let mut statuses = [x.0, y.0];
    statuses.sort();
    assert_eq!(statuses, [200, 409]);
}
