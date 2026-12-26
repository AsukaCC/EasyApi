use super::*;

#[tokio::test]
async fn personal_history_pages_only_redemptions_without_changing_the_legacy_array() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let token = member["access_token"].as_str();
    let path = "redeem/history?page=1&page_size=10&user_id=a";
    assert_eq!(api(&app, "GET", path, None, None).await.0, 401);
    let empty = api(&app, "GET", path, None, token).await.1;
    assert_eq!(
        empty["data"],
        json!({"items":[],"total":0,"page":1,"page_size":10,"pages":1})
    );
    // Equal times straddle page boundaries. The newest entries are adjustments.
    let mut expected = Vec::new();
    for i in 0..34 {
        let kind = match i {
            30..=33 | 12 => "admin_balance",
            25 => "admin_concurrency",
            3 => "invitation",
            1 => "subscription",
            8 => "concurrency",
            _ => "balance",
        };
        let id = format!("voucher-{i:02}");
        let owner = if i == 20 { "a" } else { "b" };
        sqlx::query(
            "INSERT INTO redeem_codes(id,code,type,status,value,created_us,used_by,used_us,notes)
             VALUES(?1,?1,?2,'used','1',10,?3,?4,'internal')",
        )
        .bind(&id)
        .bind(kind)
        .bind(owner)
        .bind(i / 3 + 10)
        .execute(&db)
        .await
        .unwrap();
        if owner == "b" && matches!(kind, "balance" | "concurrency" | "subscription") {
            expected.push(id);
        }
    }
    expected.reverse();
    assert_eq!(expected.len(), 26);
    let legacy = api(&app, "GET", "redeem/history", None, token).await.1;
    let recent = legacy["data"].as_array().unwrap();
    assert_eq!(recent.len(), 25);
    assert_eq!(recent[0]["type"], "admin_balance");
    assert_eq!(recent[0]["notes"], "internal");

    let mut ids = Vec::new();
    for page in 1..=3 {
        let url = format!("redeem/history?page={page}&page_size=10&user_id=a");
        let (status, result) = api(&app, "GET", &url, None, token).await;
        assert_eq!(status, 200);
        let data = &result["data"];
        assert_eq!(data["page"], page);
        assert_eq!(data["page_size"], 10);
        assert_eq!(data["total"], 26);
        assert_eq!(data["pages"], 3);
        let rows = data["items"].as_array().unwrap();
        assert_eq!(rows.len(), if page == 3 { 6 } else { 10 });
        for row in rows {
            assert_eq!(row["used_by"], "b");
            assert!(row.get("notes").is_none() && row.get("user").is_none());
            ids.push(row["id"].as_str().unwrap().to_string());
        }
    }
    assert_eq!(ids, expected);

    let last = api(
        &app,
        "GET",
        "redeem/history?page=999&page_size=10",
        None,
        token,
    )
    .await
    .1;
    assert_eq!(last["data"]["page"], 3);
    let capped = api(&app, "GET", "redeem/history?page_size=500", None, token)
        .await
        .1;
    assert_eq!(capped["data"]["page_size"], 100);
    let own = api(&app, "GET", path, None, admin["access_token"].as_str())
        .await
        .1;
    assert_eq!(own["data"]["total"], 1);
    assert_eq!(own["data"]["items"][0]["id"], "voucher-20");
}

#[tokio::test]
async fn redeem_records_share_types_and_timestamps_with_the_wallet_and_panel() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let bearer = admin["access_token"].as_str();
    let base = "admin/redeem-codes";
    for endpoint in [
        base,
        "admin/redeem-codes/stats",
        "admin/redeem-codes/export",
    ] {
        assert_eq!(
            api(&app, "GET", endpoint, None, member["access_token"].as_str())
                .await
                .0,
            403
        );
    }
    sqlx::query("INSERT INTO groups(id,name) VALUES('group','Panel group')")
        .execute(&db)
        .await
        .unwrap();
    let key = uuid::Uuid::now_v7().to_string();
    let mut rows = Vec::new();
    for (kind, status, value, expires) in [
        ("balance", "used", "0.12345678", Some(1_i64)),
        ("balance", "used", "-1", None),
        ("concurrency", "used", "25", None),
        ("api-custom", "unused", "10", None),
        ("subscription", "unused", "1", Some(1)),
        ("trial", "expired", "2", None),
    ] {
        let id = uuid::Uuid::now_v7().to_string();
        let used = if status == "used" { Some("b") } else { None };
        sqlx::query("INSERT INTO redeem_codes(id,code,type,status,value,expires_us,created_us,used_by,used_us,group_id,notes) VALUES(?,?,?,?,?,?,123450,?,?,?,?)")
            .bind(&id).bind(format!("api-{id}")).bind(kind).bind(status).bind(value).bind(expires)
            .bind(used).bind(used.map(|_|123450)).bind("group").bind("fixture note").execute(&db).await.unwrap();
        rows.push(id);
    }
    sqlx::query("INSERT INTO admin_balance_adjustments(id,source_id,code,user_id,value,notes,created_at_us) VALUES(?,'api-id','fixture-adjustment','b','9.10','local',1000)").bind(&key).execute(&db).await.unwrap();
    let (_, history) = api(
        &app,
        "GET",
        "redeem/history",
        None,
        member["access_token"].as_str(),
    )
    .await;
    let history = history["data"].as_array().unwrap();
    assert_eq!(history.len(), 4);
    assert!(
        history
            .iter()
            .all(|item| item["used_by"] == "b" && item.get("user").is_none())
    );
    assert_eq!(
        history.iter().find(|item| item["id"] == key).unwrap()["notes"],
        "local"
    );
    assert!(
        history
            .iter()
            .filter(|item| item["id"] != key)
            .all(|item| item.get("notes").is_none() && item["group"]["name"] == "Panel group")
    );
    assert_eq!(
        api(&app, "GET", "redeem/history", None, bearer).await.1["data"],
        json!([])
    );
    let dto = |id: &str| format!("{base}/{id}");
    let (status, stats) = api(&app, "GET", &format!("{base}/stats"), None, bearer).await;
    assert_eq!(status, 200);
    let stats = &stats["data"];
    assert_eq!(stats["total_codes"], 7);
    assert_eq!(stats["active_codes"], 1);
    assert_eq!(stats["used_codes"], 4);
    assert_eq!(stats["expired_codes"], 2);
    assert_eq!(stats["by_type"]["admin_balance"], 1);
    assert_eq!(stats["by_type"]["api-custom"], 1);
    assert_eq!(stats["by_type"]["invitation"], 0);
    assert_eq!(stats["total_value_distributed"], json!(0.12345678));
    let (_, page) = api(
        &app,
        "GET",
        &format!("{base}?type=balance&search=B%40EXAMPLE&sort_by=value&sort_order=asc"),
        None,
        bearer,
    )
    .await;
    assert_eq!(page["data"]["total"], 2);
    let first = &page["data"]["items"][0];
    assert_eq!(first["id"], rows[1]);
    assert_eq!(first["user"]["email"], "b@example.test");
    assert_eq!(first["group"]["name"], "Panel group");
    assert_eq!(first["created_at"], "1970-01-01T00:00:00.12345Z");
    assert!(first.get("expires_at").is_none());
    let (_, v) = api(&app, "GET", &dto(&rows[4]), None, bearer).await;
    assert_eq!(v["data"]["status"], "expired");
    assert!(v["data"].get("group").is_none());
    let (_, saved) = api(&app, "GET", &dto(&key), None, bearer).await;
    assert_eq!(saved["data"]["type"], "admin_balance");
    assert_eq!(saved["data"]["validity_days"], 0);
    let req = axum::http::Request::get(format!("/api/v1/{base}/export?type=subscription"))
        .header("authorization", format!("Bearer {}", bearer.unwrap()))
        .body(axum::body::Body::empty())
        .unwrap();
    let response = app.clone().oneshot(req).await.unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(response.headers()["content-type"], "text/csv");
    let bytes = axum::body::to_bytes(response.into_body(), 4096)
        .await
        .unwrap();
    let csv = std::str::from_utf8(&bytes).unwrap();
    assert_eq!(csv.lines().count(), 2);
    assert!(csv.contains(",subscription,1.00,unused,"));
    let edits = format!("{base}/batch-update");
    let keys = vec![rows[0].clone(), rows[4].clone()];
    for (fields, code) in [
        (json!({"value":0}), 400),
        (json!({"type":"balance"}), 400),
        (json!({"status":"disabled","notes":"unwritten"}), 409),
    ] {
        assert_eq!(
            api(
                &app,
                "POST",
                &edits,
                Some(json!({"ids":keys,"fields":fields})),
                bearer
            )
            .await
            .0,
            code
        );
    }
    assert_eq!(
        api(&app, "GET", &dto(&rows[0]), None, bearer).await.1["data"]["notes"],
        "fixture note"
    );
    assert_eq!(
        api(
            &app,
            "POST",
            &edits,
            Some(json!({"ids":keys,"fields":{"notes":"reviewed"}})),
            bearer
        )
        .await
        .1["data"]["updated"],
        2
    );
    assert_eq!(
        api(
            &app,
            "POST",
            &edits,
            Some(json!({"ids":[rows[4],rows[4]],"fields":{"group_id":null,"expires_at":null}})),
            bearer
        )
        .await
        .1["data"]["updated"],
        1
    );
    let cleared = api(&app, "GET", &dto(&rows[4]), None, bearer).await.1;
    assert_eq!(cleared["data"]["status"], "unused");
    assert!(cleared["data"]["group_id"].is_null() && cleared["data"].get("expires_at").is_none());
    let (status, _) = api(
        &app,
        "POST",
        &format!("{base}/{}/expire", rows[2]),
        None,
        bearer,
    )
    .await;
    assert_eq!(status, 200);
    let result = api(
        &app,
        "POST",
        &format!("{base}/batch-delete"),
        Some(json!({"ids":[rows[2],rows[2],"bad"]})),
        bearer,
    )
    .await;
    assert_eq!(result.1["data"]["deleted"], 2);
    assert_eq!(api(&app, "GET", &dto(&rows[2]), None, bearer).await.0, 404);
    assert_eq!(
        api(&app, "DELETE", &dto(&rows[2]), None, bearer).await.0,
        200
    );
}

#[tokio::test]
async fn generated_batch_replays_original_vouchers_after_an_operator_deletes_one() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let endpoint = "admin/redeem-codes/generate";
    let token = admin["access_token"].as_str().unwrap();
    let generate = async |payload: Value| {
        let request = Request::post(format!("/api/v1/{endpoint}"))
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/json")
            .header("idempotency-key", "fixture-generate")
            .body(Body::from(payload.to_string()))
            .unwrap();
        let (parts, body) = app.clone().oneshot(request).await.unwrap().into_parts();
        let dto: Value = serde_json::from_slice(&to_bytes(body, 65536).await.unwrap()).unwrap();
        (parts.status.as_u16(), parts.headers, dto)
    };
    let payload = json!({"type":"balance","count":2,"value":-0.12345678,"expires_in_days":2});
    let (status, _, first) = generate(payload.clone()).await;
    assert_eq!(status, 200);
    let batch = first["data"].as_array().unwrap();
    assert_eq!(batch.len(), 2);
    assert_ne!(batch[0]["code"], batch[1]["code"]);
    for voucher in batch {
        assert_eq!(voucher["code"].as_str().unwrap().len(), 32);
        assert_eq!(voucher["value"], json!(-0.12345678));
        assert_eq!(voucher["status"], "unused");
        assert!(voucher["expires_at"].is_string());
        assert_eq!(voucher["bonus_validity_days"], 90);
    }
    let id = batch[0]["id"].as_str().unwrap();
    assert_eq!(
        api(
            &app,
            "DELETE",
            &format!("admin/redeem-codes/{id}"),
            None,
            Some(token)
        )
        .await
        .0,
        200
    );
    let (status, headers, replayed) = generate(payload).await;
    assert_eq!(status, 200);
    assert_eq!(headers["x-idempotency-replayed"], "true");
    assert_eq!(replayed, first);
    assert_eq!(
        generate(json!({"type":"balance","count":3,"value":1}))
            .await
            .0,
        409
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM redeem_codes")
            .fetch_one(&db)
            .await
            .unwrap(),
        1
    );
}

#[tokio::test]
async fn fixed_voucher_retries_preserve_the_first_terms_and_apply_one_wallet_mutation() {
    let (_dir, app, db) = fixture().await;
    let member = login(&app, "b").await;
    let admin = login(&app, "a").await;
    let operator = admin["access_token"].as_str();
    let bearer = member["access_token"].as_str();
    let target = "admin/redeem-codes/create-and-redeem";
    let debit = json!({"code":"fixture-debit","value":-2,"user_id":"b","notes":"operator note"});
    assert_eq!(
        api(&app, "POST", target, Some(debit.clone()), bearer)
            .await
            .0,
        403
    );
    let (status, error) = api(&app, "POST", target, Some(debit.clone()), operator).await;
    assert_eq!(
        (status, error["reason"].as_str()),
        (400, Some("INSUFFICIENT_BALANCE"))
    );
    let status: String =
        sqlx::query_scalar("SELECT status FROM redeem_codes WHERE code='fixture-debit'")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(status, "unused");
    let (_, paid) = api(
        &app,
        "POST",
        target,
        Some(json!({"code":"fixture-credit","value":3.125,"user_id":"b"})),
        operator,
    )
    .await;
    let id = paid["data"]["redeem_code"]["id"].as_str().unwrap();
    let (status, data) = api(
        &app,
        "POST",
        "redeem",
        Some(json!({"code":"fixture-debit"})),
        bearer,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(data["data"]["value"].as_f64(), Some(-2.0));
    assert!(data["data"].get("notes").is_none());
    let (s, again) = api(
        &app,
        "POST",
        target,
        Some(json!({"code":"fixture-debit","value":99,"user_id":"b"})),
        operator,
    )
    .await;
    assert_eq!(s, 200);
    assert_eq!(again["data"]["redeem_code"]["id"], data["data"]["id"]);
    assert_eq!(
        api(
            &app,
            "POST",
            target,
            Some(json!({"code":"fixture-debit","value":-2,"user_id":"a"})),
            operator
        )
        .await
        .1["reason"],
        "REDEEM_CODE_CONFLICT"
    );
    let grant: (String,String)=sqlx::query_as("SELECT remaining_amount,spent_amount FROM wallet_bonus_grants WHERE source_type='redeem_code' AND source_id=?").bind(id).fetch_one(&db).await.unwrap();
    assert_eq!(grant, ("1.12500000".into(), "2.00000000".into()));
    sqlx::query("UPDATE redeem_codes SET status='unused',used_by=NULL,used_us=NULL WHERE id=?")
        .bind(id)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(
            &app,
            "POST",
            "redeem",
            Some(json!({"code":"fixture-credit"})),
            bearer
        )
        .await
        .1["reason"],
        "REDEEM_CODE_USED"
    );
    let (count,bonus):(i64,String)=sqlx::query_as("SELECT (SELECT count(*) FROM redeem_wallet_events),bonus_balance FROM wallet_balances WHERE user_id='b'").fetch_one(&db).await.unwrap();
    assert_eq!((count, bonus), (2, "1.12500000".into()));
}

#[tokio::test]
async fn redeem_serializes_concurrency_changes_and_rejects_retired_subscriptions() {
    let (_dir, app, db) = fixture().await;
    let member = login(&app, "b").await;
    let bearer = member["access_token"].as_str();
    let group = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO groups(id,name,subscription_type,platform) VALUES(?,'Plan','subscription','openai')")
        .bind(&group)
        .execute(&db)
        .await
        .unwrap();
    for (code, kind, n, days) in [
        ("cap", "concurrency", "-12", 0),
        ("term1", "subscription", "0", 10),
        ("term2", "subscription", "0", 3),
        ("term3", "subscription", "0", 5),
        ("refund", "subscription", "0", -50),
    ] {
        sqlx::query("INSERT INTO redeem_codes(id,code,type,value,validity_days,group_id,created_us) VALUES(?,?,?,?,?,?,1)")
            .bind(uuid::Uuid::now_v7().to_string()).bind(code).bind(kind).bind(n).bind(days).bind(&group).execute(&db).await.unwrap();
    }
    let redeem =
        async |code: &str| api(&app, "POST", "redeem", Some(json!({"code":code})), bearer).await;
    let (a, b) = tokio::join!(redeem("cap"), redeem("cap"));
    assert!(matches!((a.0, b.0), (200, 409) | (409, 200)));
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT concurrency FROM users WHERE id='b'")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    for code in ["term1", "term2", "term3", "refund"] {
        let (status, result) = redeem(code).await;
        assert_eq!(status, 400);
        assert_eq!(result["reason"], "REDEEM_CODE_UNSUPPORTED_TYPE");
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM user_subscriptions WHERE group_id=? AND user_id='b'"
        )
        .bind(&group)
        .fetch_one(&db)
        .await
        .unwrap(),
        0
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM redeem_codes WHERE group_id=? AND type='subscription'
             AND status='unused' AND used_by IS NULL AND used_us IS NULL"
        )
        .bind(&group)
        .fetch_one(&db)
        .await
        .unwrap(),
        4
    );
    let history = api(&app, "GET", "redeem/history?page=1", None, bearer)
        .await
        .1;
    assert_eq!(history["data"]["total"], 1);
    assert_eq!(history["data"]["items"][0]["code"], "cap");
    sqlx::query("DELETE FROM redeem_failures")
        .execute(&db)
        .await
        .unwrap();
    for _ in 0..20 {
        assert_eq!(redeem("missing-fixture").await.0, 404);
    }
    assert_eq!(
        redeem("missing-fixture").await.1["reason"],
        "REDEEM_RATE_LIMITED"
    );
}

#[tokio::test]
async fn fixed_voucher_header_replays_after_deletion_without_reissuing_credit() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str().unwrap();
    let submit = async |value: i64| {
        let req = Request::post("/api/v1/admin/redeem-codes/create-and-redeem")
            .header("authorization", format!("Bearer {token}"))
            .header("idempotency-key", "synthetic-fixed-order")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({"value":value,"code":"fixture-order-code","user_id":"b"}).to_string(),
            ))
            .unwrap();
        let (parts, body) = app.clone().oneshot(req).await.unwrap().into_parts();
        let data: Value = serde_json::from_slice(&to_bytes(body, 8192).await.unwrap()).unwrap();
        (parts.status.as_u16(), parts.headers, data)
    };
    let (s, _, first) = submit(4).await;
    assert_eq!(s, 200);
    let id = first["data"]["redeem_code"]["id"].as_str().unwrap();
    assert_eq!(
        api(
            &app,
            "DELETE",
            &format!("admin/redeem-codes/{id}"),
            None,
            Some(token)
        )
        .await
        .0,
        200
    );
    let (s, headers, replayed) = submit(4).await;
    assert_eq!(s, 200);
    assert_eq!(headers["x-idempotency-replayed"], "true");
    assert_eq!(replayed, first);
    assert_eq!(submit(5).await.2["reason"], "IDEMPOTENCY_KEY_CONFLICT");
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM redeem_wallet_events")
            .fetch_one(&db)
            .await
            .unwrap(),
        1
    );
}
