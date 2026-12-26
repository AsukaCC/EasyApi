use super::*;

#[tokio::test]
async fn binding_retries_and_second_reward_failure_are_atomic() {
    let (_dir, app, db) = fixture().await;
    let session = login(&app, "b").await;
    let bind = |code: &'static str| {
        api(
            &app,
            "POST",
            "user/aff/bind",
            Some(json!({"aff_code":code})),
            session["access_token"].as_str(),
        )
    };
    sqlx::query("INSERT INTO wallet_recharge_policy(singleton,affiliate_enabled) VALUES(1,1) ON CONFLICT(singleton) DO UPDATE SET affiliate_enabled=1")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO user_affiliates(user_id,aff_code,created_us,updated_us) VALUES('a','TEST-INVITER',1,1),('b','TEST-SELF',1,1)").execute(&db).await.unwrap();
    sqlx::query("INSERT INTO affiliate_reward_settings VALUES('affiliate_inviter_binding_reward_points','2'),('affiliate_invitee_binding_reward_points','1.12345678')").execute(&db).await.unwrap();
    assert_eq!(
        bind("TEST-SELF").await.1["reason"],
        "AFFILIATE_CODE_INVALID"
    );
    sqlx::query("UPDATE user_affiliates SET inviter_id='b' WHERE user_id='a'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        bind("TEST-INVITER").await.1["reason"],
        "AFFILIATE_INVITE_CYCLE"
    );
    sqlx::query("UPDATE user_affiliates SET inviter_id=NULL WHERE user_id='a'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("CREATE TRIGGER fail_second_reward BEFORE INSERT ON affiliate_wallet_credits WHEN NEW.user_id='b' BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    assert!(bind("TEST-INVITER").await.0 >= 500);
    let rolled_back:(Option<String>,i64,i64,String)=sqlx::query_as("SELECT inviter_id,(SELECT aff_count FROM user_affiliates WHERE user_id='a'),(SELECT count(*) FROM affiliate_wallet_credits),(SELECT bonus_balance FROM wallet_balances WHERE user_id='a') FROM user_affiliates WHERE user_id='b'").fetch_one(&db).await.unwrap();
    assert_eq!(rolled_back, (None, 0, 0, "0.00000000".into()));
    sqlx::query("DROP TRIGGER fail_second_reward")
        .execute(&db)
        .await
        .unwrap();
    let (one, two) = tokio::join!(bind(" test-inviter "), bind("TEST-INVITER"));
    assert_eq!((one.0, two.0), (200, 200));
    let (first, retry) = if one.1["data"]["binding"]["already_bound"] == false {
        (one.1, two.1)
    } else {
        (two.1, one.1)
    };
    assert_eq!(first["data"]["binding"]["bound"], true);
    assert_eq!(
        first["data"]["binding"]["invitee_reward"]["points"].as_f64(),
        Some(1.12345678)
    );
    assert_eq!(first["data"]["binding"]["inviter_reward"]["applied"], true);
    assert_eq!(retry["data"]["binding"]["already_bound"], true);
    assert_eq!(retry["data"]["binding"]["invitee_reward"]["applied"], false);
    assert_eq!(retry["data"]["detail"]["inviter_id"], "a");
    assert_eq!(retry["data"]["detail"]["can_bind_inviter"], false);
    assert_eq!(
        bind("ALTERNATE").await.1["reason"],
        "AFFILIATE_ALREADY_BOUND"
    );
    let stored:(i64,i64,i64)=sqlx::query_as("SELECT aff_count,(SELECT count(*) FROM affiliate_wallet_credits),(SELECT binding_reward_version FROM user_affiliates WHERE user_id='b') FROM user_affiliates WHERE user_id='a'").fetch_one(&db).await.unwrap();
    assert_eq!(stored, (1, 2, 1));
    assert!(
        retry["data"]["detail"]
            .get("invitee_binding_reward_validity_days")
            .is_none()
    );
    let permanent: i64 = sqlx::query_scalar("SELECT count(*) FROM wallet_bonus_grants
        WHERE source_type IN ('affiliate_binding_inviter_reward','affiliate_binding_invitee_reward') AND expires_at_us IS NULL")
        .fetch_one(&db).await.unwrap();
    assert_eq!(permanent, 2);
}

#[tokio::test]
async fn detail_credits_once_and_preserves_historical_rebate_recipients() {
    let (_dir, app, db) = fixture().await;
    let member = login(&app, "b").await;
    let detail = || {
        api(
            &app,
            "GET",
            "user/aff",
            None,
            member["access_token"].as_str(),
        )
    };
    sqlx::query("INSERT INTO wallet_recharge_policy(singleton,affiliate_enabled) VALUES(1,1) ON CONFLICT(singleton) DO UPDATE SET affiliate_enabled=1")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO affiliate_reward_settings VALUES('affiliate_rebate_rate','12.5')")
        .execute(&db)
        .await
        .unwrap();
    let (status, fresh) = detail().await;
    assert_eq!(status, 200);
    let fresh = &fresh["data"];
    assert_eq!(fresh["invitees"], json!([]));
    assert!(fresh.get("inviter_id").is_none());
    assert_eq!(fresh["can_bind_inviter"], true);
    assert_eq!(fresh["code_regeneration_remaining"], 3);
    assert_eq!(fresh["effective_rebate_rate_percent"], 12.5);
    assert_eq!(fresh["rebate_recipient"], "inviter");
    sqlx::query("UPDATE user_affiliates SET aff_count=1,aff_frozen_quota='5.00000000',aff_rebate_rate_percent='9.50000000' WHERE user_id='b'").execute(&db).await.unwrap();
    sqlx::query("INSERT INTO user_affiliates(user_id,aff_code,inviter_id,created_us,updated_us) VALUES('a','SYNTH','b',1,1)").execute(&db).await.unwrap();
    sqlx::query("INSERT INTO user_affiliate_ledger(id,user_id,action,amount,source_user_id,frozen_until_us,reserved_reversal_amount,reversed_amount,created_us,updated_us) VALUES('one','b','accrue','5.00000000','a',1,'0.40000000','1.00000000',1,1),('two','a','accrue','2.00000000','a',NULL,'0.00000000','0.00000000',1,1)").execute(&db).await.unwrap();
    for _ in 0..2 {
        let (status, response) = detail().await;
        assert_eq!(status, 200);
        let data = &response["data"];
        assert_eq!(data["aff_code"], fresh["aff_code"]);
        assert_eq!(data["effective_rebate_rate_percent"], 9.5);
        assert_eq!(data["aff_quota"].as_f64(), Some(0.0));
        assert_eq!(data["aff_frozen_quota"].as_f64(), Some(1.0));
        assert_eq!(data["invitees"][0]["email"], "a***@e***.test");
        assert_eq!(data["invitees"][0]["total_rebate"].as_f64(), Some(7.0));
    }
    let state: (String, String, i64) = sqlx::query_as(
        "SELECT w.bonus_balance,a.aff_quota,(SELECT count(*) FROM affiliate_wallet_credits)
         FROM wallet_balances w JOIN user_affiliates a USING(user_id) WHERE user_id='b'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(state, ("3.60000000".into(), "0.40000000".into(), 1));
}

#[tokio::test]
async fn regeneration_is_independent_of_incentives_and_enforces_monthly_quota() {
    let (_dir, app, db) = fixture().await;
    let member = login(&app, "b").await;
    let admin = login(&app, "a").await;
    let path = "user/aff/code/regenerate";
    let member_request = || api(&app, "POST", path, None, member["access_token"].as_str());
    let admin_request = || api(&app, "POST", path, None, admin["access_token"].as_str());
    assert_eq!(api(&app, "POST", path, None, None).await.0, 401);
    sqlx::query("INSERT INTO wallet_recharge_policy(singleton,affiliate_enabled) VALUES(1,0) ON CONFLICT(singleton) DO UPDATE SET affiliate_enabled=0")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT OR REPLACE INTO registration_settings(name,value) VALUES('affiliate_user_visible','false')").execute(&db).await.unwrap();
    assert_eq!(admin_request().await.0, 200);
    // An imported, exhausted previous month, with an existing inviter and custom code.
    sqlx::query("INSERT INTO user_affiliates(user_id,aff_code,aff_code_custom,inviter_id,regeneration_period_us,aff_code_regeneration_count,created_us,updated_us) VALUES('b','OLD',1,'a',1,3,1,1)").execute(&db).await.unwrap();
    let (status, first) = member_request().await;
    assert_eq!(status, 200);
    let first = &first["data"];
    let code = first["aff_code"].as_str().unwrap();
    assert_eq!(code.len(), 12);
    assert!(
        code.bytes()
            .all(|b| b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789".contains(&b))
    );
    assert_eq!(first["used"], 1);
    assert_eq!(first["remaining"], 2);
    assert_eq!(first["limit"], 3);
    assert_eq!(member_request().await.1["data"]["used"], 2);
    let (one, two) = tokio::join!(member_request(), member_request());
    let (last, rejected) = if one.0 == 200 { (one, two) } else { (two, one) };
    assert_eq!((last.0, rejected.0), (200, 429));
    assert_eq!(last.1["data"]["remaining"], 0);
    assert_eq!(rejected.1["reason"], "AFFILIATE_CODE_REGENERATION_LIMIT");
    assert_eq!(
        rejected.1["metadata"],
        json!({"limit":"3","reset_at":first["reset_at"]})
    );
    let stored:(String,bool,String,i64)=sqlx::query_as("SELECT aff_code,aff_code_custom,inviter_id,aff_code_regeneration_count FROM user_affiliates WHERE user_id='b'").fetch_one(&db).await.unwrap();
    assert_eq!(
        stored,
        (
            last.1["data"]["aff_code"].as_str().unwrap().to_owned(),
            false,
            "a".to_owned(),
            3
        )
    );
}

#[tokio::test]
async fn admin_transfers_and_overview_preserve_historical_snapshots() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let owner = uuid::Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO users(id,email,username,password_hash,role) VALUES(?,'transfer@example.test','Hölder','unused','user')")
        .bind(&owner).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO user_affiliates(user_id,aff_code,aff_count,aff_quota,aff_history_quota,created_us,updated_us)
        VALUES(?,'EXAMPLE',1,'2.00000000','10.00000000',1,1)")
        .bind(&owner).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO user_affiliates(user_id,aff_code,inviter_id,created_us,updated_us) VALUES('b','SAMPLE',?,1,1)")
        .bind(&owner).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO user_affiliate_ledger(id,user_id,action,amount,balance_after,aff_quota_after,aff_frozen_quota_after,aff_history_quota_after,created_us,updated_us)
        VALUES('partial',?1,'transfer','900000000000.00000001','0.00000000',NULL,NULL,NULL,1,1),
        ('full',?1,'transfer','900000000000.00000002','1.00000000','2.00000000','3.00000000','4.00000000',2,2)")
        .bind(&owner).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO user_affiliate_ledger(id,user_id,action,source_user_id,amount,reversed_amount,reserved_reversal_amount,frozen_until_us,created_us,updated_us)
        VALUES('credit',?1,'accrue','b','7.00000000','2.00000000','0.75000000',1,1,1),
        ('other','b','accrue','b','8.00000000','0.00000000','0.00000000',NULL,1,1)")
        .bind(&owner).execute(&db).await.unwrap();

    let path = "admin/affiliates/transfers?search=H%C3%96L&start_at=1970-01-01&end_at=1970-01-01&timezone=UTC&sort_by=amount&sort_order=desc";
    assert_eq!(
        api(&app, "GET", path, None, user["access_token"].as_str())
            .await
            .0,
        403
    );
    let (status, page) = api(&app, "GET", path, None, jwt).await;
    assert_eq!(status, 200);
    let data = &page["data"];
    assert_eq!(data["total"], 2);
    let full = &data["items"][0];
    assert_eq!(full["ledger_id"], "full");
    assert_eq!(full["snapshot_available"], true);
    let partial = &data["items"][1];
    assert_eq!(partial["ledger_id"], "partial");
    assert_eq!(partial["balance_after"].as_f64(), Some(0.0));
    assert!(partial.get("available_quota_after").is_none());
    assert_eq!(partial["snapshot_available"], false);
    let (status, invites) = api(
        &app,
        "GET",
        "admin/affiliates/invites?search=EXAMPLE&sort_by=total_rebate&limit=1",
        None,
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(invites["data"]["total"], 1);
    let invite = &invites["data"]["items"][0];
    assert_eq!(invite["inviter_id"], owner);
    assert_eq!(invite["invitee_id"], "b");
    assert_eq!(invite["total_rebate"].as_f64(), Some(15.0));
    let path = format!("admin/affiliates/users/{owner}/overview");
    for _ in 0..2 {
        let (status, overview) = api(&app, "GET", &path, None, jwt).await;
        assert_eq!(status, 200);
        let data = &overview["data"];
        assert_eq!(data["rebated_invitee_count"], 1);
        assert_eq!(data["rebate_rate_percent"].as_f64(), Some(0.0));
        assert_eq!(data["available_quota"].as_f64(), Some(6.25));
    }
    let stored: (String,i64) = sqlx::query_as("SELECT a.aff_quota,l.frozen_until_us FROM user_affiliates a JOIN user_affiliate_ledger l ON a.user_id=l.user_id WHERE l.id='credit'").fetch_one(&db).await.unwrap();
    assert_eq!(stored, ("2.00000000".into(), 1));
}

#[tokio::test]
async fn affiliate_transfer_is_atomic_and_leaves_reserved_points() {
    let (_dir, app, db) = fixture().await;
    sqlx::query(
        "INSERT INTO affiliate_reward_settings VALUES('affiliate_transfer_validity_days','1')",
    )
    .execute(&db)
    .await
    .unwrap();
    let session = login(&app, "b").await;
    let transfer = || {
        api(
            &app,
            "POST",
            "user/aff/transfer",
            None,
            session["access_token"].as_str(),
        )
    };
    sqlx::query("INSERT INTO wallet_recharge_policy(singleton,affiliate_enabled) VALUES(1,1) ON CONFLICT(singleton) DO UPDATE SET affiliate_enabled=1").execute(&db).await.unwrap();
    sqlx::query("INSERT INTO user_affiliates(user_id,aff_code,aff_quota,aff_frozen_quota,aff_history_quota,created_us,updated_us)
        VALUES('b','SYNTHETIC','1.25000000','3.00000000','5.25000000',1,1)").execute(&db).await.unwrap();
    sqlx::query("INSERT INTO user_affiliate_ledger(id,user_id,action,amount,frozen_until_us,reversed_amount,reserved_reversal_amount,created_us,updated_us)
        VALUES('earned','b','accrue','4.00000000',1,'1.00000000','0.50000000',1,1)").execute(&db).await.unwrap();
    sqlx::query("CREATE TRIGGER interrupt_transfer BEFORE INSERT ON user_affiliate_ledger WHEN NEW.action='transfer' BEGIN SELECT RAISE(ABORT,'fixture'); END")
        .execute(&db).await.unwrap();
    assert!(transfer().await.0 >= 500);
    let before:(String,String,i64,i64)=sqlx::query_as("SELECT w.bonus_balance,a.aff_quota,l.frozen_until_us,(SELECT count(*) FROM wallet_bonus_grants)
        FROM wallet_balances w JOIN user_affiliates a USING(user_id) JOIN user_affiliate_ledger l USING(user_id) WHERE l.id='earned'").fetch_one(&db).await.unwrap();
    assert_eq!(before, ("0.00000000".into(), "1.25000000".into(), 1, 0));
    sqlx::query("DROP TRIGGER interrupt_transfer")
        .execute(&db)
        .await
        .unwrap();
    let (one, two) = tokio::join!(transfer(), transfer());
    let (done, empty) = if one.0 == 200 { (one, two) } else { (two, one) };
    assert_eq!((done.0, empty.0), (200, 400));
    assert_eq!(done.1["data"]["transferred_quota"].as_f64(), Some(3.75));
    assert_eq!(done.1["data"]["balance"].as_f64(), Some(3.75));
    assert_eq!(empty.1["reason"], "AFFILIATE_QUOTA_EMPTY");
    let after:(String,String,String,String,i64)=sqlx::query_as("SELECT l.aff_quota_after,l.balance_after,l.aff_frozen_quota_after,l.aff_history_quota_after,
        (SELECT count(*) FROM wallet_bonus_grants WHERE source_type='affiliate_transfer' AND id=source_id AND expires_at_us IS NULL)
        FROM user_affiliate_ledger l WHERE action='transfer'").fetch_one(&db).await.unwrap();
    assert_eq!(
        after,
        (
            "0.50000000".into(),
            "3.75000000".into(),
            "0.00000000".into(),
            "5.25000000".into(),
            1
        )
    );
    let event: (String, String, String) = sqlx::query_as(
        "SELECT action,source_id,notes FROM local_bonus_point_events WHERE user_id='b'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(
        event,
        (
            "bonus".into(),
            "b".into(),
            "affiliate quota transfer".into()
        )
    );
}

#[tokio::test]
async fn custom_affiliate_settings_preserve_field_order_batch_and_reset() {
    let admin = uuid::Uuid::new_v4().to_string();
    let user = uuid::Uuid::new_v4().to_string();
    let (_dir, app, db) = fixture_with_ids(&admin, &user).await;
    let session = login(&app, &admin).await;
    let jwt = session["access_token"].as_str();
    let path = format!("admin/affiliates/users/{user}");
    let batch = "admin/affiliates/users/batch-rate";
    sqlx::query("UPDATE user_directory_profiles SET notes='SyntheticLookup' WHERE user_id=?")
        .bind(&user)
        .execute(&db)
        .await
        .unwrap();
    let (_, lookup) = api(
        &app,
        "GET",
        "admin/affiliates/users/lookup?q=syntheticlookup",
        None,
        jwt,
    )
    .await;
    let candidate = &lookup["data"][0];
    assert_eq!(candidate["id"], user);
    assert_eq!(candidate.as_object().unwrap().len(), 3);
    let edit = |v| api(&app, "PUT", &path, Some(v), jwt);
    assert_eq!(
        edit(json!({"aff_code":"  custom-09 ","aff_rebate_rate_percent":101}))
            .await
            .1["reason"],
        "INVALID_RATE"
    );
    let list = || api(&app, "GET", "admin/affiliates/users", None, jwt);
    let data = list().await.1;
    assert_eq!(data["data"]["items"][0]["aff_code"], "CUSTOM-09");
    assert!(
        data["data"]["items"][0]
            .get("aff_rebate_rate_percent")
            .is_none()
    );
    assert_eq!(edit(json!({"aff_rebate_rate_percent":12.345})).await.0, 200);
    let conflict = api(
        &app,
        "PUT",
        &format!("admin/affiliates/users/{admin}"),
        Some(json!({"aff_code":"custom-09"})),
        jwt,
    )
    .await;
    assert_eq!(
        (conflict.0, conflict.1["reason"].as_str()),
        (409, Some("AFFILIATE_CODE_TAKEN"))
    );
    let missing = uuid::Uuid::new_v4().to_string();
    assert_eq!(
        api(
            &app,
            "POST",
            batch,
            Some(json!({"user_ids":[user,missing],"clear":true})),
            jwt
        )
        .await
        .0,
        500
    );
    assert_eq!(
        list().await.1["data"]["items"][0]["aff_rebate_rate_percent"].as_f64(),
        Some(12.35)
    );
    assert_eq!(
        api(
            &app,
            "POST",
            batch,
            Some(json!({"user_ids":[user,user,""],"clear":true})),
            jwt
        )
        .await
        .1["data"]["affected"],
        3
    );
    assert_eq!(api(&app, "DELETE", &path, None, jwt).await.0, 200);
    assert_eq!(list().await.1["data"]["total"], 0);
    let (code, n): (String, i64) = sqlx::query_as(
        "SELECT aff_code,aff_code_regeneration_count FROM user_affiliates WHERE user_id=?",
    )
    .bind(user)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!((code.len(), n), (12, 0));
}

#[cfg(feature = "legacy-postgres")]
#[tokio::test]
async fn rebate_records_include_archived_orders_and_both_historical_recipients() {
    let inviter = uuid::Uuid::new_v4().to_string();
    let invitee = uuid::Uuid::new_v4().to_string();
    let (dir, app, db) = fixture_with_ids(&inviter, &invitee).await;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let admin = login(&app, &inviter).await;
    let jwt = admin["access_token"].as_str();
    let user = login(&app, &invitee).await;
    let root = "admin/affiliates/rebates";
    assert_eq!(
        api(&app, "GET", root, None, user["access_token"].as_str())
            .await
            .0,
        403
    );
    let mut tx = db.begin().await.unwrap();
    sqlx::query("INSERT INTO user_affiliates(user_id,aff_code,inviter_id,created_us,updated_us) VALUES(?,'SAMPLE',?,1,1)")
        .bind(&invitee).bind(&inviter).execute(&mut *tx).await.unwrap();
    let orders = [
        uuid::Uuid::new_v4().to_string(),
        uuid::Uuid::new_v4().to_string(),
    ];
    for (n, id) in orders.iter().enumerate() {
        let price = if n == 0 {
            "900000000000.00000001"
        } else {
            "900000000000.00000002"
        }
        .parse::<serde_json::Number>()
        .unwrap();
        let doc = json!({"id":id,"user_id":invitee,"out_trade_no":format!("synthetic-{n}"),"status":"COMPLETED",
            "order_type":"balance","payment_type":"card","amount":price,"pay_amount":if n==0{45}else{5},
            "__archive_v1":{"source":"synthetic"}});
        store
            .import_payment_history_record(&mut tx, "order", &doc, 1, (n == 1).then_some(99))
            .await
            .unwrap();
        sqlx::query("INSERT INTO user_affiliate_ledger(id,user_id,source_user_id,source_order_id,action,amount,reserved_reversal_amount,reversed_amount,created_us,updated_us)
            VALUES(?,?,?,?,'accrue','4.00000000','0.25000000',?,1,1)")
            .bind(format!("r{n}")).bind(if n==0{&inviter}else{&invitee}).bind(&invitee).bind(id)
            .bind(if n==0{"1.00000000"}else{"5.00000000"}).execute(&mut *tx).await.unwrap();
    }
    tx.commit().await.unwrap();
    for (field, expected) in [
        ("order_amount", 1),
        ("pay_amount", 0),
        ("net_rebate_points", 0),
        ("reversed_points", 1),
    ] {
        let path = format!("{root}?search=SYNTHETIC&sort_by={field}&sort_order=desc&page_size=1");
        let (status, page) = api(&app, "GET", &path, None, jwt).await;
        assert_eq!(status, 200);
        assert_eq!(page["data"]["total"], 2);
        let row = &page["data"]["items"][0];
        assert_eq!(row["order_id"], orders[expected]);
        assert_eq!(
            row["rebate_recipient"],
            if expected == 1 { "invitee" } else { "inviter" }
        );
        assert_eq!(row["reserved_reversal_points"].as_f64(), Some(0.25));
        assert_eq!(
            row["net_rebate_points"].as_f64(),
            Some(if expected == 1 { 0.0 } else { 3.0 })
        );
        assert!(row.get("__archive_v1").is_none());
    }
}

#[tokio::test]
async fn optional_invites_work_without_rewards_and_earn_nothing() {
    let (_dir, app, db) = native_fixture().await;
    let owner = login(&app, "a").await;
    let member = login(&app, "b").await;
    let owner = owner["access_token"].as_str();
    let member = member["access_token"].as_str();
    let (status, profile) = api(&app, "GET", "user/aff", None, owner).await;
    assert_eq!(status, 200);
    let code = profile["data"]["aff_code"].as_str().unwrap();
    assert_eq!(code.len(), 12);
    let (status, bound) = api(
        &app,
        "POST",
        "user/aff/bind",
        Some(json!({"aff_code":code})),
        member,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(bound["data"]["binding"]["inviter_reward"]["applied"], false);
    assert_eq!(bound["data"]["binding"]["invitee_reward"]["applied"], false);
    let (_, profile) = api(&app, "GET", "user/aff", None, owner).await;
    assert_eq!(profile["data"]["aff_count"], 1);
    assert_eq!(profile["data"]["invitees"][0]["user_id"], "b");
    let credits: i64 = sqlx::query_scalar("SELECT count(*) FROM affiliate_wallet_credits")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(credits, 0);
}

#[tokio::test]
async fn admin_inviter_changes_preserve_earned_credit_and_prevent_double_rewards() {
    let first = uuid::Uuid::now_v7().to_string();
    let child = uuid::Uuid::now_v7().to_string();
    let next = uuid::Uuid::now_v7().to_string();
    let (_dir, app, db) = fixture_with_installation(&first, &child, true).await;
    let admin = login(&app, &first).await;
    let member = login(&app, &child).await;
    let jwt = admin["access_token"].as_str();
    let member = member["access_token"].as_str();
    sqlx::query("INSERT INTO users(id,email,username,password_hash,role) VALUES(?,'parent@example.test','Parent','unused','user')")
       .bind(&next).execute(&db).await.unwrap();
    let path = format!("admin/users/{child}/inviter");
    let payload = json!({"expected_inviter_id":null,"inviter_id":next});
    assert_eq!(
        api(&app, "PUT", &path, Some(payload.clone()), None).await.0,
        401
    );
    assert_eq!(api(&app, "PUT", &path, Some(payload), member).await.0, 403);
    let modify = |body: Value| api(&app, "PUT", &path, Some(body), jwt);
    for bad in [
        json!({}),
        json!({"expected_inviter_id":null}),
        json!({"inviter_id":null}),
        json!({"expected_inviter_id":null,"inviter_id":child}),
        json!({"expected_inviter_id":null,"inviter_id":"missing"}),
    ] {
        assert_eq!(modify(bad).await.0, 400);
    }
    let settings = json!({"affiliate_rebate_rate":10,"affiliate_rebate_per_invitee_cap":2.50,
        "affiliate_inviter_binding_reward_points":2,"affiliate_invitee_binding_reward_points":1});
    assert_eq!(
        api(&app, "PUT", "admin/settings", Some(settings), jwt)
            .await
            .0,
        200
    );
    let (_, parent) = api(&app, "GET", "user/aff", None, jwt).await;
    let code = &parent["data"]["aff_code"];
    let bind = || {
        api(
            &app,
            "POST",
            "user/aff/bind",
            Some(json!({"aff_code":code})),
            member,
        )
    };
    assert_eq!(bind().await.0, 200);
    let balance_path = format!("admin/users/{child}/balance");
    let deposit = |points: i32| {
        api(
            &app,
            "POST",
            &balance_path,
            Some(json!({"operation":"add","balance_type":"recharge","balance":points})),
            jwt,
        )
    };
    assert_eq!(deposit(10).await.0, 200);
    let swap = || modify(json!({"expected_inviter_id":first,"inviter_id":next}));
    let reverse = format!("admin/users/{first}/inviter");
    let (_, cycle) = api(
        &app,
        "PUT",
        &reverse,
        Some(json!({"expected_inviter_id":null,"inviter_id":child})),
        jwt,
    )
    .await;
    assert_eq!(cycle["reason"], "AFFILIATE_INVITE_CYCLE");
    let fields = async || {
        let list = api(&app, "GET", "admin/users", None, jwt).await.1;
        list["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|u| u["id"] == child)
            .unwrap()["inviter"]
            .clone()
    };
    assert_eq!(fields().await["id"], first);
    sqlx::query("CREATE TRIGGER fail_inviter BEFORE UPDATE OF aff_count ON user_affiliates BEGIN SELECT RAISE(ABORT,'fixture'); END")
        .execute(&db).await.unwrap();
    assert!(swap().await.0 >= 500);
    assert_eq!(fields().await["id"], first);
    sqlx::query("DROP TRIGGER fail_inviter")
        .execute(&db)
        .await
        .unwrap();
    let (x, y) = tokio::join!(swap(), swap());
    assert_eq!((x.0, y.0), (200, 200));
    assert_ne!(x.1["data"]["changed"], y.1["data"]["changed"]);
    assert_eq!(fields().await["email"], "parent@example.test");
    let stale = modify(json!({"expected_inviter_id":first,"inviter_id":null})).await;
    assert_eq!(stale.0, 409);
    assert_eq!(stale.1["reason"], "AFFILIATE_INVITER_CHANGED");
    assert_eq!(bind().await.0, 409);
    assert_eq!(deposit(20).await.0, 200);
    let page = api(&app, "GET", "admin/affiliates/rebates", None, jwt)
        .await
        .1;
    let entries = page["data"]["items"].as_array().unwrap();
    assert_eq!(entries.len(), 2);
    assert!(
        entries
            .iter()
            .any(|r| r["inviter_id"] == first && r["rebate_amount"].as_f64() == Some(1.0))
    );
    assert!(
        entries
            .iter()
            .any(|r| r["inviter_id"] == next && r["rebate_amount"].as_f64() == Some(1.5))
    );
    let counts = async || {
        sqlx::query_as::<_, (i64, i64, i64)>(
            "SELECT (SELECT aff_count FROM user_affiliates WHERE user_id=?),
                (SELECT aff_count FROM user_affiliates WHERE user_id=?),
                (SELECT count(*) FROM affiliate_wallet_credits)",
        )
        .bind(&first)
        .bind(&next)
        .fetch_one(&db)
        .await
        .unwrap()
    };
    assert_eq!(counts().await, (0, 1, 2));
    assert_eq!(
        modify(json!({"expected_inviter_id":next,"inviter_id":null}))
            .await
            .0,
        200
    );
    assert!(fields().await.is_null());
    assert_eq!(counts().await, (0, 0, 2));
    let (_, detail) = api(&app, "GET", "user/aff", None, member).await;
    assert_eq!(
        detail["data"]["invitee_binding_reward_points"].as_f64(),
        Some(0.0)
    );
    let (status, rebind) = bind().await;
    assert_eq!(status, 200);
    assert_eq!(
        rebind["data"]["binding"]["invitee_reward"]["applied"],
        false
    );
    assert_eq!(counts().await, (1, 0, 2));
    // Rebinding does not reset the invitee's lifetime net cap.
    assert_eq!(deposit(30).await.0, 200);
    assert_eq!(
        api(&app, "GET", "admin/affiliates/rebates", None, jwt)
            .await
            .1["data"]["total"],
        2
    );
}

#[tokio::test]
async fn inviter_lookup_is_admin_only_and_rechecks_availability_on_write() {
    let admin = uuid::Uuid::now_v7().to_string();
    let child = uuid::Uuid::now_v7().to_string();
    let candidate = uuid::Uuid::now_v7().to_string();
    let (_dir, app, db) = fixture_with_installation(&admin, &child, true).await;
    let staff = login(&app, &admin).await;
    let member = login(&app, &child).await;
    let jwt = staff["access_token"].as_str();
    sqlx::query(
        "INSERT INTO users(id,email,username,password_hash,role)
                 VALUES(?,'sponsor@example.test','Invite+Parent','unused','user')",
    )
    .bind(&candidate)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO user_affiliates(user_id,aff_code,created_us,updated_us) VALUES(?,'MANAGE2026',1,1)")
        .bind(&candidate).execute(&db).await.unwrap();
    let root = "admin/affiliates/users/lookup?purpose=inviter&q=";
    let path = format!("admin/users/{child}/inviter");
    assert_eq!(
        api(
            &app,
            "GET",
            &format!("{root}manage2026"),
            None,
            member["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    for query in [
        "manage2026",
        "sponsor%40example",
        "invite%2Bparent",
        candidate.as_str(),
    ] {
        let (status, found) = api(&app, "GET", &format!("{root}{query}"), None, jwt).await;
        assert_eq!(status, 200);
        assert_eq!(
            found["data"],
            json!([{"id":candidate,"email":"sponsor@example.test","username":"Invite+Parent"}])
        );
    }
    let link = || {
        api(
            &app,
            "PUT",
            &path,
            Some(json!({"expected_inviter_id":null,"inviter_id":candidate})),
            jwt,
        )
    };
    for (status, deleted) in [("disabled", None), ("active", Some("2026-01-01T00:00:00Z"))] {
        sqlx::query("UPDATE users SET status=?,deleted_at=? WHERE id=?")
            .bind(status)
            .bind(deleted)
            .bind(&candidate)
            .execute(&db)
            .await
            .unwrap();
        let (_, found) = api(&app, "GET", &format!("{root}manage2026"), None, jwt).await;
        assert_eq!(found["data"], json!([]));
        let (status, denied) = link().await;
        assert_eq!(status, 400);
        assert_eq!(denied["reason"], "AFFILIATE_INVITER_UNAVAILABLE");
    }
    sqlx::query("UPDATE users SET deleted_at=NULL WHERE id=?")
        .bind(&candidate)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(link().await.0, 200);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM affiliate_wallet_credits")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    sqlx::query("UPDATE users SET deleted_at='2026-01-01T00:00:00Z' WHERE id=?")
        .bind(&candidate)
        .execute(&db)
        .await
        .unwrap();
    let (_, page) = api(
        &app,
        "GET",
        &format!("admin/users?search={child}"),
        None,
        jwt,
    )
    .await;
    assert_eq!(page["data"]["items"][0]["inviter"]["archived"], true);
    assert_eq!(
        api(
            &app,
            "PUT",
            &path,
            Some(json!({"expected_inviter_id":candidate,"inviter_id":null})),
            jwt
        )
        .await
        .0,
        200
    );
    let (_, profile) = api(
        &app,
        "GET",
        "user/aff",
        None,
        member["access_token"].as_str(),
    )
    .await;
    assert_eq!(profile["data"]["can_bind_inviter"], true);
}

#[tokio::test]
async fn invitees_page_by_person_before_ledger_join_with_stable_ties() {
    let (_dir, app, db) = fixture().await;
    let session = login(&app, "b").await;
    let other = login(&app, "a").await;
    let token = session["access_token"].as_str();
    let path = "user/aff?page=2&page_size=10";
    assert_eq!(api(&app, "GET", path, None, None).await.0, 401);
    sqlx::raw_sql(
        "INSERT OR IGNORE INTO wallet_recharge_policy(singleton) VALUES(1);
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<107)
         INSERT INTO users(id,email,password_hash,role)
         SELECT printf('inv-%03d',i),printf('person%03d@example.test',i),'unused','user' FROM n;
         INSERT INTO user_affiliates(user_id,aff_code,inviter_id,created_us,updated_us)
         SELECT id,upper(id),'b',1,1 FROM users WHERE id LIKE 'inv-%';
         INSERT INTO user_affiliate_ledger(id,user_id,action,amount,source_user_id,created_us,updated_us)
         VALUES('one','b','accrue','1.10000000','inv-011',1,1),('two','b','accrue','2.20000000','inv-011',1,1);",
    ).execute(&db).await.unwrap();
    let get = |path: &'static str| api(&app, "GET", path, None, token);
    let (status, old) = get("user/aff").await;
    assert_eq!(status, 200);
    assert_eq!(old["data"]["invitees"].as_array().unwrap().len(), 100);
    assert!(old["data"].get("invitees_pagination").is_none());
    let (status, res) = get(path).await;
    assert_eq!(status, 200);
    assert_eq!(
        res["data"]["invitees_pagination"],
        json!({"page":2,"page_size":10,"total":107})
    );
    let rows = res["data"]["invitees"].as_array().unwrap();
    assert_eq!(rows.len(), 10);
    assert_eq!(rows[0]["user_id"], "inv-011");
    assert_eq!(rows[0]["email"], "p***@e***.test");
    assert_eq!(rows[0]["total_rebate"].as_f64(), Some(3.3));
    assert_eq!(rows[9]["user_id"], "inv-020");
    let last = get("user/aff?page=999&page_size=200").await.1;
    assert_eq!(
        last["data"]["invitees_pagination"],
        json!({"page":2,"page_size":100,"total":107})
    );
    assert_eq!(last["data"]["invitees"].as_array().unwrap().len(), 7);
    assert_eq!(last["data"]["invitees"][0]["user_id"], "inv-101");
    let empty = api(&app, "GET", path, None, other["access_token"].as_str())
        .await
        .1;
    assert_eq!(empty["data"]["invitees"], json!([]));
    assert_eq!(
        empty["data"]["invitees_pagination"],
        json!({"page":1,"page_size":10,"total":0})
    );
}
