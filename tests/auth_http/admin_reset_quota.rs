use super::*;
use chrono::Timelike;
use std::time::SystemTime;

const PATH: &str = "admin/subscriptions";
const SUBSCRIPTION: &str = "aaaaaaaa-0000-4000-8000-000000000001";
const REVOKED: &str = "bbbbbbbb-0000-4000-8000-000000000002";

async fn reset(app: &Router, token: Option<&str>, id: &str, body: Value) -> (u16, Value) {
    api(
        app,
        "POST",
        &format!("{PATH}/{id}/reset-quota"),
        Some(body),
        token,
    )
    .await
}

fn micros(value: &str) -> i64 {
    chrono::DateTime::parse_from_rfc3339(value)
        .unwrap()
        .timestamp_micros()
}

#[tokio::test]
async fn resets_only_requested_windows_and_returns_updated_subscription() {
    let (_dir, app, db) = fixture().await;
    sqlx::raw_sql(
        "INSERT INTO installation(singleton,native_dispatch) VALUES(1,1);
         INSERT INTO groups(id,name,platform) VALUES('q','Plan','openai');
         INSERT INTO user_subscriptions(
           id,user_id,group_id,status,starts_at_us,expires_at_us,
           daily_usage,weekly_usage,monthly_usage,
           daily_window_start_us,weekly_window_start_us,monthly_window_start_us
         ) VALUES(
           'aaaaaaaa-0000-4000-8000-000000000001','b','q','active',
           1000000,4102444800000000,'1.25','2.50','3.75',
           1700000000000000,1700100000000000,1700200000000000
         );
         INSERT INTO user_subscriptions(
           id,user_id,group_id,status,starts_at_us,expires_at_us,deleted_at
         ) VALUES(
           'bbbbbbbb-0000-4000-8000-000000000002','b','q','active',
           1000000,4102444800000000,1700000000000000
         );",
    )
    .execute(&db)
    .await
    .unwrap();

    let admin = login(&app, "a").await;
    let admin_token = admin["access_token"].as_str().unwrap();
    let member = login_only(&app, "b").await;
    let member_token = member["access_token"].as_str().unwrap();

    assert_eq!(
        reset(&app, None, SUBSCRIPTION, json!({"daily":true}))
            .await
            .0,
        401
    );
    assert_eq!(
        reset(
            &app,
            Some(member_token),
            SUBSCRIPTION,
            json!({"daily":true})
        )
        .await
        .0,
        403
    );
    assert_eq!(
        reset(
            &app,
            Some(admin_token),
            SUBSCRIPTION,
            json!({"daily":false,"weekly":false,"monthly":false}),
        )
        .await
        .0,
        400
    );
    assert_eq!(
        reset(&app, Some(admin_token), "not-a-uuid", json!({"daily":true}))
            .await
            .0,
        400
    );
    let (status, body) = reset(&app, Some(admin_token), REVOKED, json!({"daily":true})).await;
    assert_eq!(
        (status, body),
        (
            404,
            json!({"code":404,"reason":"SUBSCRIPTION_NOT_FOUND","message":"subscription not found"})
        )
    );

    let (status, first) = reset(
        &app,
        Some(admin_token),
        SUBSCRIPTION,
        json!({"daily":true,"weekly":false,"monthly":false}),
    )
    .await;
    assert_eq!(status, 200);
    let data = &first["data"];
    assert_eq!(data["daily_usage_usd"], json!(0));
    assert_eq!(data["weekly_usage_usd"].to_string(), "2.50");
    assert_eq!(data["monthly_usage_usd"].to_string(), "3.75");
    assert_eq!(data["weekly_window_start"], json!("2023-11-16T02:00:00Z"));
    assert_eq!(data["monthly_window_start"], json!("2023-11-17T05:46:40Z"));
    let daily = chrono::DateTime::parse_from_rfc3339(data["daily_window_start"].as_str().unwrap())
        .unwrap()
        .with_timezone(&chrono_tz::Asia::Shanghai);
    let updated = chrono::DateTime::parse_from_rfc3339(data["updated_at"].as_str().unwrap())
        .unwrap()
        .with_timezone(&chrono_tz::Asia::Shanghai);
    assert_eq!(daily.date_naive(), updated.date_naive());
    assert_eq!((daily.hour(), daily.minute(), daily.second()), (0, 0, 0));
    assert_eq!(data["reset_cards"]["available_count"], json!(0));

    let (status, second) = reset(
        &app,
        Some(admin_token),
        SUBSCRIPTION,
        json!({"daily":false,"weekly":true,"monthly":false}),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(second["data"]["daily_usage_usd"], json!(0));
    assert_eq!(second["data"]["monthly_usage_usd"].to_string(), "3.75");
    assert!(
        micros(second["data"]["weekly_window_start"].as_str().unwrap())
            >= chrono::DateTime::<chrono::Utc>::from(SystemTime::now()).timestamp_micros()
                - 2_000_000
    );

    let (status, third) = reset(
        &app,
        Some(admin_token),
        SUBSCRIPTION,
        json!({"daily":false,"weekly":false,"monthly":true}),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(third["data"]["daily_usage_usd"], json!(0));
    assert_eq!(third["data"]["weekly_usage_usd"], json!(0));
    assert_eq!(third["data"]["monthly_usage_usd"], json!(0));

    let row: (String, String, String, i64, i64) = sqlx::query_as(
        "SELECT daily_usage,weekly_usage,monthly_usage,expires_at_us,deleted_at IS NOT NULL
         FROM user_subscriptions WHERE id=?",
    )
    .bind(SUBSCRIPTION)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(
        row,
        ("0".into(), "0".into(), "0".into(), 4102444800000000, 0)
    );
}

#[tokio::test]
async fn all_windows_reset_together_and_storage_failure_does_not_partially_write() {
    let (_dir, app, db) = fixture().await;
    sqlx::raw_sql(
        "INSERT INTO installation(singleton,native_dispatch) VALUES(1,1);
         INSERT INTO groups(id,name,platform) VALUES('q','Plan','openai');
         INSERT INTO user_subscriptions(
           id,user_id,group_id,status,starts_at_us,expires_at_us,
           daily_usage,weekly_usage,monthly_usage
         ) VALUES(
           'aaaaaaaa-0000-4000-8000-000000000001','b','q','expired',
           1,10,'4','5','6'
         );",
    )
    .execute(&db)
    .await
    .unwrap();
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str().unwrap();

    let (status, data) = reset(
        &app,
        Some(token),
        SUBSCRIPTION,
        json!({"daily":true,"weekly":true,"monthly":true}),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(data["data"]["status"], json!("expired"));
    assert_eq!(data["data"]["daily_usage_usd"], json!(0));
    assert_eq!(data["data"]["weekly_usage_usd"], json!(0));
    assert_eq!(data["data"]["monthly_usage_usd"], json!(0));
    assert_eq!(
        data["data"]["weekly_window_start"],
        data["data"]["monthly_window_start"]
    );

    sqlx::query(
        "UPDATE user_subscriptions SET daily_usage='7',weekly_usage='8',monthly_usage='9' WHERE id=?",
    )
    .bind(SUBSCRIPTION)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "CREATE TRIGGER reset_quota_failure BEFORE UPDATE OF daily_usage ON user_subscriptions
         BEGIN SELECT RAISE(ABORT, 'fixture'); END",
    )
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(
        reset(
            &app,
            Some(token),
            SUBSCRIPTION,
            json!({"daily":true,"weekly":true,"monthly":true}),
        )
        .await
        .0,
        503
    );
    let values: (String, String, String) = sqlx::query_as(
        "SELECT daily_usage,weekly_usage,monthly_usage FROM user_subscriptions WHERE id=?",
    )
    .bind(SUBSCRIPTION)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(values, ("7".into(), "8".into(), "9".into()));
}

#[tokio::test]
async fn mixed_resets_compose_and_late_projection_failure_rolls_back() {
    let (_dir, app, db) = fixture().await;
    sqlx::raw_sql("INSERT INTO groups(id,name) VALUES('q','Plan');
        INSERT INTO user_subscriptions(id,user_id,group_id,status,starts_at_us,expires_at_us,daily_usage,weekly_usage,monthly_usage) VALUES('aaaaaaaa-0000-4000-8000-000000000001','b','q','suspended',1,100,'1','2','3');")
        .execute(&db).await.unwrap();
    let session = login_only(&app, "a").await;
    let token = session["access_token"].as_str();
    let post = |body| reset(&app, token, SUBSCRIPTION, body);
    assert_eq!(post(json!({"daily":true})).await.0, 423);
    admin_compliance::acknowledge_fixture(&app, token).await;
    assert_eq!(post(json!({"daily":true})).await.0, 503);
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    for body in [
        json!({}),
        Value::Null,
        json!({"x":true,"daily":null}),
        json!({"daily":false}),
    ] {
        assert_eq!(
            post(body).await,
            (
                400,
                json!({"code":400,"message":"At least one of 'daily', 'weekly', or 'monthly' must be true"})
            )
        );
    }
    for body in [json!({"daily":"true"}), json!({"weekly":1}), json!([])] {
        let (status, res) = post(body).await;
        assert_eq!(status, 400);
        assert!(
            res["message"]
                .as_str()
                .unwrap()
                .starts_with("Invalid request:")
        );
        assert!(res.get("reason").is_none());
    }
    let (daily, monthly) = tokio::join!(
        post(json!({"DAILY":true,"weekly":null,"unknown":{"x":1}})),
        post(json!({"monthly":true}))
    );
    assert_eq!((daily.0, monthly.0), (200, 200));
    let (_, r) = api(&app, "GET", &format!("{PATH}/{SUBSCRIPTION}"), None, token).await;
    let row = &r["data"];
    assert_eq!(row["status"], "suspended");
    assert_eq!(row["daily_usage_points"], 0);
    assert_eq!(row["monthly_usage_points"], 0);
    assert_eq!(row["weekly_usage_points"], 2);
    assert!(row["weekly_window_start"].is_null());
    // The original route has no idempotency wrapper. Repeating a confirmation
    // must not return the old DTO or skip usage accumulated in between.
    for amount in ["4.25", "8.75"] {
        sqlx::query("UPDATE user_subscriptions SET weekly_usage=? WHERE id=?")
            .bind(amount)
            .bind(SUBSCRIPTION)
            .execute(&db)
            .await
            .unwrap();
        let res = app
            .clone()
            .oneshot(
                Request::post(format!("/api/v1/{PATH}/{SUBSCRIPTION}/reset-quota"))
                    .header("authorization", format!("Bearer {}", token.unwrap()))
                    .header("idempotency-key", "repeat-confirmation")
                    .body(Body::from(r#"{"Weekly":true,"weekly":null}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), 200);
        assert!(!res.headers().contains_key("x-idempotency-replayed"));
        let usage: String =
            sqlx::query_scalar("SELECT weekly_usage FROM user_subscriptions WHERE id=?")
                .bind(SUBSCRIPTION)
                .fetch_one(&db)
                .await
                .unwrap();
        assert_eq!(usage, "0");
    }
    // A damaged untouched column makes DTO projection fail AFTER the UPDATE.
    sqlx::query("UPDATE user_subscriptions SET monthly_usage='invalid',daily_usage='7', daily_window_start_us=12,updated_at_us=34 WHERE id=?").bind(SUBSCRIPTION).execute(&db).await.unwrap();
    assert_eq!(post(json!({"daily":true})).await.0, 503);
    let stored: (String, i64, i64) = sqlx::query_as(
        "SELECT daily_usage,daily_window_start_us,updated_at_us FROM user_subscriptions WHERE id=?",
    )
    .bind(SUBSCRIPTION)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(stored, ("7".into(), 12, 34));
}
