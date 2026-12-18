use super::*;

#[tokio::test]
async fn affiliate_credit_appears_once_in_native_and_restored_history() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    let owner = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO users(id,email,role,password_hash) VALUES(?,'reward@example.test','user','unused')").bind(&owner).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO affiliate_wallet_credits VALUES('reward',zeroblob(32),?,'affiliate_binding_inviter_reward','invitee','1.23456789','4.00000000','2.00000000','3.23456789',10)").bind(&owner).execute(&db).await.unwrap();
    for restored in [false, true] {
        if restored {
            sqlx::query("UPDATE installation SET native_dispatch=0")
                .execute(&db)
                .await
                .unwrap();
            sqlx::query("INSERT INTO legacy_usage_manifest(singleton,source_id,records,tokens,base_e10,paid_e10) VALUES(1,'src',0,'0','0','0')").execute(&db).await.unwrap();
            sqlx::query(
                "INSERT INTO legacy_wallet_history_manifest VALUES(1,'src',0,'0.00000000')",
            )
            .execute(&db)
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO legacy_point_manifest VALUES(1,'src',0,0,'0.00000000','0.00000000')",
            )
            .execute(&db)
            .await
            .unwrap();
        }
        let (status, history) = api(
            &app,
            "GET",
            &format!("admin/users/{owner}/balance-history"),
            None,
            token,
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(history["data"]["total"], 1);
        let credit = &history["data"]["items"][0];
        assert_eq!(credit["value"].to_string(), "1.23456789");
        assert_eq!(credit["code"], "invitee");
        assert_eq!(credit["type"], "credit");
        let path = format!("admin/users/point-changes?user_id={owner}&direction=increase");
        let (status, points) = api(&app, "GET", &path, None, token).await;
        assert_eq!(status, 200);
        assert_eq!(points["data"]["total"], 1);
        let row = &points["data"]["items"][0];
        assert_eq!(row["transaction_id"], credit["id"]);
        assert_eq!(row["point_type"], "bonus");
        assert_eq!(row["source_type"], "affiliate_binding_inviter_reward");
        assert_eq!(row["balance_before"].to_string(), "6.00000000");
        assert_eq!(row["balance_after"].to_string(), "7.23456789");
        assert_eq!(
            api(
                &app,
                "GET",
                &format!("{path}&point_type=recharge"),
                None,
                token
            )
            .await
            .1["data"]["total"],
            0
        );
    }
}

#[tokio::test]
async fn native_balance_history_displays_one_stable_receipt_after_retry() {
    use easyapi::wallet::{Amount, DebitOutcome, UsageDebit, apply_usage_debit};
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let id = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO users(id,email,role,password_hash) VALUES(?,'debit@example.test','user','unused')").bind(&id).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO personal_keys(id,user_id,name,lookup,envelope,policy,created_at,updated_at) VALUES('key-id',?,'fixture',zeroblob(32),zeroblob(48),'{}','then','then')").bind(&id).execute(&db).await.unwrap();
    let path = format!("admin/users/{id}/balance-history");
    let mut prior = None;
    for outcome in [DebitOutcome::Applied, DebitOutcome::AlreadyApplied] {
        let mut tx = db.begin_with("BEGIN IMMEDIATE").await.unwrap();
        assert_eq!(
            apply_usage_debit(
                &mut tx,
                &UsageDebit {
                    user_id: &id,
                    key_id: "key-id",
                    request_tag: [1; 32],
                    fingerprint: [2; 32],
                    cost: Amount::parse("0.12345678").unwrap()
                }
            )
            .await
            .unwrap(),
            outcome
        );
        tx.commit().await.unwrap();
        let (s, v) = api(&app, "GET", &path, None, admin["access_token"].as_str()).await;
        assert_eq!(s, 200);
        assert_eq!(v["data"]["total"], 1);
        let e = &v["data"]["items"][0];
        assert!(uuid::Uuid::parse_str(e["id"].as_str().unwrap()).is_ok());
        assert_eq!(e["value"].to_string(), "-0.12345678");
        assert_eq!(e["type"], "debit");
        assert_eq!(e["code"], "debit");
        assert_eq!(e["notes"], "");
        assert_eq!(e["used_by"], id);
        assert!(
            ["key_id", "fingerprint", "request_tag"]
                .into_iter()
                .all(|k| e.get(k).is_none())
        );
        if let Some(first) = prior {
            assert_eq!(v, first);
        }
        let (s, points) = api(
            &app,
            "GET",
            &format!("admin/users/point-changes?user_id={id}"),
            None,
            admin["access_token"].as_str(),
        )
        .await;
        assert_eq!(s, 200);
        let txid = e["id"].as_str().unwrap();
        let created = &e["created_at"];
        assert_eq!(points["data"]["total"], 1);
        let row = &points["data"]["items"][0];
        assert_eq!(row["amount"].to_string(), "-0.12345678");
        assert_eq!(row["balance_after"].to_string(), "-0.12345678");
        assert_eq!(row["balance_before"].to_string(), "0.00000000");
        assert_eq!(row["frozen_amount"].to_string(), "0.00000000");
        assert_eq!(row["source_id"], "");
        assert_eq!(row["source_type"], "api_usage");
        assert_eq!(row["id"], format!("{txid}:recharge"));
        assert_eq!(row["created_at"], *created);
        assert_eq!(row.as_object().unwrap().len(), 15);
        prior = Some(v);
    }
    let b: String =
        sqlx::query_scalar("SELECT recharge_balance FROM wallet_balances WHERE user_id=?")
            .bind(id)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(b, "-0.12345678");
}

#[tokio::test]
async fn balance_history_checks_access_visibility_and_requires_legacy_evidence() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let ordinary = login(&app, "b").await;
    let token = admin["access_token"].as_str();
    let id = uuid::Uuid::now_v7().to_string();
    let old = uuid::Uuid::now_v7().to_string();
    let path = format!("admin/users/{id}/balance-history");
    assert_eq!(api(&app, "GET", &path, None, None).await.0, 401);
    assert_eq!(
        api(&app, "GET", &path, None, ordinary["access_token"].as_str())
            .await
            .0,
        403
    );
    assert_eq!(
        api(
            &app,
            "GET",
            "admin/users/no-id/balance-history",
            None,
            token
        )
        .await
        .0,
        400
    );
    assert_eq!(api(&app, "GET", &path, None, token).await.0, 404);
    sqlx::query("INSERT INTO users(id,email,role,password_hash,deleted_at) VALUES(?,'twins@example.test','user','unused','archived'),(?,'twins@example.test','user','unused',NULL)").bind(&old).bind(&id).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let (s, v) = api(&app, "GET", &path, None, token).await;
    assert_eq!(s, 200);
    assert_eq!(v["data"]["items"], json!([]));
    assert_eq!(v["data"]["pages"], 1);
    sqlx::query("UPDATE installation SET native_dispatch=0")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "GET", &path, None, token).await.0, 503);
    assert_eq!(
        api(
            &app,
            "GET",
            &format!("admin/users/{old}/balance-history?include_deleted=true"),
            None,
            token
        )
        .await
        .0,
        404
    );
    sqlx::query("INSERT INTO legacy_usage_manifest(singleton,source_id,records,tokens,base_e10,paid_e10) VALUES(1,'src',0,'0','0','0')").execute(&db).await.unwrap();
    sqlx::query("INSERT INTO legacy_wallet_history_manifest(singleton,source_id,records,amount_sum) VALUES(1,'other',104,'0.00000000')").execute(&db).await.unwrap();
    assert_eq!(api(&app, "GET", &path, None, token).await.0, 503);
    sqlx::query("UPDATE legacy_wallet_history_manifest SET source_id='src'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE wallet_balances SET total_recharged='999999999999.99999999' WHERE user_id=?",
    )
    .bind(&id)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<101) INSERT INTO legacy_wallet_history SELECT printf('%032d',i),?,'credit','0.00000001','','',1 FROM n").bind(&id).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO legacy_wallet_history VALUES ('z',?,'capture','-1.00000001','ref','settled',2),('y',?,'debit','-0.00000001','','',2),('x',?,'credit','8.00000000','','former owner',3)").bind(&id).bind(&id).bind(&old).execute(&db).await.unwrap();
    let (s, v) = api(
        &app,
        "GET",
        &format!("{path}?page_size=150&type=unused"),
        None,
        token,
    )
    .await;
    assert_eq!(s, 200);
    let d = &v["data"];
    assert_eq!(d["total"], 103);
    assert_eq!(d["pages"], 1);
    assert_eq!(d["page_size"], 150);
    assert_eq!(d["items"].as_array().unwrap().len(), 100);
    assert_eq!(d["total_recharged"].to_string(), "999999999999.99999999");
    assert_eq!(
        d["items"][0],
        json!({"id":"z","type":"capture","code":"ref","notes":"settled","value":0,"used_by":id,"used_at":"1970-01-01T00:00:00.000002Z","created_at":"1970-01-01T00:00:00.000002Z","status":"used","group_id":null,"validity_days":0,"bonus_validity_days":0})
    );
    assert_eq!(d["items"][1]["code"], "debit");
    assert_eq!(d["items"][1]["value"].to_string(), "-0.00000001");
    let second = api(
        &app,
        "GET",
        &format!("{path}?page=2&limit=150"),
        None,
        token,
    )
    .await
    .1;
    assert_eq!(second["data"]["items"].as_array().unwrap().len(), 3);
    assert_eq!(
        second["data"]["items"][2]["value"].to_string(),
        "0.00000001"
    );
    assert_eq!(
        api(
            &app,
            "GET",
            &format!("{path}?page=3&limit=150"),
            None,
            token
        )
        .await
        .1["data"]["items"],
        json!([])
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT amount FROM legacy_wallet_history WHERE id='z'")
            .fetch_one(&db)
            .await
            .unwrap(),
        "-1.00000001"
    );
}
