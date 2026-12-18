use super::*;

const PATH: &str = "admin/users";

fn input(email: &str) -> Value {
    json!({"email":email,"password":"synthetic-create-only", "username":"New user", "notes":"fixture note", "concurrency":3,"rpm_limit":17})
}

#[tokio::test]
async fn native_create_preserves_identity_wallet_source_and_initial_response() {
    let (_dir, app, db) = fixture().await;
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    for kind in ["bonus", "recharge"] {
        let email = format!("New-{kind}@example.test");
        let mut req = input(&email);
        req["balance"] = json!(1.125);
        req["balance_type"] = json!(kind);
        req["bonus_validity_days"] = json!(90);
        let (s, v) = api(&app, "POST", PATH, Some(req.clone()), jwt).await;
        assert_eq!(s, 200, "{v}");
        let u = &v["data"];
        let id = u["id"].as_str().unwrap();
        assert_eq!(uuid::Uuid::parse_str(id).unwrap().get_version_num(), 7);
        assert_eq!(
            (&u["email"], &u["role"], &u["notes"]),
            (&json!(email), &json!("user"), &json!("fixture note"))
        );
        assert_eq!(u["available_balance"].as_f64(), Some(1.125));
        assert_eq!(u["total_recharged"].as_f64(), Some(0.0));
        assert_eq!(u["balance_notify_enabled"], false);
        assert_eq!(u["balance_notify_threshold_type"], "");
        let identity: (String, String) =
            sqlx::query_as("SELECT user_id,source FROM email_login_identities WHERE subject=?")
                .bind(email.to_lowercase())
                .fetch_one(&db)
                .await
                .unwrap();
        assert_eq!(identity, (id.into(), "user_repo_create".into()));
        let (s, me) = request(
            &app,
            "login",
            Some(json!({"email":email,"password":"synthetic-create-only"})),
            None,
        )
        .await;
        assert_eq!(s, 200);
        assert_eq!(me["data"]["user"]["id"], id);
        let points = api(
            &app,
            "GET",
            &format!("{PATH}/point-changes?user_id={id}"),
            None,
            jwt,
        )
        .await
        .1;
        let row = &points["data"]["items"][0];
        assert_eq!(row["source_type"], "user_initial_balance");
        assert_eq!(row["source_id"], id);
        assert_eq!(row["point_type"], kind);
        let n:i64=sqlx::query_scalar("SELECT count(*) FROM wallet_bonus_grants WHERE user_id=? AND expires_at_us IS NULL AND source_type='user_initial_balance'").bind(id).fetch_one(&db).await.unwrap();
        assert_eq!(n, i64::from(kind == "bonus"));
        req["email"] = json!(email.to_uppercase());
        let (s, v) = api(&app, "POST", PATH, Some(req), jwt).await;
        assert_eq!(s, 409);
        assert_eq!(v["reason"], "EMAIL_EXISTS");
    }
    let counts:(i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM admin_wallet_events),(SELECT count(*) FROM admin_balance_adjustments)").fetch_one(&db).await.unwrap();
    assert_eq!(counts, (2, 0));
    // Omitting the balance is not equivalent to sending zero when the site has a default.
    sqlx::query("UPDATE user_creation_policy SET default_balance='3.12345678'")
        .execute(&db)
        .await
        .unwrap();
    let mut seeded = input("default@example.test");
    seeded["allowed_groups"] = json!(["00000000-0000-7000-8000-000000000001"]);
    let (s, row) = api(&app, "POST", PATH, Some(seeded.clone()), jwt).await;
    assert_eq!(s, 200);
    assert_eq!(row["data"]["bonus_balance"].to_string(), "3.12345678");
    assert_eq!(row["data"]["allowed_groups"], seeded["allowed_groups"]);
    seeded["balance"] = json!(0);
    seeded["email"] = json!("zero@example.test");
    let (s, row) = api(&app, "POST", PATH, Some(seeded), jwt).await;
    assert_eq!(s, 200);
    assert_eq!(row["data"]["available_balance"].as_f64(), Some(0.0));
}

#[tokio::test]
async fn creation_requires_admin_and_known_defaults_and_rolls_back_late_failures() {
    let (_dir, app, db) = fixture().await;
    let normal = login(&app, "b").await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let req = input("new@example.test");
    for (token, status) in [(None, 401), (normal["access_token"].as_str(), 403)] {
        assert_eq!(
            api(&app, "POST", PATH, Some(req.clone()), token).await.0,
            status
        );
    }
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,0)")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "POST", PATH, Some(req.clone()), jwt).await.0, 503);
    sqlx::query("DELETE FROM installation")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("CREATE TRIGGER fail_opening BEFORE INSERT ON admin_wallet_events BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    let mut funded = req.clone();
    funded["balance"] = json!(7);
    assert!(api(&app, "POST", PATH, Some(funded), jwt).await.0 >= 500);
    let counts:(i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM users),(SELECT count(*) FROM wallet_bonus_grants),(SELECT count(*) FROM email_login_identities)").fetch_one(&db).await.unwrap();
    assert_eq!(counts, (2, 0, 2));
    sqlx::query("DROP TRIGGER fail_opening")
        .execute(&db)
        .await
        .unwrap();
    let mut invalid = req.clone();
    invalid["allowed_groups"] = json!(["00000000-0000-4000-8000-000000000099"]);
    invalid["balance"] = json!(1);
    let (s, _) = api(&app, "POST", PATH, Some(invalid), jwt).await;
    assert_eq!(s, 500);
    let funds:(i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM admin_wallet_events),(SELECT count(*) FROM wallet_bonus_grants),(SELECT count(*) FROM user_creation_audit)").fetch_one(&db).await.unwrap();
    assert_eq!(funds, (0, 0, 0));
    let (s, v) = api(&app, "POST", PATH, Some(req), jwt).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["data"]["available_balance"].as_f64(), Some(0.0));
}

#[tokio::test]
async fn migrated_create_requires_matching_sources_and_a_supported_subscription_policy() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    let req = input("after-import@example.test");
    sqlx::raw_sql("INSERT INTO installation(singleton) VALUES(1); INSERT INTO legacy_usage_manifest(singleton,source_id,records,tokens,base_e10,paid_e10) VALUES(1,'old',0,'0','0','0'); INSERT INTO legacy_email_identity_manifest(singleton,source_id,source_rows) VALUES(1,'old',0);").execute(&db).await.unwrap();
    sqlx::query("INSERT INTO legacy_user_creation_defaults(singleton,source_id,balance_origin,default_balance,subscriptions) VALUES(1,'other','pg','2.12345678','[]')").execute(&db).await.unwrap();
    assert_eq!(
        api(&app, "POST", PATH, Some(req.clone()), token).await.0,
        503
    );
    sqlx::query("UPDATE legacy_user_creation_defaults SET source_id='old', subscriptions='[{\"group_id\":\"fixture\",\"validity_days\":30}]'").execute(&db).await.unwrap();
    assert_eq!(
        api(&app, "POST", PATH, Some(req.clone()), token).await.0,
        503
    );
    sqlx::query("UPDATE legacy_user_creation_defaults SET subscriptions='[]'")
        .execute(&db)
        .await
        .unwrap();
    let (s, v) = api(&app, "POST", PATH, Some(req), token).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["data"]["bonus_balance"].to_string(), "2.12345678");
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM user_creation_audit")
            .fetch_one(&db)
            .await
            .unwrap(),
        1
    );
}

#[tokio::test]
async fn creation_grants_in_source_order_and_isolates_skips_without_extending_or_recrediting() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    let gids = (1..=5)
        .map(|n| format!("90000000-0000-4000-8000-{n:012}"))
        .collect::<Vec<_>>();
    for (i, gid) in gids.iter().enumerate() {
        sqlx::query("INSERT INTO groups(id,name,platform,status,subscription_type) VALUES(?1,?1,?2,?3,'subscription')").bind(gid).bind(if i==4 {"gemini"} else {"openai"}).bind(if i==3 {"disabled"} else {"active"}).execute(&db).await.unwrap();
    }
    let plan = [(0, 4), (0, 90), (1, 3), (2, 5), (3, 7), (4, 36500)]
        .map(|(i, d)| json!({"group_id":gids[i],"validity_days":d}));
    sqlx::raw_sql("INSERT INTO installation(singleton) VALUES(1); INSERT INTO legacy_usage_manifest(singleton,source_id,records,tokens,base_e10,paid_e10) VALUES(1,'old',0,'0','0','0'); INSERT INTO legacy_email_identity_manifest(singleton,source_id,source_rows) VALUES(1,'old',0);").execute(&db).await.unwrap();
    sqlx::query("INSERT INTO legacy_user_creation_defaults VALUES(1,'old','pg','2.12345678',?)")
        .bind(json!(plan).to_string())
        .execute(&db)
        .await
        .unwrap();
    let (s, v) = api(
        &app,
        "POST",
        PATH,
        Some(input("with-plans@example.test")),
        token,
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let id = v["data"]["id"].as_str().unwrap();
    let results: Vec<String> = sqlx::query_scalar(
        "SELECT outcome FROM default_subscription_jobs WHERE user_id=? ORDER BY ordinal",
    )
    .bind(id)
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(
        results,
        [
            "direct",
            "reused",
            "pending",
            "platform_pending",
            "inactive_group",
            "missing_group"
        ]
    );
    let terms:Vec<(String,i64,i64)>=sqlx::query_as("SELECT group_id,starts_at_us,expires_at_us FROM user_subscriptions WHERE user_id=? ORDER BY group_id").bind(id).fetch_all(&db).await.unwrap();
    assert_eq!(terms.len(), 1);
    assert_eq!(terms[0].0, gids[0]);
    assert_eq!(terms[0].2 - terms[0].1, 4 * 86_400_000_000);
    assert!(!terms.iter().any(|row| row.0 == gids[4]));
    let blocker:(String,i64)=sqlx::query_as("SELECT s.group_id,p.expected_activation_us FROM pending_subscriptions p JOIN user_subscriptions s ON s.id=p.blocked_by WHERE p.user_id=? AND p.group_id=? AND p.status='PENDING'").bind(id).bind(&gids[1]).fetch_one(&db).await.unwrap();
    assert_eq!(blocker, (gids[0].clone(), terms[0].2));
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM admin_wallet_events WHERE user_id=?")
            .bind(id)
            .fetch_one(&db)
            .await
            .unwrap(),
        1
    );
}

#[tokio::test]
async fn late_grant_failure_rolls_back_only_that_item_and_recovery_keeps_owner_and_source() {
    let (dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    const A: &str = "aaaaaaaa-0000-4000-8000-000000000001";
    const B: &str = "bbbbbbbb-0000-4000-8000-000000000002";
    let plan =
        json!([{"group_id":A.to_uppercase(),"validity_days":2},{"group_id":B,"validity_days":3}]);
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE user_creation_policy SET subscriptions=?,default_balance='1.00000001'")
        .bind(plan.to_string())
        .execute(&db)
        .await
        .unwrap();
    for group in [A, B] {
        sqlx::query("INSERT INTO groups(platform,id,name,subscription_type) VALUES('openai',?1,?1,'subscription')")
            .bind(group)
            .execute(&db)
            .await
            .unwrap();
    }
    sqlx::raw_sql("CREATE TRIGGER reject_receipt BEFORE INSERT ON pending_subscriptions WHEN NEW.group_id LIKE 'aaaa%' BEGIN SELECT RAISE(ABORT,'fixture receipt'); END;").execute(&db).await.unwrap();
    let (status, first) = api(&app, "POST", PATH, Some(input("first@example.test")), token).await;
    assert_eq!(status, 200);
    let one = first["data"]["id"].as_str().unwrap();
    let outcomes = sqlx::query_scalar::<_, String>(
        "SELECT outcome FROM default_subscription_jobs WHERE user_id=? ORDER BY ordinal",
    )
    .bind(one)
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(outcomes, ["write_rejected", "direct"]);
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT group_id FROM user_subscriptions WHERE user_id=?")
            .bind(one)
            .fetch_all(&db)
            .await
            .unwrap(),
        [B]
    );
    sqlx::query("DROP TRIGGER reject_receipt")
        .execute(&db)
        .await
        .unwrap();
    let (status, second) = api(
        &app,
        "POST",
        PATH,
        Some(input("second@example.test")),
        token,
    )
    .await;
    assert_eq!(status, 200);
    let two = second["data"]["id"].as_str().unwrap();
    let source = sqlx::query_scalar::<_, String>(
        "SELECT source_id FROM pending_subscriptions WHERE user_id=? AND activation_mode='direct'",
    )
    .bind(two)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(source, format!("{two}:{}", A.to_uppercase()));
    // Simulate crash after committing the creation, before dispatching its remaining job.
    sqlx::query("INSERT INTO default_subscription_jobs(user_id,ordinal,group_id,validity_days) VALUES(?,2,?,45)").bind(two).bind(A.to_uppercase()).execute(&db).await.unwrap();
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let maintain = || async {
        easyapi::maintain_default_subscriptions(
            &store,
            chrono_tz::Asia::Shanghai,
            &mut String::new(),
        )
        .await
        .unwrap()
    };
    sqlx::query("UPDATE user_subscriptions SET status='suspended' WHERE user_id=? AND group_id=?")
        .bind(two)
        .bind(A)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE pending_subscriptions SET expected_activation_us=1 WHERE status='PENDING'")
        .execute(&db)
        .await
        .unwrap();
    maintain().await;
    let joined:(i64,i64)=sqlx::query_as("SELECT p.expected_activation_us,s.expires_at_us FROM pending_subscriptions p JOIN user_subscriptions s ON p.blocked_by=s.id WHERE p.status='PENDING' AND p.user_id=?").bind(two).fetch_one(&db).await.unwrap();
    assert_eq!(joined.0, joined.1);
    assert_eq!(
        sqlx::query_scalar::<_, String>(
            "SELECT outcome FROM default_subscription_jobs WHERE ordinal=2"
        )
        .fetch_one(&db)
        .await
        .unwrap(),
        "reused"
    );
    sqlx::query("UPDATE user_subscriptions SET expires_at_us=1 WHERE user_id=? AND group_id=?")
        .bind(two)
        .bind(A)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE groups SET status='disabled' WHERE id=?")
        .bind(B)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE pending_subscriptions SET expected_activation_us=1 WHERE status='PENDING'")
        .execute(&db)
        .await
        .unwrap();
    maintain().await;
    let delayed:(String,i64)=sqlx::query_as("SELECT last_error,expected_activation_us-updated_at_us FROM pending_subscriptions WHERE status='PENDING'").fetch_one(&db).await.unwrap();
    assert_eq!(
        delayed,
        (
            "target subscription group is unavailable".into(),
            300_000_000
        )
    );
    sqlx::query("UPDATE groups SET status='active' WHERE id=?")
        .bind(B)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE pending_subscriptions SET expected_activation_us=1 WHERE status='PENDING'")
        .execute(&db)
        .await
        .unwrap();
    tokio::join!(maintain(), maintain());
    maintain().await;
    let result:(String,i64,i64)=sqlx::query_as("SELECT s.user_id,s.expires_at_us-s.starts_at_us,s.starts_at_us-p.activated_at_us FROM user_subscriptions s JOIN pending_subscriptions p ON p.activated_subscription_id=s.id WHERE p.activation_mode='scheduled'").fetch_one(&db).await.unwrap();
    assert_eq!(result, (two.into(), 3 * 86_400_000_000, 0));
    let counts:(i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM pending_subscriptions),(SELECT count(*) FROM user_subscriptions),(SELECT count(*) FROM admin_wallet_events)").fetch_one(&db).await.unwrap();
    assert_eq!(counts, (3, 3, 2));
}
