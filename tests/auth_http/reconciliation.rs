use super::{api, fixture, login};

const PATH: &str = "admin/usage/reconciliation";

#[tokio::test]
async fn reconciliation_reports_receipt_evidence_and_paginates_equal_timestamps() {
    let (_dir, app, db) = fixture().await;
    let login = login(&app, "a").await;
    let token = login["access_token"].as_str();
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1);
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('acc','fixture','anthropic','apikey');
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at) VALUES('k','b','fixture','{}','then','then','then');")
        .execute(&db).await.unwrap();
    let id = |n| uuid::Uuid::from_u128(n).to_string();
    for (i, (state, cost)) in [
        ("sending", None),
        ("metered", Some("0.00000002")),
        ("settled", Some("0.00000000")),
        ("settled", Some("0.00000002")),
    ]
    .into_iter()
    .enumerate()
    {
        let measured = cost.map(|_| 8_i64);
        sqlx::query("INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,measured_us,input_tokens,output_tokens,base_cost,actual_cost) VALUES(?,'b','k','acc',randomblob(32),zeroblob(32),1,'fixture',1,1,0,0,'UTC','0.00000003',7,?,?,?,?,?,?)")
            .bind(id(i as u128)).bind(state).bind(measured).bind(measured).bind(measured).bind(cost).bind(cost).execute(&db).await.unwrap();
    }
    let query = async |suffix: String| {
        let (status, v) = api(&app, "GET", &format!("{PATH}?{suffix}"), None, token).await;
        assert_eq!(status, 200);
        v["data"].clone()
    };
    let lookup = async |n| query(format!("request_id={}", id(n))).await["items"][0].clone();
    let p = query("limit=1".into()).await;
    assert_eq!(p["items"][0]["assessment"], "awaiting_settlement");
    let p = query(format!(
        "limit=1&before={}",
        p["next_cursor"].as_str().unwrap()
    ))
    .await;
    assert_eq!(p["items"][0]["assessment"], "unconfirmed");
    assert!(p["next_cursor"].is_null() && p["items"][0]["wallet_debit"].is_null());
    let row = lookup(1).await;
    for k in [
        "payload_tag",
        "request_tag",
        "fingerprint",
        "messages",
        "credentials",
        "balance",
    ] {
        assert!(row.get(k).is_none());
    }
    assert_eq!(lookup(2).await["assessment"], "mismatch");
    sqlx::query("INSERT INTO usage_cost_events SELECT id,user_id,measured_us,actual_cost FROM message_calls WHERE state='settled'").execute(&db).await.unwrap();
    assert_eq!(lookup(2).await["assessment"], "matched");
    assert_eq!(lookup(3).await["assessment"], "mismatch");
    sqlx::query("INSERT INTO wallet_usage_debits SELECT key_id,request_tag,user_id,zeroblob(32),'-0.00000002','0.00000000','-0.00000002','1.00000000','0.99999998','0.00000000','0.00000000',8,? FROM message_calls WHERE id=?").bind(uuid::Uuid::now_v7().to_string()).bind(id(3)).execute(&db).await.unwrap();
    assert_eq!(lookup(3).await["assessment"], "matched");
    for sql in [
        "UPDATE wallet_usage_debits SET amount='-0.00000003'",
        "UPDATE wallet_usage_debits SET amount='-0.00000002',user_id='a'",
        "UPDATE wallet_usage_debits SET user_id='b'; UPDATE usage_cost_events SET at_us=9",
    ] {
        sqlx::raw_sql(sql).execute(&db).await.unwrap();
        assert_eq!(lookup(3).await["assessment"], "mismatch");
    }
    sqlx::query("INSERT INTO usage_cost_events VALUES(?,'b',7,'0.00000001')")
        .bind(id(0))
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(lookup(0).await["assessment"], "mismatch");
    assert_eq!(lookup(1).await["assessment"], "awaiting_settlement");
    assert!(lookup(99).await.is_null());
}

#[tokio::test]
async fn reconciliation_is_admin_only_and_not_a_legacy_history_report() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let b = login(&app, "b").await;
    let admin = a["access_token"].as_str();
    assert_eq!(api(&app, "GET", PATH, None, None).await.0, 401);
    assert_eq!(
        api(&app, "GET", PATH, None, b["access_token"].as_str())
            .await
            .0,
        403
    );
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,0)")
        .execute(&db)
        .await
        .unwrap();
    let (s, v) = api(&app, "GET", PATH, None, admin).await;
    assert_eq!(s, 503);
    assert_eq!(v["reason"], "NATIVE_RECEIPTS_UNAVAILABLE");
    sqlx::query("UPDATE installation SET native_dispatch=1")
        .execute(&db)
        .await
        .unwrap();
    for bad in [
        "state=x",
        "limit=1000",
        "before=oops",
        "request_id=oops",
        "user_id=b",
        "state=pending&state=settled",
    ] {
        assert_eq!(
            api(&app, "GET", &format!("{PATH}?{bad}"), None, admin)
                .await
                .0,
            400,
            "{bad}"
        );
    }
    let (s, v) = api(&app, "GET", PATH, None, admin).await;
    assert_eq!(s, 200);
    assert_eq!(v["data"]["items"], serde_json::json!([]));
    assert_eq!(api(&app, "POST", PATH, None, admin).await.0, 405);
    sqlx::query("UPDATE users SET role='user' WHERE id='a'")
        .execute(&db)
        .await
        .unwrap();
    assert_ne!(api(&app, "GET", PATH, None, admin).await.0, 200);
}
