use super::*;

async fn post(app: &Router, id: &str, jwt: &str, key: &str, body: &Value) -> (u16, bool, Value) {
    let req = Request::post(format!("/api/v1/admin/users/{id}/balance"))
        .header("content-type", "application/json")
        .header("authorization", format!("Bearer {jwt}"))
        .header("idempotency-key", key)
        .body(Body::from(body.to_string()))
        .unwrap();
    let (p, b) = app.clone().oneshot(req).await.unwrap().into_parts();
    (
        p.status.as_u16(),
        p.headers.contains_key("x-idempotency-replayed"),
        serde_json::from_slice(&to_bytes(b, 1 << 20).await.unwrap()).unwrap_or(Value::Null),
    )
}
const ID: &str = "00000000-0000-7000-8000-000000000055";

#[tokio::test]
async fn scoped_balance_adjustments_project_replays_and_isolate_key_policies() {
    let (_dir, app, db) = fixture().await;
    native(&db).await;
    let session = login(&app, "a").await;
    let jwt = session["access_token"].as_str();
    let keys = "admin/settings/admin-api-keys";
    let mut issued = Vec::new();
    for (name, perm) in [
        ("reader", "users.balance.read"),
        ("writer", "users.balance.write"),
        ("second writer", "users.balance.write"),
    ] {
        let (status, body) = api(
            &app,
            "POST",
            keys,
            Some(json!({"name":name,"enabled":true,"policy":{"global_permissions":[perm]}})),
            jwt,
        )
        .await;
        assert_eq!(status, 200);
        issued.push(body["data"].clone());
    }
    let call = |index: usize, method: &str, leaf: &str| {
        let req = Request::builder()
            .method(method)
            .uri(format!("/api/v1/admin/users/{ID}/{leaf}"))
            .header("x-api-key", issued[index]["key"].as_str().unwrap())
            .header("idempotency-key", "shared")
            .header("content-type", "application/json")
            .body(Body::from(r#"{"balance":1,"operation":"add"}"#))
            .unwrap();
        app.clone().oneshot(req)
    };
    assert_eq!(call(0, "POST", "balance").await.unwrap().status(), 403);
    assert_eq!(
        call(1, "GET", "balance-history").await.unwrap().status(),
        403
    );
    for (i, replay) in [(1, false), (1, true), (2, false)] {
        let res = call(i, "POST", "balance").await.unwrap();
        assert_eq!(res.status(), 200);
        assert_eq!(res.headers().contains_key("x-idempotency-replayed"), replay);
        let body: Value =
            serde_json::from_slice(&to_bytes(res.into_body(), 65536).await.unwrap()).unwrap();
        assert_eq!(body["data"], json!({"id":ID}));
    }
    let key_id = issued[1]["item"]["id"].as_str().unwrap();
    sqlx::query("UPDATE scoped_admin_api_keys SET policy=? WHERE id=?")
        .bind(
            json!({"global_permissions":["users.balance.read","users.balance.write"]}).to_string(),
        )
        .bind(key_id)
        .execute(&db)
        .await
        .unwrap();
    let res = call(1, "POST", "balance").await.unwrap();
    assert_eq!(res.status(), 200);
    assert!(!res.headers().contains_key("x-idempotency-replayed"));
    let path = format!("admin/users/{ID}/balance-history?page_size=1");
    let res = call(0, "GET", "balance-history?page_size=1").await.unwrap();
    assert_eq!(res.status(), 200);
    let body: Value =
        serde_json::from_slice(&to_bytes(res.into_body(), 65536).await.unwrap()).unwrap();
    assert_eq!(body, api(&app, "GET", &path, None, jwt).await.1);
    assert_eq!(body["data"]["total"], 3);
    assert_eq!(body["data"]["items"].as_array().unwrap().len(), 1);
    assert_eq!(
        api(&app, "DELETE", &format!("{keys}/{key_id}"), None, jwt)
            .await
            .0,
        200
    );
    assert_eq!(call(1, "POST", "balance").await.unwrap().status(), 401);
}

#[tokio::test]
async fn tier_reward_uses_highest_eligible_rounded_principal_and_fails_closed_on_unready_policy() {
    let (_dir, app, db) = fixture().await;
    native(&db).await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str().unwrap();
    sqlx::query("UPDATE wallet_recharge_policy SET tiers=?")
        .bind(
            r#"[{"threshold_cny":10,"bonus_percent":12.34},{"threshold_cny":0,"bonus_percent":1}]"#,
        )
        .execute(&db)
        .await
        .unwrap();
    let cfg = api(&app, "GET", "admin/payment/config", None, Some(jwt)).await;
    assert_eq!(cfg.0, 200);
    assert_eq!(cfg.1["data"]["recharge_bonus_tiers"][0]["threshold_cny"], 0);
    let credit = json!({"operation":"add","balance":9.99500001});
    let (status, _, v) = post(&app, ID, jwt, "tier", &credit).await;
    assert_eq!(status, 200, "{v}");
    assert_eq!(v["data"]["recharge_balance"].to_string(), "9.99500001");
    assert_eq!(v["data"]["bonus_balance"].to_string(), "1.23400000");
    let receipts = async || {
        sqlx::query_as::<_,(i64,i64,i64,String)>("SELECT (SELECT count(*) FROM admin_wallet_events),(SELECT count(*) FROM wallet_bonus_grants),(SELECT count(*) FROM admin_wallet_receipts),value FROM admin_balance_adjustments").fetch_one(&db).await.unwrap()
    };
    assert_eq!(receipts().await, (2, 1, 1, "11.22900001".into()));
    let settings = "admin/settings";
    let set = |body| api(&app, "PUT", settings, Some(body), Some(jwt));
    let saved =
        set(json!({"affiliate_rebate_rate":20, "affiliate_admin_recharge_enabled":false})).await;
    assert_eq!(saved.0, 200);
    assert!(
        saved.1["data"]
            .get("affiliate_admin_recharge_enabled")
            .is_none()
    );
    sqlx::query("UPDATE wallet_recharge_policy SET admin_rebate_enabled=0,affiliate_enabled=0")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO affiliate_reward_settings(name,value) VALUES('affiliate_rebate_duration_days','1')")
        .execute(&db).await.unwrap();
    sqlx::query("INSERT INTO user_affiliates(user_id,aff_code,inviter_id,created_us,updated_us) VALUES(?,'TESTUSER','a',0,0)")
        .bind(ID).execute(&db).await.unwrap();
    sqlx::query("CREATE TRIGGER fail_rebate BEFORE INSERT ON user_affiliate_ledger BEGIN SELECT RAISE(ABORT,'fixture'); END")
        .execute(&db).await.unwrap();
    assert!(post(&app, ID, jwt, "rebate", &credit).await.0 >= 500);
    assert_eq!(receipts().await, (2, 1, 1, "11.22900001".into()));
    sqlx::query("DROP TRIGGER fail_rebate")
        .execute(&db)
        .await
        .unwrap();
    let (first, second) = tokio::join!(
        post(&app, ID, jwt, "rebate", &credit),
        post(&app, ID, jwt, "rebate", &credit)
    );
    assert_eq!((first.0, second.0), (200, 200));
    assert_ne!(first.1, second.1);
    let accruals: Vec<(String, String, String, Option<String>, i64)> = sqlx::query_as(
        "SELECT user_id,source_user_id,amount,source_order_id,frozen_until_us-created_us FROM user_affiliate_ledger WHERE action='accrue'")
        .fetch_all(&db).await.unwrap();
    assert_eq!(
        accruals,
        [(
            "a".into(),
            ID.into(),
            "1.99900000".into(),
            None,
            168 * 3_600_000_000
        )]
    );
    assert_eq!(post(&app, ID, jwt, "tier", &credit).await, (200, true, v));
    sqlx::query("UPDATE installation SET native_dispatch=0")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        post(
            &app,
            ID,
            jwt,
            "legacy",
            &json!({"operation":"subtract","balance":1})
        )
        .await
        .0,
        503
    );
    assert_eq!(
        api(&app, "GET", "admin/payment/config", None, Some(jwt))
            .await
            .0,
        503
    );
    assert_eq!(receipts().await, (4, 2, 2, "11.22900001".into()));
}

#[tokio::test]
async fn reset_preserves_frozen_grants_and_nonzero_reversal_without_recharging() {
    let (_dir, app, db) = fixture().await;
    native(&db).await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str().unwrap();
    sqlx::query("UPDATE wallet_balances SET frozen_bonus_balance='2.00000000',bonus_balance='3.00000000' WHERE user_id=?").bind(ID).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO wallet_bonus_grants(id,user_id,original_amount,remaining_amount,frozen_amount,reversed_amount,source_type,status,created_at_us,updated_at_us) VALUES('held',?,'6.00000000','3.00000000','2.00000000','1.00000000','fixture','active',0,0)").bind(ID).execute(&db).await.unwrap();
    let res = post(
        &app,
        ID,
        jwt,
        "set",
        &json!({"balance":3,"operation":"set"}),
    )
    .await;
    assert_eq!(res.0, 200);
    let pair: (String, String, String) = sqlx::query_as(
        "SELECT remaining_amount,reversed_amount,status FROM wallet_bonus_grants WHERE id='held'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(
        pair,
        (
            "0.00000000".into(),
            "4.00000000".into(),
            "held_adjusted".into()
        )
    );
    assert_eq!(
        res.2["data"]["frozen_bonus_balance"].to_string(),
        "2.00000000"
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM admin_balance_adjustments")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT amount FROM admin_wallet_events")
            .fetch_one(&db)
            .await
            .unwrap(),
        "0.00000000"
    );
}
async fn native(db: &sqlx::SqlitePool) {
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO users(id,email,role,password_hash) VALUES(?,'adjust@example.test','user','unused')").bind(ID).execute(db).await.unwrap();
}

#[tokio::test]
async fn native_wallet_all_operations_and_history_after_concurrent_retry() {
    let (_dir, app, db) = fixture().await;
    native(&db).await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str().unwrap();
    let bonus = json!({"operation":"add","balance_type":"bonus","balance":2.00000001,"bonus_validity_days":90,"notes":"  fixture  "});
    let (a, b) = tokio::join!(
        post(&app, ID, jwt, "bonus", &bonus),
        post(&app, ID, jwt, "bonus", &bonus)
    );
    assert_eq!((a.0, b.0), (200, 200), "{a:?} {b:?}");
    assert_ne!(a.1, b.1);
    assert_eq!(a.2, b.2);
    assert_eq!(a.2["data"]["bonus_balance"].to_string(), "2.00000001");
    let credit = json!({"operation":"add","balance_type":"recharge","balance":3});
    assert_eq!(
        post(&app, ID, jwt, "bonus", &credit).await.2["reason"],
        "IDEMPOTENCY_KEY_CONFLICT"
    );
    assert_eq!(post(&app, ID, jwt, "credit", &credit).await.0, 200);
    let debit = json!({"operation":"subtract","balance":4});
    let row = post(&app, ID, jwt, "debit", &debit).await.2;
    assert_eq!(row["data"]["recharge_balance"].to_string(), "1.00000001");
    assert_eq!(row["data"]["bonus_balance"].to_string(), "0.00000000");
    assert_eq!(
        post(&app, ID, jwt, "insufficient", &debit).await.2["reason"],
        "INSUFFICIENT_BALANCE"
    );
    let reset = json!({"operation":"set","balance_type":"bonus","balance":7});
    let row = post(&app, ID, jwt, "reset", &reset).await.2;
    assert_eq!(row["data"]["recharge_balance"].to_string(), "0.00000000");
    assert_eq!(row["data"]["bonus_balance"].to_string(), "7.00000000");
    assert_eq!(row["data"]["total_recharged"].to_string(), "0.00000000");
    let (s, h) = api(
        &app,
        "GET",
        &format!("admin/users/{ID}/balance-history"),
        None,
        Some(jwt),
    )
    .await;
    assert_eq!(s, 200);
    assert_eq!(h["data"]["total"], 4);
    let rows = h["data"]["items"].as_array().unwrap();
    assert_eq!(rows[0]["type"], "adjust");
    assert_eq!(rows[3]["notes"], "fixture");
    let (s, p) = api(
        &app,
        "GET",
        &format!("admin/users/point-changes?user_id={ID}"),
        None,
        Some(jwt),
    )
    .await;
    assert_eq!(s, 200);
    assert_eq!(p["data"]["total"], 6);
    for item in p["data"]["items"].as_array().unwrap() {
        assert_eq!(item["source_type"], "admin_adjustment");
        assert!(item["balance_after"].is_number());
    }
    let n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM wallet_bonus_grants WHERE expires_at_us IS NOT NULL",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(n, 0);
    assert_eq!(post(&app, ID, jwt, "bonus", &bonus).await, (200, true, a.2));
}

#[tokio::test]
async fn wallet_write_authorization_validation_and_atomic_failure() {
    let (_dir, app, db) = fixture().await;
    native(&db).await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let jwt = admin["access_token"].as_str().unwrap();
    let body = json!({"operation":"add","balance_type":"bonus","balance":1});
    assert_eq!(
        post(&app, ID, user["access_token"].as_str().unwrap(), "k", &body)
            .await
            .0,
        403
    );
    for b in [
        json!({"operation":"set","balance":0}),
        json!({"operation":"add","balance":1,"bonus_validity_days":3651}),
        json!({"operation":"add","balance":"1"}),
    ] {
        assert_eq!(post(&app, ID, jwt, "k", &b).await.0, 400);
    }
    sqlx::query("CREATE TRIGGER break_write BEFORE INSERT ON admin_wallet_receipts BEGIN SELECT RAISE(ABORT,'test'); END").execute(&db).await.unwrap();
    assert!(post(&app, ID, jwt, "k", &body).await.0 >= 500);
    let n:(String,i64,i64)=sqlx::query_as("SELECT bonus_balance,(SELECT count(*) FROM wallet_bonus_grants),(SELECT count(*) FROM admin_wallet_events) FROM wallet_balances WHERE user_id=?").bind(ID).fetch_one(&db).await.unwrap();
    assert_eq!(n, ("0.00000000".into(), 0, 0));
    sqlx::query("DROP TRIGGER break_write")
        .execute(&db)
        .await
        .unwrap();
    let mut ddl = db.acquire().await.unwrap();
    for table in [
        "wallet_bonus_grants",
        "admin_wallet_events",
        "admin_balance_adjustments",
        "admin_wallet_receipts",
    ] {
        sqlx::raw_sql(&format!(
            "CREATE TRIGGER skip_{table} BEFORE INSERT ON {table} BEGIN SELECT RAISE(IGNORE); END"
        ))
        .execute(&mut *ddl)
        .await
        .unwrap();
        assert_eq!(post(&app, ID, jwt, "k", &body).await.0, 500, "{table}");
        let n:(String,i64,i64,i64,i64)=sqlx::query_as("SELECT bonus_balance,(SELECT count(*) FROM wallet_bonus_grants),(SELECT count(*) FROM admin_wallet_events),(SELECT count(*) FROM admin_balance_adjustments),(SELECT count(*) FROM admin_wallet_receipts) FROM wallet_balances WHERE user_id=?").bind(ID).fetch_one(&db).await.unwrap();
        assert_eq!(n, ("0.00000000".into(), 0, 0, 0, 0));
        sqlx::raw_sql(&format!("DROP TRIGGER skip_{table}"))
            .execute(&mut *ddl)
            .await
            .unwrap();
    }
    assert_eq!(post(&app, ID, jwt, "k", &body).await.0, 200);
    sqlx::query("UPDATE users SET deleted_at=CURRENT_TIMESTAMP WHERE id=?")
        .bind(ID)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(post(&app, ID, jwt, "another", &body).await.0, 404);
}

#[tokio::test]
async fn affiliate_admin_principal_uses_custom_rate_and_shares_cap_across_concurrent_credits() {
    let (_dir, app, db) = fixture().await;
    native(&db).await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str().unwrap();
    let settings = json!({"affiliate_rebate_rate":10,"affiliate_rebate_per_invitee_cap":1.60});
    assert_eq!(
        api(&app, "PUT", "admin/settings", Some(settings), Some(jwt))
            .await
            .0,
        200
    );
    sqlx::query("INSERT INTO user_affiliates(user_id,aff_code,aff_rebate_rate_percent,created_us,updated_us)
        VALUES ('a','TESTREF','12.5',1,1) ON CONFLICT(user_id) DO UPDATE SET aff_rebate_rate_percent='12.5'").execute(&db).await.unwrap();
    sqlx::query(
        "INSERT INTO user_affiliates(user_id,aff_code,inviter_id,created_us,updated_us)
        VALUES (?,'TESTMEMBER','a',1,1)",
    )
    .bind(ID)
    .execute(&db)
    .await
    .unwrap();
    for (key, body) in [
        (
            "gift",
            json!({"operation":"add","balance_type":"bonus","balance":10}),
        ),
        (
            "adjust",
            json!({"operation":"set","balance_type":"recharge","balance":10}),
        ),
        ("debit", json!({"operation":"subtract","balance":1})),
    ] {
        assert_eq!(post(&app, ID, jwt, key, &body).await.0, 200);
    }
    let ledger = async || {
        sqlx::query_scalar::<_,String>(
        "SELECT amount FROM user_affiliate_ledger WHERE action='accrue' AND source_user_id=? ORDER BY amount"
    ).bind(ID).fetch_all(&db).await.unwrap()
    };
    assert!(ledger().await.is_empty());
    let body = json!({"operation":"add","balance_type":"recharge","balance":10});
    // A saved override alone cannot create an unclaimable credit on an inactive site.
    for rate in [0, 10] {
        let (status, _) = api(
            &app,
            "PUT",
            "admin/settings",
            Some(json!({"affiliate_rebate_rate":rate})),
            Some(jwt),
        )
        .await;
        assert_eq!(status, 200);
        if rate == 0 {
            assert_eq!(post(&app, ID, jwt, "inactive", &body).await.0, 200);
            assert!(ledger().await.is_empty());
        }
    }
    let (a, b) = tokio::join!(
        post(&app, ID, jwt, "first-payment", &body),
        post(&app, ID, jwt, "second-payment", &body)
    );
    assert_eq!((a.0, b.0), (200, 200));
    assert_eq!(ledger().await, ["0.35000000", "1.25000000"]);
    assert_eq!(post(&app, ID, jwt, "capped", &body).await.0, 200);
    assert_eq!(ledger().await.len(), 2);
    for query in [
        "sort_by=pay_amount",
        "search=00000000-0000-7000-8000-000000000055",
        "search=admin_recharge&sort_by=order_amount",
        "search=%E7%AE%A1%E7%90%86%E5%91%98%E5%85%85%E5%80%BC&sort_by=payment_type",
    ] {
        let path = format!("admin/affiliates/rebates?{query}");
        let (status, page) = api(&app, "GET", &path, None, Some(jwt)).await;
        assert_eq!(status, 200);
        assert_eq!(page["data"]["total"], 2);
        for entry in page["data"]["items"].as_array().unwrap() {
            assert!(entry["order_id"].is_null() && entry["pay_amount"].is_null());
            assert_eq!(entry["payment_type"], "admin_recharge");
            assert_eq!(entry["order_amount"].as_f64(), Some(10.0));
            let id = entry["admin_event_id"].as_str().unwrap();
            let event: String =
                sqlx::query_scalar("SELECT recharge_amount FROM admin_wallet_events WHERE id=?")
                    .bind(id)
                    .fetch_one(&db)
                    .await
                    .unwrap();
            assert_eq!(event, "10.00000000");
        }
    }
    let (status, detail) = api(&app, "GET", "user/aff", None, Some(jwt)).await;
    assert_eq!(status, 200);
    assert_eq!(detail["data"]["aff_frozen_quota"].as_f64(), Some(1.6));
    assert_eq!(detail["data"]["aff_quota"].as_f64(), Some(0.0));
    assert_eq!(
        api(&app, "POST", "user/aff/transfer", None, Some(jwt))
            .await
            .0,
        400
    );
    sqlx::query("UPDATE user_affiliate_ledger SET frozen_until_us=1 WHERE user_id='a'")
        .execute(&db)
        .await
        .unwrap();
    let (status, moved) = api(&app, "POST", "user/aff/transfer", None, Some(jwt)).await;
    assert_eq!(status, 200);
    assert_eq!(moved["data"]["transferred_quota"].as_f64(), Some(1.6));
    let permanent: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM wallet_bonus_grants
        WHERE source_type='affiliate_transfer' AND expires_at_us IS NULL AND user_id='a'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(permanent, 1);
}
