use super::*;

const PATH: &str = "admin/subscriptions";
const S: &str = "aaaaaaaa-0000-4000-8000-000000000001";
const EXPIRED: &str = "bbbbbbbb-0000-4000-8000-000000000002";
const GONE: &str = "cccccccc-0000-4000-8000-000000000003";

async fn post_id(
    app: &Router,
    id: &str,
    t: &str,
    key: Option<&str>,
    days: Value,
) -> (u16, bool, Value) {
    let mut req = Request::post(format!("/api/v1/{PATH}/{id}/extend"))
        .header("authorization", format!("Bearer {t}"))
        .header("content-type", "application/json");
    if let Some(key) = key {
        req = req.header("idempotency-key", key);
    }
    let r = app
        .clone()
        .oneshot(
            req.body(Body::from(json!({"days":days}).to_string()))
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

async fn post(app: &Router, t: &str, key: Option<&str>, days: Value) -> (u16, bool, Value) {
    post_id(app, S, t, key, days).await
}

#[tokio::test]
async fn failed_receipt_rolls_back_and_simultaneous_retries_adjust_once() {
    let (_dir, app, db) = fixture().await;
    let auth = login(&app, "a").await;
    let token = auth["access_token"].as_str().unwrap();
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1); INSERT INTO groups(id,name,platform) VALUES('q','Plan','openai'); INSERT INTO pending_subscriptions(id,user_id,group_id,platform,validity_days,source_type,status,expected_activation_us,created_at_us,updated_at_us) VALUES('p','b','q','openai',1,'fixture','PENDING',12,1,1); CREATE TRIGGER refuse_receipt BEFORE INSERT ON admin_extend_requests BEGIN SELECT RAISE(ABORT,'fixture'); END;").execute(&db).await.unwrap();
    let initial = chrono::DateTime::parse_from_rfc3339("2080-01-03T05:06:07.123456Z")
        .unwrap()
        .timestamp_micros();
    sqlx::query("INSERT INTO user_subscriptions(id,user_id,group_id,starts_at_us,expires_at_us,status) VALUES(?,'b','q',1,?,'suspended')").bind(S).bind(initial).execute(&db).await.unwrap();
    let state = || {
        sqlx::query_as::<_,(i64,Option<String>,i64,i64)>("SELECT s.expires_at_us,p.blocked_by,p.expected_activation_us,(SELECT count(*) FROM admin_extend_requests) FROM user_subscriptions s CROSS JOIN pending_subscriptions p WHERE s.id=? AND p.id='p'").bind(S).fetch_one(&db)
    };
    assert_eq!(post(&app, token, Some("race"), json!(-2)).await.0, 503);
    assert_eq!(state().await.unwrap(), (initial, None, 12, 0));
    sqlx::query("DROP TRIGGER refuse_receipt")
        .execute(&db)
        .await
        .unwrap();
    let (x, y) = tokio::join!(
        post(&app, token, Some("race"), json!(-2)),
        post(&app, token, Some("race"), json!(-2))
    );
    assert_eq!((x.0, y.0), (200, 200));
    assert_eq!(x.2, y.2);
    assert_ne!(x.1, y.1);
    assert_eq!(x.2["data"]["status"], "suspended");
    let next = initial - 2 * 86_400_000_000;
    assert_eq!(state().await.unwrap(), (next, Some(S.into()), next, 1));
    sqlx::query("UPDATE installation SET native_dispatch=0")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(post(&app, token, Some("race"), json!(-2)).await.0, 503);
    assert_eq!(state().await.unwrap(), (next, Some(S.into()), next, 1));
}

#[tokio::test]
async fn extend_uses_original_or_current_expiry_and_refreshes_pending_blocker() {
    let (_dir, app, db) = fixture().await;
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1); INSERT INTO groups(id,name,platform) VALUES('q','Plan','OpenAI');").execute(&db).await.unwrap();
    sqlx::query("INSERT INTO user_subscriptions(id,user_id,group_id,starts_at_us,expires_at_us,status,deleted_at) VALUES(?,'b','q',1,4102444800000000,'active',NULL),(?,'a','q',1,10,'expired',NULL),(?,'a','q',1,4123480000000000,'active',3)").bind(S).bind(EXPIRED).bind(GONE).execute(&db).await.unwrap();
    let a = login_only(&app, "a").await;
    let t = a["access_token"].as_str().unwrap();
    let b = login(&app, "b").await;
    for (token, code) in [
        (None, 401),
        (b["access_token"].as_str(), 403),
        (Some(t), 423),
    ] {
        assert_eq!(
            api(
                &app,
                "POST",
                &format!("{PATH}/{S}/extend"),
                Some(json!({"days":1})),
                token
            )
            .await
            .0,
            code
        );
    }
    admin_compliance::acknowledge_fixture(&app, Some(t)).await;
    sqlx::query("INSERT INTO pending_subscriptions(id,user_id,group_id,platform,validity_days,source_type,status,expected_activation_us,created_at_us,updated_at_us) VALUES('pending','b','q','openai',7,'fixture','PENDING',12,1,1)").execute(&db).await.unwrap();
    let first = post(&app, t, Some("extend-one"), json!(2)).await;
    assert_eq!(first.0, 200);
    let row = &first.2["data"];
    assert_eq!(row["id"], S);
    assert_eq!(row["expires_at"], "2099-12-31T23:59:59Z");
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT expected_activation_us FROM pending_subscriptions WHERE id='pending'"
        )
        .fetch_one(&db)
        .await
        .unwrap(),
        4102444799000000
    );
    sqlx::query("UPDATE user_subscriptions SET expires_at_us=10,status='expired' WHERE id=?")
        .bind(S)
        .execute(&db)
        .await
        .unwrap();
    let expired = post(&app, t, Some("extend-expired"), json!(1)).await;
    assert_eq!(expired.0, 200);
    assert_eq!(expired.2["data"]["status"], "active");
    let now: i64 = sqlx::query_scalar("SELECT expires_at_us FROM user_subscriptions WHERE id=?")
        .bind(S)
        .fetch_one(&db)
        .await
        .unwrap();
    let clock =
        chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    assert!((now - clock - 86_400_000_000).abs() < 5_000_000);
    assert_eq!(
        post_id(&app, EXPIRED, t, Some("bad-short"), json!(-1))
            .await
            .0,
        400
    );
    assert_eq!(post_id(&app, GONE, t, Some("gone"), json!(1)).await.0, 404);
    let repeat = post_id(&app, &S.to_uppercase(), t, Some("extend-one"), json!(2)).await;
    assert!(repeat.1);
    assert_eq!(repeat.2, first.2);
    assert_eq!(post_id(&app, "bad-id", t, None, json!(2)).await.0, 400);
    assert_eq!(
        post(&app, t, None, json!(-2)).await.2["reason"],
        "ADJUST_WOULD_EXPIRE"
    );
    assert_eq!(post(&app, t, Some("extend-one"), json!(3)).await.0, 409);
    assert_eq!(post(&app, t, None, json!(0)).await.0, 400);
    for days in [json!(36501), json!(-36501), json!("2"), Value::Null] {
        assert_eq!(post(&app, t, None, days).await.0, 400);
    }
}
