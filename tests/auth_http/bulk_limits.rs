use super::*;

const LIMITS: &str = "admin/users/batch-limits";
const CONC: &str = "admin/users/batch-concurrency";

async fn send(app: &Router, path: &str, token: Option<&str>, body: Value) -> (u16, Value) {
    api(app, "POST", path, Some(body), token).await
}
async fn read(db: &sqlx::SqlitePool, id: &str) -> (i64, i64) {
    sqlx::query_as("SELECT concurrency,rpm_limit FROM users WHERE id=?")
        .bind(id)
        .fetch_one(db)
        .await
        .unwrap()
}

#[tokio::test]
async fn bulk_limits_admin_validation_selected_all_and_no_other_effects() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let ordinary = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    for path in [LIMITS, CONC] {
        assert_eq!(send(&app, path, None, json!({})).await.0, 401);
        assert_eq!(
            send(&app, path, ordinary["access_token"].as_str(), json!({}))
                .await
                .0,
            403
        );
    }
    for (input, msg) in [
        (
            json!({}),
            "at least one of concurrency or rpm_limit is required",
        ),
        (
            json!({"rpm_limit":null,"concurrency":null,"all":true}),
            "at least one of concurrency or rpm_limit is required",
        ),
        (
            json!({"rpm_limit":0,"user_ids":null}),
            "user_ids is required unless all=true",
        ),
        (
            json!({"rpm_limit":1,"user_ids":vec!["";501]}),
            "user_ids cannot exceed 500",
        ),
    ] {
        let (s, v) = send(&app, LIMITS, jwt, input).await;
        assert_eq!((s, v["message"].as_str()), (400, Some(msg)));
    }
    for input in [
        json!({"all":true,"rpm_limit":-1}),
        json!({"all":true,"concurrency":-1}),
        json!({"all":true,"rpm_limit":"8"}),
        json!({"all":true,"concurrency":0.5}),
    ] {
        assert_eq!(send(&app, LIMITS, jwt, input).await.0, 400);
    }
    let id = uuid::Uuid::now_v7().to_string();
    let archived = uuid::Uuid::now_v7().to_string();
    let missing = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO users(id,email,role,status,password_hash,concurrency,rpm_limit,deleted_at) VALUES(?,'disabled@example.test','user','disabled','x',7,17,NULL),(?,'archived@example.test','user','active','x',3,19,'then')").bind(&id).bind(&archived).execute(&db).await.unwrap();
    let pick =
        json!({"user_ids":[id,id.to_uppercase(),id,"",null,archived,missing],"concurrency":0});
    for _ in 0..2 {
        let (s, v) = send(&app, LIMITS, jwt, pick.clone()).await;
        assert_eq!(s, 200);
        assert_eq!(v["data"], json!({"affected":1}));
    }
    assert_eq!(read(&db, &id).await, (0, 17));
    assert_eq!(read(&db, &archived).await, (3, 19));
    let bad = send(
        &app,
        LIMITS,
        jwt,
        json!({"user_ids":[id,"not_uuid"],"rpm_limit":13}),
    )
    .await;
    assert_eq!(bad.0, 500);
    assert!(!bad.1.to_string().contains("not_uuid"));
    assert_eq!(read(&db, &id).await, (0, 17));
    for ids in [json!([null, ""]), json!([missing, archived])] {
        assert_eq!(
            send(&app, LIMITS, jwt, json!({"user_ids":ids,"rpm_limit":42}))
                .await
                .1["data"],
            json!({"affected":0})
        );
    }
    sqlx::query("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<501) INSERT INTO users(id,email,role,password_hash) SELECT printf('00000000-0000-4000-8000-%012d',i),printf('bulk-%d@example.test',i),'user','x' FROM n").execute(&db).await.unwrap();
    let total: i64 = sqlx::query_scalar("SELECT count(*) FROM users WHERE deleted_at IS NULL")
        .fetch_one(&db)
        .await
        .unwrap();
    let (s, v) = send(
        &app,
        LIMITS,
        jwt,
        json!({"all":true,"user_ids":vec!["ignored";501],"rpm_limit":0}),
    )
    .await;
    assert_eq!(s, 200);
    assert_eq!(v["data"]["affected"], total);
    assert_eq!(read(&db, &id).await, (0, 0));
    assert_eq!(read(&db, &archived).await, (3, 19));
    let unchanged:(i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM user_admin_edit_events),(SELECT count(*) FROM wallet_usage_debits),(SELECT count(*) FROM wallet_balances WHERE recharge_balance<>'0.00000000')").fetch_one(&db).await.unwrap();
    assert_eq!(unchanged, (0, 0, 0));
    sqlx::query("CREATE TRIGGER fail_bulk_update BEFORE UPDATE OF rpm_limit ON users WHEN NEW.id='b' BEGIN SELECT RAISE(ABORT,'synthetic failure'); END").execute(&db).await.unwrap();
    assert_eq!(
        send(
            &app,
            LIMITS,
            jwt,
            json!({"all":true,"rpm_limit":123,"concurrency":151})
        )
        .await
        .0,
        500
    );
    assert_eq!(read(&db, &id).await, (0, 0));
    assert_eq!(read(&db, &archived).await, (3, 19));
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM users WHERE concurrency=151 OR rpm_limit=123"
        )
        .fetch_one(&db)
        .await
        .unwrap(),
        0
    );
}

#[tokio::test]
async fn bulk_limits_old_concurrency_set_add_clamp_and_atomic_overflow() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let id = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO users(id,email,role,password_hash,concurrency,rpm_limit) VALUES(?,'limit@example.test','user','unused',1,42)").bind(&id).execute(&db).await.unwrap();
    for input in [
        json!({"all":true,"mode":"other"}),
        json!({"all":true,"mode":"set","user_ids":vec!["ignored";501]}),
        json!({"mode":"add","concurrency":1}),
    ] {
        assert_eq!(send(&app, CONC, jwt, input).await.0, 400);
    }
    for (mode, n, expected) in [
        ("set", -3, 0),
        ("add", 6, 6),
        ("add", -10, 0),
        ("set", 12, 12),
    ] {
        let (s, v) = send(
            &app,
            CONC,
            jwt,
            json!({"user_ids":[id,id],"mode":mode,"concurrency":n}),
        )
        .await;
        assert_eq!(s, 200);
        assert_eq!(v["data"], json!({"affected":1}));
        assert_eq!(read(&db, &id).await, (expected, 42));
    }
    let add = || {
        send(
            &app,
            CONC,
            jwt,
            json!({"user_ids":[id],"mode":"add","concurrency":1}),
        )
    };
    let (a, b) = tokio::join!(add(), add());
    assert_eq!((a.0, b.0), (200, 200));
    assert_eq!(read(&db, &id).await, (14, 42));
    sqlx::query("UPDATE users SET concurrency=2147483647 WHERE id='a'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        send(
            &app,
            CONC,
            jwt,
            json!({"all":true,"mode":"add","concurrency":1})
        )
        .await
        .0,
        500
    );
    assert_eq!(read(&db, &id).await, (14, 42));
    assert_eq!(
        send(
            &app,
            LIMITS,
            jwt,
            json!({"user_ids":[id],"rpm_limit":2147483648_i64})
        )
        .await
        .0,
        500
    );
    assert_eq!(read(&db, &id).await, (14, 42));
    assert_eq!(
        send(&app, CONC, jwt, json!({"user_ids":[id],"mode":"set"}))
            .await
            .0,
        200
    );
    assert_eq!(read(&db, &id).await, (0, 42));
}
