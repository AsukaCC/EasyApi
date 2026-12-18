use super::*;

const USER: &str = "00000000-0000-4000-8000-000000000010";
const GROUP: &str = "00000000-0000-4000-8000-000000000020";

#[tokio::test]
async fn user_purge_is_atomic_revokes_access_and_keeps_other_owners() {
    let (_dir, app, db, operator) = profile_fixture().await;
    let jwt = operator["access_token"].as_str();
    let member = login(&app, USER).await;
    let token = member["access_token"].as_str();
    let path = format!("admin/users/{USER}");
    let delete = || api(&app, "DELETE", &path, None, jwt);
    assert_eq!(api(&app, "DELETE", &path, None, token).await.0, 403);
    sqlx::query("UPDATE panel_settings SET step_up_enabled=1")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(delete().await.1["code"], "STEP_UP_TOTP_NOT_ENABLED");
    sqlx::query("UPDATE panel_settings SET step_up_enabled=0")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE users SET role='admin' WHERE id=?")
        .bind(USER)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(delete().await.1["reason"], "ADMIN_DELETE_FORBIDDEN");
    sqlx::query("UPDATE users SET role='user' WHERE id=?")
        .bind(USER)
        .execute(&db)
        .await
        .unwrap();
    let renewed = login(&app, USER).await;
    let token = renewed["access_token"].as_str();
    assert_eq!(
        api(
            &app,
            "POST",
            "keys",
            Some(json!({"name":"purge fixture"})),
            token
        )
        .await
        .0,
        200
    );
    sqlx::query("INSERT INTO usage_cost_events(id,user_id,at_us,actual_cost) VALUES('owned',?,1,'1.25'),('retained','b',1,'1.25')")
        .bind(USER).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO legacy_wallet_history(id,user_id,action,amount,source_id,notes,created_at_us) VALUES('receipt',?,'credit','1.00000000','fixture','',1)")
        .bind(USER).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO legacy_wallet_idempotency(digest,transaction_id) VALUES(zeroblob(32),'receipt')").execute(&db).await.unwrap();
    sqlx::query("INSERT INTO payment_history_records(kind,id,parent,created_us,status,order_type,payment_type,email,name,trade_no,envelope) VALUES('order','fixture-order',?,1,'COMPLETED','balance','','','','',X'00')").bind(USER).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO user_affiliate_ledger(id,user_id,action,amount,source_user_id,source_order_id,created_us,updated_us) VALUES('rebate','b','accrue','1.00000000',?,'fixture-order',1,1)").bind(USER).execute(&db).await.unwrap();
    sqlx::query(
        "CREATE TRIGGER deny_purge BEFORE DELETE ON users BEGIN SELECT RAISE(ABORT,'fixture'); END",
    )
    .execute(&db)
    .await
    .unwrap();
    assert!((500..600).contains(&delete().await.0));
    let rolled_back:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM legacy_wallet_idempotency WHERE transaction_id='receipt') AND EXISTS(SELECT 1 FROM user_affiliate_ledger WHERE id='rebate' AND source_order_id='fixture-order')").fetch_one(&db).await.unwrap();
    assert!(rolled_back);
    assert_eq!(api(&app, "GET", "auth/me", None, token).await.0, 200);
    assert_eq!(
        api(&app, "GET", "keys", None, token).await.1["data"]["total"],
        1
    );
    sqlx::query("DROP TRIGGER deny_purge")
        .execute(&db)
        .await
        .unwrap();
    let (status, result) = delete().await;
    assert_eq!(status, 200, "{result}");
    assert_eq!(
        result["data"],
        json!({"message":"User permanently deleted successfully","mode":"permanently_deleted"})
    );
    assert_ne!(api(&app, "GET", "auth/me", None, token).await.0, 200);
    assert_eq!(delete().await.0, 404);
    assert_eq!(
        api(&app, "POST", &format!("{path}/restore"), None, jwt)
            .await
            .0,
        404
    );
    let retained: Vec<String> = sqlx::query_scalar("SELECT user_id FROM usage_cost_events")
        .fetch_all(&db)
        .await
        .unwrap();
    assert_eq!(retained, ["b"]);
    let refs:(Option<String>,Option<String>,String)=sqlx::query_as("SELECT source_user_id,source_order_id,amount FROM user_affiliate_ledger WHERE id='rebate' AND user_id='b'").fetch_one(&db).await.unwrap();
    assert_eq!(refs, (None, None, "1.00000000".to_owned()));
    let deleted: bool = sqlx::query_scalar(
        "SELECT NOT EXISTS(SELECT 1 FROM legacy_wallet_idempotency WHERE transaction_id='receipt')",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(deleted);
    assert!(login(&app, "b").await["access_token"].is_string());
}

#[tokio::test]
async fn replace_group_moves_each_live_owner_key_once_and_preserves_order() {
    let (_dir, app, db, admin) = profile_fixture().await;
    let reader = login(&app, "b").await;
    let path = format!("admin/users/{USER}/replace-group");
    let old = GROUP;
    let new = "00000000-0000-4000-8000-000000000021";
    let other = "00000000-0000-4000-8000-000000000022";
    for id in [old, new, other] {
        sqlx::query("INSERT INTO groups(platform,id,name,is_exclusive) VALUES('openai',?,?,1)")
            .bind(id)
            .bind(id)
            .execute(&db)
            .await
            .unwrap();
    }
    sqlx::query("INSERT INTO user_allowed_groups(user_id,group_id) VALUES(?,?)")
        .bind(USER)
        .bind(old)
        .execute(&db)
        .await
        .unwrap();
    for (id, owner, primary, ordered) in [
        ("first", USER, old, json!([old, new])),
        ("second", USER, other, json!([other, old])),
        ("unrelated", "b", old, json!([old])),
    ] {
        sqlx::query("INSERT INTO personal_keys(id,user_id,group_id,name,lookup,envelope,policy,ordered_groups,created_at,updated_at) VALUES(?,?,?,'fixture',randomblob(32),randomblob(41),'{}',?,'created','original')")
            .bind(id).bind(owner).bind(primary).bind(ordered.to_string()).execute(&db).await.unwrap();
    }
    let body = json!({"old_group_id":old,"new_group_id":new});
    let post = |data| {
        api(
            &app,
            "POST",
            &path,
            Some(data),
            admin["access_token"].as_str(),
        )
    };
    assert_eq!(
        api(
            &app,
            "POST",
            &path,
            Some(body.clone()),
            reader["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    assert_eq!(
        post(json!({"old_group_id":old,"new_group_id":old})).await.1["reason"],
        "SAME_GROUP"
    );
    for (status, exclusive, kind, reason) in [
        ("inactive", 1, "standard", "GROUP_NOT_ACTIVE"),
        ("active", 0, "standard", "GROUP_NOT_EXCLUSIVE"),
        ("active", 1, "subscription", "GROUP_IS_SUBSCRIPTION"),
    ] {
        sqlx::query("UPDATE groups SET status=?,is_exclusive=?,subscription_type=? WHERE id=?")
            .bind(status)
            .bind(exclusive)
            .bind(kind)
            .bind(new)
            .execute(&db)
            .await
            .unwrap();
        assert_eq!(post(body.clone()).await.1["reason"], reason);
    }
    sqlx::query("UPDATE groups SET subscription_type='standard' WHERE id=?")
        .bind(new)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("CREATE TRIGGER fail_revoke BEFORE DELETE ON user_allowed_groups BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    assert!((500..600).contains(&post(body.clone()).await.0));
    let grants = || {
        sqlx::query_scalar::<_, String>(
            "SELECT group_id FROM user_allowed_groups WHERE user_id=? ORDER BY group_id",
        )
        .bind(USER)
        .fetch_all(&db)
    };
    assert_eq!(grants().await.unwrap(), [old]);
    let changed: i64 =
        sqlx::query_scalar("SELECT count(*) FROM personal_keys WHERE updated_at!='original'")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(changed, 0);
    sqlx::query("DROP TRIGGER fail_revoke")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        post(body.clone()).await.1["data"],
        json!({"migrated_keys":2})
    );
    assert_eq!(post(body).await.1["data"], json!({"migrated_keys":0}));
    assert_eq!(grants().await.unwrap(), [new]);
    let keys: Vec<(String, String)> =
        sqlx::query_as("SELECT group_id,ordered_groups FROM personal_keys ORDER BY id")
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(
        keys,
        [
            (new.into(), json!([new, new]).to_string()),
            (other.into(), json!([other, new]).to_string()),
            (old.into(), json!([old]).to_string())
        ]
    );
}

async fn profile_fixture() -> (tempfile::TempDir, Router, sqlx::SqlitePool, Value) {
    let (dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO users(id,email,password_hash,role) SELECT ?,?,password_hash,'user' FROM users WHERE id='b'").bind(USER).bind(format!("{USER}@example.test")).execute(&db).await.unwrap();
    (dir, app, db, admin)
}

#[tokio::test]
async fn profile_form_edits_survive_reopen_without_replacing_wallet_or_unrelated_identity() {
    let (dir, app, db, admin) = profile_fixture().await;
    let path = format!("admin/users/{USER}");
    let jwt = admin["access_token"].as_str();
    let email = format!("{USER}@example.test");
    sqlx::query("INSERT INTO email_login_identities VALUES(?,?,'identity',NULL,'fixture'),('alias@example.test',?,'alias',NULL,'fixture')").bind(&email).bind(USER).bind(USER).execute(&db).await.unwrap();
    let initial = login(&app, USER).await;
    let own = initial["access_token"].as_str();
    sqlx::query("UPDATE wallet_balances SET recharge_balance='9.00000001' WHERE user_id=?")
        .bind(USER)
        .execute(&db)
        .await
        .unwrap();
    let put = |data| api(&app, "PUT", &path, Some(data), jwt);
    let full = json!({"email":email,"username":"editor","notes":"notes","role":"user","concurrency":9,"rpm_limit":18});
    assert_eq!(
        api(&app, "PUT", &path, Some(full.clone()), own).await.0,
        403
    );
    let (s, r) = put(full.clone()).await;
    assert_eq!(s, 200, "{r}");
    for k in [
        "email",
        "username",
        "notes",
        "role",
        "concurrency",
        "rpm_limit",
    ] {
        assert_eq!(r["data"][k], full[k]);
    }
    assert_eq!(api(&app, "GET", "auth/me", None, own).await.0, 200);
    assert_eq!(put(full).await.0, 200);
    assert_eq!(put(json!({"balance":999})).await.0, 200); // upstream ignores this DTO field; no wallet mutation
    let rows: Vec<i64> =
        sqlx::query_scalar("SELECT concurrency_delta FROM user_admin_edit_events WHERE user_id=?")
            .bind(USER)
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(rows, [4]);
    assert_eq!(
        put(json!({"email":"A@example.test","notes":"not committed"}))
            .await
            .1["reason"],
        "EMAIL_EXISTS"
    );
    sqlx::query("INSERT INTO email_login_identities VALUES('taken@example.test','b','taken',NULL,'fixture')").execute(&db).await.unwrap();
    assert_eq!(
        put(json!({"email":"Taken@example.test","concurrency":17,"allowed_groups":[]}))
            .await
            .1["reason"],
        "AUTH_IDENTITY_OWNERSHIP_CONFLICT"
    );
    assert_eq!(api(&app, "GET", "auth/me", None, own).await.0, 200);
    let secret = uuid::Uuid::now_v7().to_string();
    assert_eq!(
        put(json!({"email":"New@example.test","password":secret,"notes":"","rpm_limit":0}))
            .await
            .0,
        200
    );
    assert_ne!(api(&app, "GET", "auth/me", None, own).await.0, 200);
    let auth = |email, password| {
        api(
            &app,
            "POST",
            "auth/login",
            Some(json!({"email":email,"password":password})),
            None,
        )
    };
    assert_ne!(auth("New@example.test", "test-password-only").await.0, 200);
    assert_eq!(auth("new@example.test", secret.as_str()).await.0, 200);
    let owners: Vec<String> = sqlx::query_scalar(
        "SELECT subject FROM email_login_identities WHERE user_id=? ORDER BY subject",
    )
    .bind(USER)
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(owners, ["alias@example.test", "new@example.test"]);
    let reopened = easyapi::router(
        easyapi::Store::open(&dir.path().join("app.sqlite"))
            .await
            .unwrap(),
    );
    let v = api(&reopened, "GET", &path, None, jwt).await.1;
    assert_eq!(v["data"]["concurrency"], 9);
    assert_eq!(v["data"]["notes"], "");
    assert_eq!(v["data"]["rpm_limit"], 0);
    let funds: String =
        sqlx::query_scalar("SELECT recharge_balance FROM wallet_balances WHERE user_id=?")
            .bind(USER)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(funds, "9.00000001");
}

#[tokio::test]
async fn profile_role_and_status_changes_recheck_operator_and_roll_back_together() {
    let (_dir, app, db, admin) = profile_fixture().await;
    let path = format!("admin/users/{USER}");
    let jwt = admin["access_token"].as_str();
    let put = |data| api(&app, "PUT", &path, Some(data), jwt);
    sqlx::query("UPDATE panel_settings SET step_up_enabled=1")
        .execute(&db)
        .await
        .unwrap();
    let (s, r) = put(json!({"role":"admin","notes":"no"})).await;
    assert_eq!(
        (s, r["code"].as_str()),
        (403, Some("STEP_UP_TOTP_NOT_ENABLED"))
    );
    sqlx::query("UPDATE panel_settings SET step_up_enabled=0")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(put(json!({"role":"admin"})).await.0, 200);
    let target = login(&app, USER).await;
    assert_eq!(
        api(
            &app,
            "PUT",
            &path,
            Some(json!({"role":"user"})),
            target["access_token"].as_str()
        )
        .await
        .0,
        400
    );
    assert_eq!(
        put(json!({"role":"user","status":"disabled"})).await.1["reason"],
        "ADMIN_DISABLE_FORBIDDEN"
    );
    assert_eq!(put(json!({"role":"user"})).await.0, 200);
    assert_ne!(
        api(
            &app,
            "GET",
            "admin/users",
            None,
            target["access_token"].as_str()
        )
        .await
        .0,
        200
    );
    assert_eq!(put(json!({"status":"disabled"})).await.0, 200);
    assert_eq!(put(json!({"status":"active"})).await.0, 200);
    let roles: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT actor_id,old_role,new_role FROM user_admin_edit_events WHERE user_id=? ORDER BY id",
    )
    .bind(USER)
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(
        roles,
        [
            ("a".into(), "user".into(), "admin".into()),
            ("a".into(), "admin".into(), "user".into())
        ]
    );
    sqlx::query("UPDATE users SET deleted_at=updated_at WHERE id=?")
        .bind(USER)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(put(json!({"notes":"archived"})).await.0, 404);
}

#[tokio::test]
async fn level_rule_editor_lists_assignments_and_preserves_default_fallback() {
    let (_dir, app, db, admin) = profile_fixture().await;
    let reader = login(&app, "b").await;
    let admin_token = admin["access_token"].as_str();
    let reader_token = reader["access_token"].as_str();
    let custom_rule = "00000000-0000-7000-8000-000000000010";
    let tier = "00000000-0000-7000-8000-000000000011";
    sqlx::query(
        "INSERT INTO user_level_rules(id,name,window_days,enabled,is_default) VALUES(?,?,?,1,0)",
    )
    .bind(custom_rule)
    .bind("Last fourteen days")
    .bind(14_i64)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO user_level_tiers(id,rule_id,name,sort_order,min_spend,multiplier_units) VALUES(?,?,?,?,?,?)",
    )
    .bind(tier)
    .bind(custom_rule)
    .bind("Base")
    .bind(0_i64)
    .bind("0")
    .bind(9000_i64)
    .execute(&db)
    .await
    .unwrap();

    let (status, rules) = api(&app, "GET", "admin/users/level-rules", None, admin_token).await;
    assert_eq!(status, 200, "{rules}");
    let custom = rules["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == custom_rule)
        .unwrap();
    assert_eq!(custom["window_days"], 14);
    assert_eq!(custom["tiers"][0]["default_multiplier"], 0.9);
    assert_eq!(custom["tiers"][0]["min_spend"], 0);
    assert_eq!(custom["assigned_user_count"], 0);
    assert_eq!(custom["reference_count"], 0);

    let (status, current) = api(
        &app,
        "GET",
        "admin/users/00000000-0000-4000-8000-000000000010/level-rules",
        None,
        admin_token,
    )
    .await;
    assert_eq!(status, 200, "{current}");
    let default_id = current["data"][0]["id"].as_str().unwrap().to_owned();
    assert_ne!(default_id, custom_rule);

    let (status, assigned) = api(
        &app,
        "PUT",
        "admin/users/00000000-0000-4000-8000-000000000010/level-rules",
        Some(json!({"rule_ids":[custom_rule]})),
        admin_token,
    )
    .await;
    assert_eq!(status, 200, "{assigned}");
    assert_eq!(assigned["data"]["rule_ids"], json!([custom_rule]));
    let (status, current) = api(
        &app,
        "GET",
        "admin/users/00000000-0000-4000-8000-000000000010/level-rules",
        None,
        admin_token,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(current["data"][0]["id"], custom_rule);
    assert_eq!(current["data"][0]["assigned_user_count"], 0);
    assert_eq!(current["data"][0]["reference_count"], 0);

    sqlx::query("UPDATE user_level_rules SET enabled=0 WHERE id=?")
        .bind(custom_rule)
        .execute(&db)
        .await
        .unwrap();
    let (status, rejected) = api(
        &app,
        "PUT",
        "admin/users/00000000-0000-4000-8000-000000000010/level-rules",
        Some(json!({"rule_ids":[custom_rule]})),
        admin_token,
    )
    .await;
    assert_eq!(status, 409, "{rejected}");
    assert_eq!(rejected["reason"], "USER_LEVEL_RULE_DISABLED");

    sqlx::query("UPDATE user_level_rules SET enabled=1 WHERE id=?")
        .bind(custom_rule)
        .execute(&db)
        .await
        .unwrap();
    let (status, fallback) = api(
        &app,
        "PUT",
        "admin/users/00000000-0000-4000-8000-000000000010/level-rules",
        Some(json!({"rule_ids":[]})),
        admin_token,
    )
    .await;
    assert_eq!(status, 200, "{fallback}");
    assert_eq!(fallback["data"]["rule_ids"], json!([default_id]));
    assert_eq!(
        api(
            &app,
            "PUT",
            "admin/users/00000000-0000-4000-8000-000000000010/level-rules",
            Some(json!({"rule_ids":[custom_rule,default_id]})),
            admin_token,
        )
        .await
        .0,
        400
    );
    assert_eq!(
        api(&app, "GET", "admin/users/level-rules", None, reader_token)
            .await
            .0,
        403
    );
}

#[tokio::test]
async fn allowed_groups_missing_source_and_projection_fail_without_partial_writes() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let path = format!("admin/users/{USER}");
    let change = || {
        api(
            &app,
            "PUT",
            &path,
            Some(json!({"allowed_groups":[GROUP]})),
            admin["access_token"].as_str(),
        )
    };
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,0)")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO users(id,email,password_hash,role,updated_at) VALUES(?,'old@example.test','unused','user','original')").bind(USER).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO groups(platform,id,name,is_exclusive) VALUES('openai',?,'staff',1)")
        .bind(GROUP)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        change().await.1["reason"],
        "EMAIL_IDENTITY_SOURCE_INCOMPLETE"
    );
    sqlx::query("UPDATE installation SET native_dispatch=1")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("DELETE FROM user_directory_profiles WHERE user_id=?")
        .bind(USER)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(change().await.1["reason"], "USER_DIRECTORY_INCOMPLETE");
    let state:(String,i64,i64) = sqlx::query_as("SELECT updated_at,(SELECT count(*) FROM user_allowed_groups WHERE user_id=u.id),(SELECT count(*) FROM email_login_identities WHERE user_id=u.id) FROM users u WHERE id=?").bind(USER).fetch_one(&db).await.unwrap();
    assert_eq!(state, ("original".into(), 0, 0));
}

#[tokio::test]
async fn allowed_groups_replace_only_grants_and_change_existing_key_access() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let path = format!("admin/users/{USER}");
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO users(id,email,password_hash,role) SELECT ?,?,password_hash,'user' FROM users WHERE id='b'").bind(USER).bind(format!("{USER}@example.test")).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO groups(platform,id,name,is_exclusive) VALUES('openai',?,'private',1)")
        .bind(GROUP)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO user_group_overrides(user_id,group_id,rate_units,rpm_override) VALUES(?,?,1234,9)").bind(USER).bind(GROUP).execute(&db).await.unwrap();
    let normal = login(&app, USER).await;
    let owner = normal["access_token"].as_str();
    for (token, status) in [(None, 401), (owner, 403)] {
        assert_eq!(
            api(
                &app,
                "PUT",
                &path,
                Some(json!({"allowed_groups":[GROUP]})),
                token
            )
            .await
            .0,
            status
        );
    }
    let put = |body| api(&app, "PUT", &path, Some(body), jwt);
    let raw = json!([GROUP, "", GROUP]);
    let (s, receipt) = put(json!({"allowed_groups":raw})).await;
    assert_eq!(s, 200);
    assert_eq!(receipt["data"]["allowed_groups"], raw);
    assert!(receipt["data"].get("group_rates").is_none());
    let detail = || api(&app, "GET", &path, None, jwt);
    let original = detail().await.1["data"].clone();
    assert_eq!(original["allowed_groups"], json!([GROUP]));
    assert_eq!(original["group_rates"][GROUP], 0.1234);
    for body in [json!({}), json!({"allowed_groups":null})] {
        assert_eq!(
            put(body).await.1["data"]["updated_at"],
            original["updated_at"]
        );
    }
    let (_, new_key) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"grant-check","group_id":GROUP})),
        owner,
    )
    .await;
    let key = new_key["data"]["key"].as_str().unwrap();
    let quota = || async {
        let req = Request::get("/v1/usage")
            .header("x-api-key", key)
            .extension(axum::extract::ConnectInfo(
                "127.0.0.1:4000".parse::<std::net::SocketAddr>().unwrap(),
            ));
        let res = app
            .clone()
            .oneshot(req.body(Body::empty()).unwrap())
            .await
            .unwrap();
        (
            res.status().as_u16(),
            serde_json::from_slice::<Value>(&to_bytes(res.into_body(), 8192).await.unwrap())
                .unwrap(),
        )
    };
    assert_eq!(quota().await.0, 200);
    let empty = json!({"allowed_groups":[]});
    assert_eq!(
        put(json!({"allowed_groups":[],"role":"unknown"})).await.0,
        400
    );
    assert_eq!(put(json!({"allowed_groups":"invalid"})).await.0, 400);
    assert_eq!(
        put(json!({"allowed_groups":[],"group_rates":{}})).await.1["reason"],
        "USER_GROUP_RATE_DEPRECATED"
    );
    assert_eq!(
        put(json!({"allowed_groups":[uuid::Uuid::now_v7().to_string()]}))
            .await
            .0,
        500
    );
    let subject = format!("{USER}@example.test");
    sqlx::query("UPDATE email_login_identities SET user_id='a' WHERE subject=?")
        .bind(&subject)
        .execute(&db)
        .await
        .unwrap();
    let (s, e) = put(empty.clone()).await;
    assert_eq!(
        (s, e["reason"].as_str()),
        (409, Some("AUTH_IDENTITY_OWNERSHIP_CONFLICT"))
    );
    assert_eq!(detail().await.1["data"], original);
    sqlx::query("UPDATE email_login_identities SET user_id=?,verified_at=NULL WHERE subject=?")
        .bind(USER)
        .bind(&subject)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        put(empty.clone()).await.1["data"]["allowed_groups"],
        json!([])
    );
    assert!(detail().await.1["data"]["allowed_groups"].is_null());
    let (s, e) = quota().await;
    assert_eq!((s, e["code"].as_str()), (403, Some("GROUP_NOT_ALLOWED")));
    assert_eq!(put(json!({"allowed_groups":[GROUP]})).await.0, 200);
    assert_eq!(quota().await.0, 200);
    assert!(
        sqlx::query_scalar::<_, bool>(
            "SELECT verified_at IS NULL FROM email_login_identities WHERE subject=?"
        )
        .bind(subject)
        .fetch_one(&db)
        .await
        .unwrap()
    );
    sqlx::query("UPDATE users SET deleted_at=updated_at WHERE id=?")
        .bind(USER)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(put(empty).await.0, 404);
}
