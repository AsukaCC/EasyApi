use super::*;
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};

const PATH: &str = "admin/accounts/bulk-update";

#[tokio::test]
async fn selected_and_filtered_rates_round_exactly_and_keep_receipt_order() {
    let (_dir, app, db) = fixture().await;
    let session = login_only(&app, "a").await;
    let token = session["access_token"].as_str();
    let member = login(&app, "b").await;
    for (jwt, expected) in [
        (None, 401),
        (member["access_token"].as_str(), 403),
        (token, 423),
    ] {
        assert_eq!(
            api(
                &app,
                "POST",
                PATH,
                Some(json!({"filters":{},"rate_multiplier":0})),
                jwt
            )
            .await
            .0,
            expected
        );
    }
    admin_compliance::acknowledge_fixture(&app, token).await;
    let ids = account_batch_reset::seed(&app, token.unwrap(), &["A", "B"]).await;
    let post = async |body| api(&app, "POST", PATH, Some(body), token).await;
    let selected = json!([ids[0].to_uppercase(), uuid::Uuid::now_v7(), ids[0]]);
    for (raw, units) in [
        ("0", 0_i64),
        ("-0.0", 0),
        ("5e-5", 1),
        ("1.23454", 12345),
        ("1.23455", 12346),
        ("1.2345499999", 12345),
        ("1e-1000", 0),
        ("999999.99994", 9999999999),
    ] {
        let value: Value = serde_json::from_str(raw).unwrap();
        let (status, body) =
            post(json!({"account_ids":selected,"filters":{"search":"B"},"rate_multiplier":value}))
                .await;
        assert_eq!(status, 200, "{raw}");
        let results: Vec<_> = selected
            .as_array()
            .unwrap()
            .iter()
            .map(|id| json!({"account_id":id,"success":true}))
            .collect();
        assert_eq!(
            body["data"],
            json!({"success":3,"failed":0,"success_ids":selected,"failed_ids":[],"results":results})
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT rate_units FROM upstream_account_data WHERE account_id=?"
            )
            .bind(&ids[0])
            .fetch_one(&db)
            .await
            .unwrap(),
            units
        );
    }
    let read = async |id: &str| {
        api(&app, "GET", &format!("admin/accounts/{id}"), None, token)
            .await
            .1["data"]["rate_multiplier"]
            .clone()
    };
    assert_eq!(read(&ids[1]).await, 1);
    for (value, code, message) in [
        (json!(999999.99995), 500, "internal error"),
        (json!(1000000), 500, "internal error"),
        (json!(-0.000001), 400, "rate_multiplier must be >= 0"),
        (Value::Null, 400, "No updates provided"),
    ] {
        let (status, body) = post(json!({"filters":{},"rate_multiplier":value})).await;
        assert_eq!((status, body["message"].as_str()), (code, Some(message)));
    }
    for (invalid, kind) in [
        (json!("1"), "string"),
        (json!(true), "bool"),
        (json!([]), "array"),
        (json!({}), "object"),
        (serde_json::from_str("1e+309").unwrap(), "number 1e+309"),
    ] {
        let (status, body) = post(json!({"account_ids":ids,"rate_multiplier":invalid})).await;
        assert_eq!(status, 400);
        assert_eq!(
            body["message"],
            format!(
                "Invalid request: json: cannot unmarshal {kind} into Go struct field BulkUpdateAccountsRequest.rate_multiplier of type float64"
            )
        );
    }
    assert_eq!(
        post(json!({"rate_multiplier":-1})).await.1["message"],
        "rate_multiplier must be >= 0"
    );
    // Explicit IDs reach PG parameter coercion even if every row is missing.
    let missing = json!({"account_ids":[uuid::Uuid::now_v7()],"rate_multiplier":1000000});
    assert_eq!(post(missing).await.0, 500);
    assert_eq!(
        post(json!({"filters":{"search":"absent"},"rate_multiplier":1000000}))
            .await
            .1["data"]["success"],
        0
    );
    assert_eq!(
        post(json!({"filters":{"search":"B"},"rate_multiplier":0}))
            .await
            .1["data"]["success_ids"],
        json!([ids[1]])
    );
    assert_eq!(read(&ids[1]).await, 0);
    assert_eq!(read(&ids[0]).await.to_string(), "999999.9999");
}

#[tokio::test]
async fn wire_float_round_trip_precedes_pg_rounding_and_negative_validation() {
    let (_dir, app, db) = fixture().await;
    let session = login(&app, "a").await;
    let token = session["access_token"].as_str();
    let ids = account_batch_reset::seed(&app, token.unwrap(), &["A"]).await;
    let mut actual = Vec::new();
    for raw in [
        "1.234549999999999999999",
        "-1e-999",
        "-5e-324",
        "999999.99994999999999999",
    ] {
        let rate: Value = serde_json::from_str(raw).unwrap();
        let (status, _) = api(
            &app,
            "POST",
            PATH,
            Some(json!({"account_ids":ids,"rate_multiplier":rate})),
            token,
        )
        .await;
        let units: i64 =
            sqlx::query_scalar("SELECT rate_units FROM upstream_account_data WHERE account_id=?")
                .bind(&ids[0])
                .fetch_one(&db)
                .await
                .unwrap();
        actual.push((status, units));
    }
    assert_eq!(actual, [(200, 12346), (200, 0), (400, 0), (500, 0)]);
}

// File import intentionally strips the managed flag. Model a sync writer using
// the temporary fixture key and an account-bound envelope with no credentials.
fn sync_envelope(dir: &std::path::Path, id: &str, flag: Value) -> Vec<u8> {
    let root = std::fs::read(dir.join("app.sqlite.session-key")).unwrap();
    let mut key = chacha20poly1305::Key::default();
    hkdf::Hkdf::<sha2::Sha256>::new(None, &root)
        .expand(b"EasyApi/upstream-account/v1", &mut key)
        .unwrap();
    let mut nonce = [0; 24];
    getrandom::fill(&mut nonce).unwrap();
    let plain = json!({"credentials":{},"extra":{"upstream_billing_rate_sync_enabled":flag}});
    let sealed = XChaCha20Poly1305::new(&key)
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: plain.to_string().as_bytes(),
                aad: id.as_bytes(),
            },
        )
        .unwrap();
    [nonce.as_slice(), &sealed].concat()
}

#[tokio::test]
async fn sync_conflicts_count_live_accounts_and_reject_every_field() {
    let (dir, app, db) = fixture().await;
    let session = login(&app, "a").await;
    let token = session["access_token"].as_str();
    let ids = account_batch_reset::seed(&app, token.unwrap(), &["A", "B", "C", "D"]).await;
    for (id, flag) in ids
        .iter()
        .zip([json!("true"), json!(true), json!(true), json!(true)])
    {
        sqlx::query("UPDATE upstream_account_data SET envelope=? WHERE account_id=?")
            .bind(sync_envelope(dir.path(), id, flag))
            .bind(id)
            .execute(&db)
            .await
            .unwrap();
    }
    sqlx::query("UPDATE upstream_accounts SET deleted_at='archived' WHERE id=?")
        .bind(&ids[3])
        .execute(&db)
        .await
        .unwrap();
    let post = async |body| api(&app, "POST", PATH, Some(body), token).await;
    let group_id = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO groups(id,name) VALUES(?,'rate group')")
        .bind(&group_id)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO upstream_account_groups(account_id,group_id) VALUES(?,?)")
        .bind(&ids[0])
        .bind(&group_id)
        .execute(&db)
        .await
        .unwrap();
    for (target, rate, count) in [
        (json!({"filters":{}}), json!(2), "2"),
        (
            json!({"account_ids":[ids[0],ids[1].to_uppercase(),ids[1],ids[1],ids[3]]}),
            json!(999999.99995),
            "1",
        ),
        (
            json!({"account_ids":[ids[2].to_uppercase()]}),
            json!(0),
            "1",
        ),
    ] {
        let mut body = target;
        body["rate_multiplier"] = rate;
        body["priority"] = json!(7);
        body["group_ids"] = json!([]);
        let (status, error) = post(body).await;
        assert_eq!(status, 409);
        assert_eq!(
            error,
            json!({"code":409,"message":"account rate multiplier cannot be changed in bulk while upstream billing rate sync is enabled","reason":"UPSTREAM_BILLING_RATE_SYNC_BULK_CONFLICT","metadata":{"count":count}})
        );
    }
    let unchanged: (i64,i64,i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM upstream_account_data WHERE priority=0 AND rate_units=10000),
                (SELECT count(*) FROM upstream_account_groups WHERE group_id=?),
                (SELECT count(*) FROM account_scheduler_events WHERE event_type='account_bulk_changed')",
    ).bind(group_id).fetch_one(&db).await.unwrap();
    assert_eq!(unchanged, (4, 1, 0));
    assert_eq!(
        post(json!({"account_ids":[ids[0],ids[3]],"rate_multiplier":2}))
            .await
            .0,
        200
    );
    assert_eq!(
        post(json!({"account_ids":ids,"rate_multiplier":null,"priority":3}))
            .await
            .0,
        200
    );
    let rows: Vec<(i64, i64)> =
        sqlx::query_as("SELECT rate_units,priority FROM upstream_account_data ORDER BY row_index")
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(rows, vec![(20000, 3), (10000, 3), (10000, 3), (10000, 0)]);
}

#[tokio::test]
async fn concurrent_writers_and_failed_mixed_updates_leave_consistent_state() {
    let (dir, app, db) = fixture().await;
    let session = login(&app, "a").await;
    let token = session["access_token"].as_str();
    let ids = account_batch_reset::seed(&app, token.unwrap(), &["A", "B"]).await;
    let post = async |rate, priority| {
        api(
            &app,
            "POST",
            PATH,
            Some(json!({"account_ids":ids,"rate_multiplier":rate,"priority":priority})),
            token,
        )
        .await
    };
    let (first, second) = tokio::join!(post(2, 2), post(3, 3));
    assert_eq!((first.0, second.0), (200, 200));
    let rows = async || {
        sqlx::query_as::<_,(i64,i64,String,String)>("SELECT rate_units,priority,updated_at,quota_projection FROM upstream_account_data ORDER BY row_index").fetch_all(&db).await.unwrap()
    };
    let before = rows().await;
    assert!(matches!(
        (before[0].0, before[0].1),
        (20000, 2) | (30000, 3)
    ));
    assert_eq!((before[0].0, before[0].1), (before[1].0, before[1].1));
    sqlx::query("CREATE TRIGGER refuse_notification BEFORE INSERT ON account_scheduler_events BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    assert_eq!(post(4, 4).await.0, 500);
    assert_eq!(rows().await, before);
    sqlx::query("DROP TRIGGER refuse_notification")
        .execute(&db)
        .await
        .unwrap();
    let mut sync = db.begin_with("BEGIN IMMEDIATE").await.unwrap();
    sqlx::query("UPDATE upstream_account_data SET envelope=? WHERE account_id=?")
        .bind(sync_envelope(dir.path(), &ids[1], json!(true)))
        .bind(&ids[1])
        .execute(&mut *sync)
        .await
        .unwrap();
    let pending = post(5, 5);
    tokio::pin!(pending);
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(25), &mut pending)
            .await
            .is_err()
    );
    sync.commit().await.unwrap();
    assert_eq!(pending.await.0, 409);
    assert_eq!(rows().await, before);
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM account_scheduler_events WHERE event_type='account_bulk_changed'"
        )
        .fetch_one(&db)
        .await
        .unwrap(),
        2
    );
}
