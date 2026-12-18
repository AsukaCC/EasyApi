use super::*;

#[tokio::test]
async fn dashboard_defaults_and_global_payment_reader() {
    let (_dir, app, db) = fixture().await;
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let member = login(&app, "b").await;
    let path = "admin/payment/dashboard";
    assert_eq!(
        api(&app, "GET", path, None, member["access_token"].as_str())
            .await
            .0,
        403
    );
    let (status, empty) = api(&app, "GET", path, None, jwt).await;
    assert_eq!(status, 200);
    let data = &empty["data"];
    assert_eq!(data["daily_series"].as_array().unwrap().len(), 30);
    for key in ["today_amount", "total_amount", "avg_amount", "top_users"] {
        assert_eq!(data[key], json!({}));
    }
    assert_eq!(data["payment_methods"], json!([]));
    for query in ["days=-1", "days=x", "days=0"] {
        let (_, other) = api(&app, "GET", &format!("{path}?{query}"), None, jwt).await;
        assert_eq!(other, empty);
    }
    let id = "00000000-0000-7000-8000-000000000009";
    for permission in [
        "payment.read",
        "payment.plans.read",
        "payment.cancel",
        "payment.fulfill",
        "payment.refund",
        "full",
    ] {
        let full = permission == "full";
        let policy = if full {
            json!({"full_access":true})
        } else {
            json!({"global_permissions":[permission]})
        };
        let input = json!({"name":format!("fixture {permission}"),"enabled":true,"policy":policy,"confirm_full_access":full});
        let (status, created) = api(
            &app,
            "POST",
            "admin/settings/admin-api-keys",
            Some(input),
            jwt,
        )
        .await;
        assert_eq!(status, 200);
        for (method, endpoint, required, expected) in [
            ("GET", path.to_owned(), "payment.read", 200),
            ("GET", "admin/payment/orders".into(), "payment.read", 200),
            (
                "GET",
                format!("admin/payment/orders/{id}"),
                "payment.read",
                404,
            ),
            (
                "POST",
                format!("admin/payment/orders/{id}/cancel"),
                "payment.cancel",
                404,
            ),
            (
                "POST",
                format!("admin/payment/orders/{id}/retry"),
                "payment.fulfill",
                404,
            ),
            (
                "POST",
                format!("admin/payment/orders/{id}/refund/query"),
                "payment.refund",
                404,
            ),
            ("DELETE", format!("admin/payment/orders/{id}"), "full", 404),
        ] {
            let allowed = full || required == permission;
            let req = Request::builder()
                .method(method)
                .uri(format!("/api/v1/{endpoint}"))
                .header("x-api-key", created["data"]["key"].as_str().unwrap())
                .body(Body::empty())
                .unwrap();
            let res = app.clone().oneshot(req).await.unwrap();
            assert_eq!(res.status().as_u16(), if allowed { expected } else { 403 });
        }
    }
}

#[cfg(feature = "legacy-postgres")]
#[tokio::test]
async fn recharge_dashboard_includes_archived_revenue_and_separates_currencies() {
    let (dir, app, db) = fixture().await;
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
    let owner = uuid::Uuid::now_v7().to_string();
    let mut tx = db.begin().await.unwrap();
    for (kind, status, paid, amt, refund, currency, method, archived) in [
        (
            "balance",
            "COMPLETED",
            Some(0),
            json!(10.005),
            json!(0),
            "CNY",
            "wxpay",
            false,
        ),
        (
            "balance",
            "PARTIALLY_REFUNDED",
            Some(1),
            json!(10),
            json!(2.505),
            "CNY",
            "alipay",
            true,
        ),
        (
            "balance",
            "REFUNDED",
            Some(1),
            json!(8),
            json!(9),
            "USD",
            "stripe",
            false,
        ),
        (
            "balance",
            "REFUND_PENDING",
            Some(1),
            json!(3.50),
            json!(0.25),
            "USD",
            "stripe",
            false,
        ),
        (
            "balance",
            "PENDING",
            None,
            json!(90),
            json!(0),
            "CNY",
            "wxpay",
            false,
        ),
        (
            "subscription",
            "PENDING",
            None,
            json!(10),
            json!(0),
            "CNY",
            "wxpay",
            false,
        ),
        (
            "subscription",
            "PAID",
            Some(0),
            json!(999),
            json!(0),
            "CNY",
            "wxpay",
            false,
        ),
        (
            "balance",
            "COMPLETED",
            Some(40),
            json!(80),
            json!(0),
            "CNY",
            "wxpay",
            false,
        ),
    ] {
        let doc = json!({"id":uuid::Uuid::now_v7(),"user_id":owner,"user_email":"payment@example.test",
            "paid_at":paid.map(|d|now-chrono::Duration::days(d)),"order_type":kind,"status":status,"pay_amount":amt,
            "refunded_gateway_amount":refund,"payment_type":method,"currency":currency});
        store
            .import_payment_history_record(&mut tx, "order", &doc, 1, archived.then_some(3))
            .await
            .unwrap();
    }
    // Equivalent to an upgrade that has not yet decoded the previous envelopes.
    sqlx::query("UPDATE payment_report_dates SET ready=0,paid_us=NULL")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    for _ in 0..2 {
        let (status, body) = api(&app, "GET", "admin/payment/dashboard?days=7", None, jwt).await;
        assert_eq!(status, 200);
        let d = &body["data"];
        assert_eq!(d["total_count"], 4);
        assert_eq!(d["pending_orders"], 1);
        assert_eq!(d["total_amount"], json!({"CNY":17.5,"USD":3.25}));
        assert_eq!(d["avg_amount"], json!({"CNY":8.75,"USD":1.63}));
        assert_eq!(
            d["payment_methods"],
            json!([
                {"type":"alipay","amount":{"CNY":7.49},"count":1},
                {"type":"stripe","amount":{"USD":3.25},"count":2},
                {"type":"wxpay","amount":{"CNY":10.01},"count":1}
            ])
        );
        assert_eq!(d["top_users"]["CNY"][0]["user_id"], owner);
        assert_eq!(d["top_users"]["USD"][0]["amount"], json!(3.25));
        let series = d["daily_series"].as_array().unwrap();
        assert_eq!(series.len(), 7);
        assert_eq!(
            series
                .iter()
                .map(|r| r["count"].as_i64().unwrap())
                .sum::<i64>(),
            4
        );
    }
    let indexed: (i64, i64) =
        sqlx::query_as("SELECT count(*),count(paid_us) FROM payment_report_dates WHERE ready=1")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(indexed, (6, 5));
}
