use super::*;

#[tokio::test]
async fn last_used_ascending_puts_never_used_first_before_pagination() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,0);
        INSERT INTO legacy_usage_manifest(singleton,source_id,records,tokens,base_e10,paid_e10) VALUES(1,'source',1,'0','0','0');
        INSERT INTO legacy_group_override_manifest VALUES(1,'source',0);
        INSERT INTO legacy_usage_history(id,user_id,measured_us,raw_model,raw_kind,raw_stream,hide_old_test,doc) VALUES('fixture','a',1,'fixture',1,0,0,'{}');").execute(&db).await.unwrap();
    for (order, expected) in [("asc", ["b", "a"]), ("desc", ["a", "b"])] {
        for (i, id) in expected.iter().enumerate() {
            let path = format!(
                "admin/users?sort_by=last_used_at&sort_order={order}&page_size=1&page={}",
                i + 1
            );
            let (s, v) = api(&app, "GET", &path, None, admin["access_token"].as_str()).await;
            assert_eq!(s, 200);
            assert_eq!(v["data"]["items"][0]["id"].as_str(), Some(*id));
        }
    }
}

#[tokio::test]
async fn directory_attributes_match_all_before_count_and_pagination() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let left = uuid::Uuid::now_v7().to_string();
    let right = uuid::Uuid::now_v7().to_string();
    for (id, key) in [(&left, "org"), (&right, "team")] {
        sqlx::query("INSERT INTO user_attribute_definitions(id,key,name,type,created_us,updated_us) VALUES(?,?,?,'text',0,0)").bind(id).bind(key).bind(key).execute(&db).await.unwrap();
    }
    for (owner, attr, value) in [
        ("a", &left, "BÜRO_6"),
        ("a", &right, "north"),
        ("b", &left, "BÜRO_6"),
        ("b", &right, "south"),
    ] {
        sqlx::query("INSERT INTO user_attribute_values(id,user_id,attribute_id,value,created_us,updated_us) VALUES(?,?,?,?,0,0)").bind(uuid::Uuid::now_v7().to_string()).bind(owner).bind(attr).bind(value).execute(&db).await.unwrap();
    }
    for (query, count, ids) in [
        (
            format!("attr[{left}]=b%C3%BC_o%5C_6&attr[{right}]=ort&attr[{right}]=south"),
            1,
            vec!["a"],
        ),
        (format!("attr[{left}]=b%25o&role=user"), 1, vec!["b"]),
        (format!("attr[{right}]=absent"), 0, vec![]),
        (
            format!(
                "attr[{right}]=&attr[{right}]=north&attr[invalid]=bad&page_size=1&page=2&sort_by=id&sort_order=asc"
            ),
            2,
            vec!["b"],
        ),
    ] {
        let (s, v) = api(&app, "GET", &format!("admin/users?{query}"), None, jwt).await;
        assert_eq!(s, 200);
        assert_eq!(v["data"]["total"], count);
        assert_eq!(
            v["data"]["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|u| u["id"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ids
        );
    }
}

#[tokio::test]
async fn old_candidate_cannot_answer_attribute_queries_without_matching_snapshot() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,0);
        INSERT INTO legacy_usage_manifest(singleton,source_id,records,tokens,base_e10,paid_e10) VALUES(1,'source',0,'0','0','0');
        INSERT INTO legacy_group_override_manifest VALUES(1,'source',0);").execute(&db).await.unwrap();
    let query = format!("admin/users?attr[{}]=x", uuid::Uuid::now_v7());
    for (sql, status) in [
        (None, 503),
        (
            Some("INSERT INTO legacy_attribute_manifest VALUES(1,'other',0,0)"),
            503,
        ),
        (
            Some("UPDATE legacy_attribute_manifest SET source_id='source'"),
            200,
        ),
    ] {
        if let Some(sql) = sql {
            sqlx::query(sql).execute(&db).await.unwrap();
        }
        assert_eq!(api(&app, "GET", &query, None, jwt).await.0, status);
        assert_eq!(
            api(&app, "GET", "admin/user-attributes?enabled=true", None, jwt)
                .await
                .0,
            status
        );
        assert_eq!(api(&app, "GET", "admin/users", None, jwt).await.0, 200);
        assert_eq!(
            api(
                &app,
                "GET",
                &query.replace("users?", "users/archived?"),
                None,
                jwt
            )
            .await
            .0,
            200
        );
    }
}

#[tokio::test]
async fn directory_rates_follow_page_owner_not_email_group_status_or_subscription_flag() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO users(id,email,role,password_hash,deleted_at) VALUES('old','b@example.test','user','unused','2026-01-01T00:00:00Z'),('rpm','rpm@example.test','user','unused',NULL)").execute(&db).await.unwrap();
    sqlx::query("UPDATE users SET status='disabled' WHERE id='b'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO groups(platform,id,name,status,deleted_at) VALUES('openai','g1','live','active',NULL),('openai','g2','former','disabled',1)").execute(&db).await.unwrap();
    sqlx::query("INSERT INTO user_group_overrides(user_id,group_id,rate_units,rpm_override) VALUES('b','g1',0,NULL),('b','g2',1234,NULL),('old','g1',56789,0),('rpm','g1',NULL,0)").execute(&db).await.unwrap();
    for (path, id, rates) in [
        (
            "admin/users?search=b%40example.test&include_subscriptions=true",
            "b",
            Some(json!({"g1":0,"g2":0.1234})),
        ),
        (
            "admin/users?sort_by=id&sort_order=asc&page_size=1&page=2&include_subscriptions=false",
            "b",
            Some(json!({"g1":0,"g2":0.1234})),
        ),
        (
            "admin/users/archived?search=b%40example.test",
            "old",
            Some(json!({"g1":5.6789})),
        ),
        ("admin/users?search=rpm%40example.test", "rpm", None),
        ("admin/users?search=a%40example.test", "a", None),
    ] {
        let (status, v) = api(&app, "GET", path, None, jwt).await;
        assert_eq!(status, 200, "{path}");
        let items = v["data"]["items"].as_array().unwrap();
        assert_eq!(items.len(), 1, "{path}");
        assert_eq!(items[0]["id"], id);
        assert_eq!(items[0].get("group_rates"), rates.as_ref(), "{path}");
    }
}

#[tokio::test]
async fn directory_rates_require_a_consistent_history_source_even_for_empty_pages() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,0)")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_usage_manifest(singleton,source_id,records,tokens,base_e10,paid_e10) VALUES(1,'source-a',0,'0','0','0')").execute(&db).await.unwrap();
    for (change, expected) in [
        (None, 503),
        (
            Some("INSERT INTO legacy_group_override_manifest VALUES(1,'source-b',0)"),
            503,
        ),
        (
            Some("UPDATE legacy_group_override_manifest SET source_id='source-a'"),
            200,
        ),
        (Some("UPDATE installation SET native_dispatch=1"), 503),
        (Some("DELETE FROM legacy_usage_manifest"), 503),
        (Some("DELETE FROM legacy_group_override_manifest"), 200),
    ] {
        if let Some(sql) = change {
            sqlx::query(sql).execute(&db).await.unwrap();
        }
        for path in ["admin/users", "admin/users/archived"] {
            let (s, v) = api(&app, "GET", path, None, jwt).await;
            assert_eq!(s, expected, "{path}: {change:?}");
            if expected == 503 {
                assert_eq!(v["reason"], "USER_DIRECTORY_INCOMPLETE");
            }
        }
    }
}

#[tokio::test]
async fn user_detail_uses_id_visibility_and_distinct_enrichment() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let ordinary = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let id = uuid::Uuid::now_v7().to_string();
    let old = uuid::Uuid::now_v7().to_string();
    let current = format!("admin/users/{id}");
    let archived = format!("admin/users/{old}");
    assert_eq!(api(&app, "GET", &archived, None, None).await.0, 401);
    assert_eq!(
        api(
            &app,
            "GET",
            &archived,
            None,
            ordinary["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    assert_eq!(
        api(&app, "GET", "admin/users/not-a-uuid", None, jwt)
            .await
            .0,
        400
    );
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(&app, "GET", &archived, None, jwt).await.1["reason"],
        "USER_NOT_FOUND"
    );
    sqlx::query("INSERT INTO users(id,email,role,password_hash,deleted_at) VALUES(?,'shared@example.test','user','unused','2026-10-20T00:00:00Z'),(?,'shared@example.test','admin','unused',NULL)").bind(&old).bind(&id).execute(&db).await.unwrap();
    let group: String = sqlx::query_scalar("SELECT id FROM groups LIMIT 1")
        .fetch_one(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO user_group_overrides(user_id,group_id,rate_units,rpm_override) VALUES(?,?,0,17)").bind(&id).bind(&group).execute(&db).await.unwrap();
    sqlx::query("UPDATE wallet_balances SET bonus_balance='1.12345678' WHERE user_id=?")
        .bind(&old)
        .execute(&db)
        .await
        .unwrap();
    let (status, v) = api(&app, "GET", &current, None, jwt).await;
    assert_eq!(status, 200);
    assert_eq!(v["data"]["id"], id);
    assert_eq!(v["data"]["group_rates"], json!({group:0}));
    for suffix in [
        "",
        "?include_deleted=1",
        "?include_deleted=True",
        "?include_deleted=false&include_deleted=true",
    ] {
        let (s, v) = api(&app, "GET", &format!("{archived}{suffix}"), None, jwt).await;
        assert_eq!((s, v["reason"].as_str()), (404, Some("USER_NOT_FOUND")));
    }
    for (path, expected) in [(&current, &id), (&archived, &old)] {
        let (s, v) = api(
            &app,
            "GET",
            &format!("{path}?include_deleted=true"),
            None,
            jwt,
        )
        .await;
        let u = &v["data"];
        assert_eq!(s, 200);
        assert_eq!(u["id"].as_str(), Some(expected.as_str()));
        assert_eq!(u.get("last_used_at"), Some(&Value::Null));
        for k in [
            "password_hash",
            "totp_enabled",
            "current_concurrency",
            "group_rates",
            "subscriptions",
            "api_keys",
        ] {
            assert!(u.get(k).is_none(), "{k}");
        }
        if expected == &old {
            assert_eq!(u["bonus_balance"].to_string(), "1.12345678");
            assert!(u["deleted_at"].is_string());
        } else {
            assert!(u.get("deleted_at").is_none());
        }
    }
    sqlx::query("DELETE FROM user_directory_profiles WHERE user_id=?")
        .bind(&old)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "GET", &archived, None, jwt).await.0, 404);
    assert_eq!(
        api(
            &app,
            "GET",
            &format!("{archived}?include_deleted=true"),
            None,
            jwt
        )
        .await
        .0,
        503
    );
    sqlx::query("UPDATE installation SET native_dispatch=0")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "GET", &current, None, jwt).await.0, 503);
    assert_eq!(
        api(
            &app,
            "GET",
            &format!("{current}?include_deleted=true"),
            None,
            jwt
        )
        .await
        .0,
        200
    );
    sqlx::query("UPDATE users SET role='user' WHERE id='a'")
        .execute(&db)
        .await
        .unwrap();
    assert_ne!(api(&app, "GET", &current, None, jwt).await.0, 200);
}

#[tokio::test]
async fn restore_never_reissues_keys_sessions_or_verification_and_requires_known_ownership() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let admin = a["access_token"].as_str();
    let id = uuid::Uuid::now_v7().to_string();
    let email = format!("{id}@example.test");
    let path = format!("admin/users/{id}/restore");
    sqlx::query("INSERT INTO users(id,email,role,password_hash) SELECT ?,?,'user',password_hash FROM users WHERE id='b'").bind(&id).bind(&email).execute(&db).await.unwrap();
    let old = login(&app, &id).await;
    let group: String = sqlx::query_scalar("SELECT id FROM groups LIMIT 1")
        .fetch_one(&db)
        .await
        .unwrap();
    let (s, key) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"before archive","group_id":group})),
        old["access_token"].as_str(),
    )
    .await;
    assert_eq!(s, 200);
    let kid = key["data"]["id"].as_str().unwrap();
    assert_eq!(
        api(
            &app,
            "DELETE",
            &format!("keys/{kid}"),
            None,
            old["access_token"].as_str()
        )
        .await
        .0,
        200
    );
    sqlx::query("UPDATE users SET deleted_at=created_at WHERE id=?")
        .bind(&id)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,0)")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(&app, "POST", &path, None, admin).await.1["reason"],
        "EMAIL_IDENTITY_SOURCE_INCOMPLETE"
    );
    sqlx::query("UPDATE installation SET native_dispatch=1")
        .execute(&db)
        .await
        .unwrap();
    let seeded = sqlx::query("UPDATE email_login_identities SET identity_id='prior',source='legacy',verified_at=NULL WHERE subject=? AND user_id=?").bind(&email).bind(&id).execute(&db).await.unwrap();
    assert_eq!(seeded.rows_affected(), 1);
    // A readback failure at the end of the write must also undo all changes and the audit entry.
    sqlx::query("UPDATE user_directory_profiles SET notice_emails='[{}]' WHERE user_id=?")
        .bind(&id)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "POST", &path, None, admin).await.0, 503);
    assert_eq!(sqlx::query_as::<_,(bool,i64)>("SELECT deleted_at IS NOT NULL,(SELECT count(*) FROM user_restore_audit) FROM users WHERE id=?").bind(&id).fetch_one(&db).await.unwrap(),(true,0));
    sqlx::query("UPDATE user_directory_profiles SET notice_emails='[]' WHERE user_id=?")
        .bind(&id)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "POST", &path, None, admin).await.0, 200);
    assert_eq!(
        sqlx::query_as::<_, (bool, String)>(
            "SELECT verified_at IS NULL,identity_id FROM email_login_identities WHERE user_id=?"
        )
        .bind(&id)
        .fetch_one(&db)
        .await
        .unwrap(),
        (true, "prior".into())
    );
    assert_eq!(
        request(&app, "me", None, old["access_token"].as_str())
            .await
            .0,
        401
    );
    assert_eq!(
        request(
            &app,
            "refresh",
            Some(json!({"refresh_token":old["refresh_token"]})),
            None
        )
        .await
        .0,
        401
    );
    let new = login(&app, &id).await;
    assert_eq!(
        api(&app, "GET", "keys", None, new["access_token"].as_str())
            .await
            .1["data"]["total"],
        0
    );
    for domain in ["linuxdo", "oidc", "wechat", "dingtalk"] {
        let id = uuid::Uuid::now_v7().to_string();
        sqlx::query("INSERT INTO users(id,email,status,role,password_hash,deleted_at) VALUES(?,?,'disabled','user','unused','2026-01-01T00:00:00Z')").bind(&id).bind(format!("synthetic@{domain}-connect.invalid")).execute(&db).await.unwrap();
        assert_eq!(
            api(
                &app,
                "POST",
                &format!("admin/users/{id}/restore"),
                None,
                admin
            )
            .await
            .0,
            200
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM email_login_identities WHERE user_id=?"
            )
            .bind(&id)
            .fetch_one(&db)
            .await
            .unwrap(),
            0
        );
    }
}

#[tokio::test]
async fn restore_archived_user_is_atomic_and_preserves_disabled_wallet() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let ordinary = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let id = "01900000-1111-7000-8000-000000000001";
    let path = format!("admin/users/{id}/restore");
    assert_eq!(api(&app, "POST", &path, None, None).await.0, 401);
    assert_eq!(
        api(&app, "POST", &path, None, ordinary["access_token"].as_str())
            .await
            .0,
        403
    );
    assert_eq!(
        api(&app, "POST", "admin/users/invalid/restore", None, jwt)
            .await
            .0,
        400
    );
    let (status, v) = api(&app, "POST", &path, None, jwt).await;
    assert_eq!(
        (status, v["reason"].as_str()),
        (404, Some("USER_NOT_FOUND"))
    );
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO users(id,email,role,status,password_hash,deleted_at) VALUES(?,'b@example.test','user','disabled','unused','2025-06-10T00:00:00Z')").bind(id).execute(&db).await.unwrap();
    let group: String = sqlx::query_scalar("SELECT id FROM groups LIMIT 1")
        .fetch_one(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO user_group_overrides(user_id,group_id,rate_units) VALUES(?,?,7500)")
        .bind(id)
        .bind(&group)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE wallet_balances SET bonus_balance='1.00000001' WHERE user_id=?")
        .bind(id)
        .execute(&db)
        .await
        .unwrap();
    let (status, v) = api(&app, "POST", &path, None, jwt).await;
    assert_eq!((status, v["reason"].as_str()), (409, Some("EMAIL_EXISTS")));
    sqlx::query("UPDATE users SET email='Other@example.test' WHERE id=?")
        .bind(id)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO email_login_identities(subject,user_id,identity_id,source) VALUES('other@example.test','a','prior','legacy')").execute(&db).await.unwrap();
    let (status, v) = api(&app, "POST", &path, None, jwt).await;
    assert_eq!((status, v["reason"].as_str()), (409, Some("EMAIL_EXISTS")));
    assert!(
        sqlx::query_scalar::<_, bool>("SELECT deleted_at IS NOT NULL FROM users WHERE id=?")
            .bind(id)
            .fetch_one(&db)
            .await
            .unwrap()
    );
    sqlx::query("DELETE FROM email_login_identities WHERE subject='other@example.test'")
        .execute(&db)
        .await
        .unwrap();
    let (left, right) = tokio::join!(
        api(&app, "POST", &path, None, jwt),
        api(&app, "POST", &path, None, jwt)
    );
    let (ok, again) = if left.0 == 200 {
        (left, right)
    } else {
        (right, left)
    };
    assert_eq!(ok.0, 200, "{}", ok.1);
    let restored = &ok.1["data"];
    assert_eq!(restored["id"], id);
    assert_eq!(restored["status"], "disabled");
    assert_eq!(restored["bonus_balance"].to_string(), "1.00000001");
    assert!(restored.get("deleted_at").is_none() && restored.get("current_concurrency").is_none());
    assert!(restored.get("group_rates").is_none());
    let (status, current) = api(
        &app,
        "GET",
        "admin/users?search=other%40example.test",
        None,
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(current["data"]["total"], 1);
    assert_eq!(current["data"]["items"][0]["id"], id);
    assert_eq!(
        current["data"]["items"][0]["group_rates"],
        json!({group:0.75})
    );
    assert_eq!(
        (again.0, again.1["reason"].as_str()),
        (409, Some("USER_NOT_ARCHIVED"))
    );
    let record:(String,bool,String,i64)=sqlx::query_as("SELECT user_id,verified_at IS NOT NULL,source,(SELECT count(*) FROM user_restore_audit WHERE actor_id='a' AND user_id=?) FROM email_login_identities WHERE subject='other@example.test'").bind(id).fetch_one(&db).await.unwrap();
    assert_eq!(record, (id.into(), true, "admin_restore".into(), 1));
}

#[tokio::test]
async fn directory_sorts_before_pagination_without_rounding_money_or_timestamps() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE wallet_balances SET recharge_balance=CASE user_id WHEN 'a' THEN '999999999999.99999999' ELSE '999999999999.99999998' END").execute(&db).await.unwrap();
    sqlx::query("UPDATE users SET created_at=CASE id WHEN 'a' THEN '2025-06-10T01:00:00.000001+01:00' ELSE '2025-06-10T00:00:00.000002Z' END").execute(&db).await.unwrap();
    for (sort, first) in [("balance", "a"), ("created_at", "b")] {
        let (status, v) = api(
            &app,
            "GET",
            &format!("admin/users?sort_by={sort}&page_size=1"),
            None,
            jwt,
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(v["data"]["items"][0]["id"], first);
        assert_eq!(v["data"]["pages"], 2);
    }
    let note = "学".repeat(100);
    sqlx::query("UPDATE user_directory_profiles SET notes=? WHERE user_id='a'")
        .bind(&note)
        .execute(&db)
        .await
        .unwrap();
    let raw = form_urlencoded::Serializer::new(String::new())
        .append_pair("search", &format!("  {note}ignored "))
        .finish();
    let (_, v) = api(&app, "GET", &format!("admin/users?{raw}"), None, jwt).await;
    assert_eq!(v["data"]["total"], 1);
    assert_eq!(v["data"]["items"][0]["notes"], note);
    sqlx::query("DELETE FROM user_directory_profiles WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    let (status, v) = api(&app, "GET", "admin/users", None, jwt).await;
    assert_eq!(status, 503);
    assert_eq!(v["reason"], "USER_DIRECTORY_INCOMPLETE");
}

#[tokio::test]
async fn current_and_archived_directory_preserve_separate_wallets_and_permissions() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let ordinary = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    for path in ["admin/users", "admin/users/archived"] {
        assert_eq!(api(&app, "GET", path, None, None).await.0, 401);
        assert_eq!(
            api(&app, "GET", path, None, ordinary["access_token"].as_str())
                .await
                .0,
            403
        );
    }
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO users(id,email,username,password_hash,role,status,deleted_at) VALUES('old','b@example.test','old profile','unused','user','disabled','2025-06-10T00:00:00Z'),('stop','stop@example.test','stop','unused','user','disabled',NULL)").execute(&db).await.unwrap();
    sqlx::query("UPDATE wallet_balances SET recharge_balance='-3.25000001',bonus_balance='1.00000000' WHERE user_id='old'").execute(&db).await.unwrap();
    for (path, id, count) in [
        (
            "admin/users?search=b%40example.test&include_subscriptions=true",
            "b",
            1,
        ),
        ("admin/users?role=user&status=disabled", "stop", 1),
        ("admin/users/archived?search=B%40EXAMPLE.TEST", "old", 1),
        (
            "admin/users?sort_by=id&sort_order=asc&page=2&page_size=1",
            "b",
            3,
        ),
    ] {
        let (status, v) = api(&app, "GET", path, None, jwt).await;
        assert_eq!(status, 200, "{path}: {v}");
        let data = &v["data"];
        let u = &data["items"][0];
        assert_eq!(data["total"], count);
        assert_eq!(u["id"], id);
        assert!(u.get("password_hash").is_none() && u.get("totp_enabled").is_none());
        assert!(u["last_used_at"].is_null() && u.get("last_used_at").is_some());
        assert!(u.get("subscriptions").is_none());
        if id == "old" {
            assert_eq!(u["overdraft_amount"].to_string(), "2.25000001");
            assert_eq!(u["deleted_at"], "2025-06-10T00:00:00Z");
            assert!(u.get("current_concurrency").is_none());
        } else {
            assert!(u.get("deleted_at").is_none());
            assert_eq!(u["current_concurrency"], 0);
        }
    }
    let (_, v) = api(
        &app,
        "GET",
        "admin/users/archived?search=no_match",
        None,
        jwt,
    )
    .await;
    assert_eq!(
        v["data"],
        json!({"items":[],"total":0,"page":1,"page_size":20,"pages":1})
    );
    sqlx::query("UPDATE users SET role='user' WHERE id='a'")
        .execute(&db)
        .await
        .unwrap();
    assert_ne!(
        api(&app, "GET", "admin/users/archived", None, jwt).await.0,
        200
    );
}

const A: &str = "00000000-0000-4000-a000-000000000001";
const B: &str = "00000000-0000-4000-a000-000000000002";
const C: &str = "00000000-0000-4000-a000-000000000003";
const D: &str = "00000000-0000-4000-a000-000000000004";

#[tokio::test]
async fn directory_usage_sort_and_batch_stats_match_original_accounting_scope() {
    use chrono::TimeZone;
    let (_dir, app, db) = fixture_with_ids(A, B).await;
    let admin = login(&app, A).await;
    let jwt = admin["access_token"].as_str().unwrap();
    sqlx::raw_sql(
        "INSERT INTO installation(singleton,native_dispatch) VALUES(1,1);
         INSERT INTO groups(id,name,platform) VALUES
           ('anth','anth','anthropic'),('open','open','composite');
         INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES
           ('aa','anth','anthropic','apikey'),('oa','open','openai','apikey');
        ",
    )
    .execute(&db)
    .await
    .unwrap();

    for id in [C, D] {
        sqlx::query("INSERT INTO users(id,email,password_hash,role) VALUES(?,?,'fixture','user')")
            .bind(id)
            .bind(format!("{id}@example.test"))
            .execute(&db)
            .await
            .unwrap();
    }
    for (id, key) in [(A, "ka"), (B, "kb"), (C, "kc"), (D, "kd")] {
        sqlx::query("INSERT INTO personal_keys(id,user_id,name,lookup,envelope,policy,created_at,updated_at) VALUES(?,?,'fixture',randomblob(32),zeroblob(64),'{}','then','then')").bind(key).bind(id).execute(&db).await.unwrap();
    }
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
    let today_start = now
        .with_timezone(&chrono_tz::Asia::Shanghai)
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .unwrap();
    let today_start = chrono_tz::Asia::Shanghai
        .from_local_datetime(&today_start)
        .single()
        .unwrap()
        .timestamp_micros();
    let yesterday = today_start - 1_000_000;
    let today = today_start;
    for (id, user, key, account, group, measured_us, actual_cost) in [
        ("m-a-today", A, "ka", "aa", "anth", today, "1.00000000"),
        ("m-a-old", A, "ka", "oa", "open", yesterday, "0.25000000"),
        ("m-b-old", B, "kb", "oa", "anth", yesterday, "2.00000000"),
        (
            "expired",
            D,
            "kd",
            "oa",
            "open",
            today - 32 * 86_400_000_000,
            "100.00000000",
        ),
        ("pending", D, "kd", "oa", "open", today, "100.00000000"),
        ("m-c-today", C, "kc", "oa", "open", today, "1.50000000"),
        ("m-c-failed", C, "kc", "oa", "open", today, "0.00000000"),
    ] {
        sqlx::query("INSERT INTO message_calls(id,user_id,key_id,account_id,group_id,request_tag,payload_tag,explicit_id,model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,measured_us,input_tokens,output_tokens,base_cost,actual_cost) VALUES(?,?,?,?,?,randomblob(32),zeroblob(32),1,'fixture',100000000,10000,1,0,'UTC','0',?,?,?,?,?,?,?)")
            .bind(id)
            .bind(user)
            .bind(key)
            .bind(account)
            .bind(group)
            .bind(measured_us)
            .bind(if id == "pending" { "metered" } else { "settled" })
            .bind(measured_us)
            .bind(1_i64)
            .bind(1_i64)
            .bind("0.00000000")
            .bind(actual_cost)
            .execute(&db)
            .await
            .unwrap();
    }

    async fn page(app: &axum::Router, token: &str, sort: &str, page: i64) -> String {
        let (status, body) = api(
            app,
            "GET",
            &format!("admin/users?sort_by={sort}&sort_order=desc&page_size=1&page={page}"),
            None,
            Some(token),
        )
        .await;
        assert_eq!(status, 200, "{body}");
        body["data"]["items"][0]["id"].as_str().unwrap().to_owned()
    }

    assert_eq!(page(&app, jwt, "usage_total", 1).await, B);
    assert_eq!(page(&app, jwt, "usage_total", 2).await, C);
    assert_eq!(page(&app, jwt, "usage_total", 3).await, A);
    assert_eq!(page(&app, jwt, "usage_total", 4).await, D);
    assert_eq!(page(&app, jwt, "usage_today", 1).await, C);
    assert_eq!(page(&app, jwt, "usage_today", 2).await, A);
    assert_eq!(page(&app, jwt, "usage_today", 3).await, D);
    assert_eq!(page(&app, jwt, "usage_today", 4).await, B);
    assert_eq!(page(&app, jwt, "usage_openai_total", 1).await, C);
    assert_eq!(page(&app, jwt, "usage_openai_total", 2).await, A);
    assert_eq!(page(&app, jwt, "usage_anthropic_today", 1).await, A);
    assert_eq!(page(&app, jwt, "usage_anthropic_total", 1).await, B);
    assert_eq!(page(&app, jwt, "usage_openai_today", 1).await, C);

    let (status, body) = api(
        &app,
        "POST",
        "admin/dashboard/users-usage",
        Some(json!({"user_ids":[A,B,A,"00000000-0000-4000-8000-000000000099"]})),
        Some(jwt),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        body["data"]["stats"][A],
        json!({
            "user_id":A,
            "today_actual_cost":1,
            "total_actual_cost":1.25,
            "by_platform":[
                {"platform":"anthropic","today_actual_cost":1,"total_actual_cost":1},
                {"platform":"openai","today_actual_cost":0,"total_actual_cost":0.25}
            ]
        })
    );
    assert_eq!(body["data"]["stats"][B]["today_actual_cost"], 0);
    let missing = &body["data"]["stats"]["00000000-0000-4000-8000-000000000099"];
    assert_eq!(missing["total_actual_cost"], 0);
    assert!(missing.get("by_platform").is_none());

    let aliases = [
        A.to_ascii_uppercase(),
        A.replace('-', ""),
        format!("{{{A}}}"),
        "{0000-0000-0000-4000-A000-0000-0000-0001}".into(),
    ];
    let mut inputs = aliases.to_vec();
    inputs.push(A.into());
    let (s, v) = api(
        &app,
        "POST",
        "admin/dashboard/users-usage",
        Some(json!({"user_ids":inputs})),
        Some(jwt),
    )
    .await;
    assert_eq!(s, 200);
    let stats = &v["data"]["stats"];
    assert_eq!(stats.as_object().unwrap().len(), 5);
    assert_eq!(stats[A], body["data"]["stats"][A]);
    for alias in aliases {
        assert_eq!(
            stats[&alias],
            json!({"user_id":alias,"total_actual_cost":0,"today_actual_cost":0})
        );
    }
}

#[tokio::test]
async fn directory_usage_legacy_precision_and_platform_evidence() {
    let (_dir, app, db) = fixture_with_ids(A, B).await;
    let admin = login(&app, A).await;
    let jwt = admin["access_token"].as_str();
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,0);
        INSERT INTO legacy_usage_manifest(singleton,source_id,records,tokens,base_e10,paid_e10) VALUES(1,'src',2,'0','0','0');
        INSERT INTO legacy_group_override_manifest VALUES(1,'src',0);
        INSERT INTO groups(id,name,platform) VALUES ('g','composite','composite');
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES ('same-id','independent','openai','apikey');").execute(&db).await.unwrap();
    for (id, cost) in [(A, "9000000000.0000000002"), (B, "9000000000.0000000001")] {
        sqlx::query("INSERT INTO legacy_usage_history(id,user_id,group_id,measured_us,raw_model,raw_kind,raw_stream,hide_old_test,doc,source_account_platform) VALUES (?,?,'g',unixepoch()*1000000-1,'fixture',1,0,0,?,'anthropic')")
            .bind(id).bind(id).bind(format!(r#"{{"actual_cost":{cost},"account_id":"same-id"}}"#)).execute(&db).await.unwrap();
    }
    // All-platform amounts differ below f64 precision; both OpenAI totals are zero.
    for (sort, order, first) in [
        ("usage_total", "desc", A),
        ("usage_total", "asc", B),
        ("usage_openai_total", "desc", B),
        ("usage_openai_total", "asc", A),
    ] {
        let path = format!("admin/users?sort_by={sort}&sort_order={order}&page_size=1");
        let (s, v) = api(&app, "GET", &path, None, jwt).await;
        assert_eq!(s, 200, "{v}");
        assert_eq!(v["data"]["items"][0]["id"], first);
    }
    let batch = "admin/dashboard/users-usage";
    let (s, v) = api(&app, "POST", batch, Some(json!({"user_ids":[A,B]})), jwt).await;
    assert_eq!(s, 200, "{v}");
    let row = &v["data"]["stats"][A];
    assert_eq!(
        row["total_actual_cost"].to_string(),
        "9000000000.0000000002"
    );
    assert_eq!(row["by_platform"][0]["platform"], "anthropic");
    assert_eq!(
        row["by_platform"][0]["total_actual_cost"],
        row["total_actual_cost"]
    );

    sqlx::query("UPDATE legacy_usage_history SET source_account_platform=NULL WHERE user_id=?")
        .bind(A)
        .execute(&db)
        .await
        .unwrap();
    for (path, status) in [
        ("admin/users?sort_by=usage_total", 200),
        ("admin/users?sort_by=usage_anthropic_total", 503),
        ("admin/users?sort_by=usage_anthropic_total&role=user", 200),
    ] {
        assert_eq!(api(&app, "GET", path, None, jwt).await.0, status, "{path}");
    }
    for (id, status) in [(B, 200), (A, 503)] {
        assert_eq!(
            api(&app, "POST", batch, Some(json!({"user_ids":[id]})), jwt)
                .await
                .0,
            status
        );
    }
    sqlx::query("UPDATE legacy_usage_history SET source_account_platform='' WHERE user_id=?")
        .bind(A)
        .execute(&db)
        .await
        .unwrap();
    let (s, v) = api(&app, "POST", batch, Some(json!({"user_ids":[A]})), jwt).await;
    assert_eq!(s, 200);
    assert!(v["data"]["stats"][A].get("by_platform").is_none());
    assert_eq!(
        v["data"]["stats"][A]["total_actual_cost"],
        row["total_actual_cost"]
    );
}

#[tokio::test]
async fn directory_usage_batch_requires_admin_and_an_id_list() {
    let (_dir, app, _db) = fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let path = "admin/dashboard/users-usage";
    for (token, code) in [(None, 401), (user["access_token"].as_str(), 403)] {
        for ids in [json!([]), json!([A, "not-a-uuid"])] {
            let (s, v) = api(&app, "POST", path, Some(json!({"user_ids":ids})), token).await;
            assert_eq!(s, code);
            assert!(v.get("data").is_none());
        }
    }
    let jwt = admin["access_token"].as_str();
    for body in [
        json!({}),
        json!({"user_ids":null}),
        json!({"user_ids":"wrong"}),
        json!({"user_ids":[7]}),
    ] {
        assert_eq!(api(&app, "POST", path, Some(body), jwt).await.0, 400);
    }
    for ids in [json!([]), json!([null, ""])] {
        let (s, v) = api(&app, "POST", path, Some(json!({"user_ids":ids})), jwt).await;
        assert_eq!(s, 200);
        assert_eq!(v["data"], json!({"stats":{}}));
    }
}

#[tokio::test]
async fn directory_usage_snapshots_normalize_sets_and_recheck_admin() {
    async fn fetch(app: &Router, jwt: &str, ids: Value) -> (u16, Option<String>, Value) {
        let req = Request::post("/api/v1/admin/dashboard/users-usage")
            .header("authorization", format!("Bearer {jwt}"))
            .header("content-type", "application/json")
            .body(Body::from(json!({"user_ids":ids}).to_string()))
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        let status = res.status().as_u16();
        let header = res
            .headers()
            .get("x-snapshot-cache")
            .map(|v| v.to_str().unwrap().to_owned());
        let data =
            serde_json::from_slice(&to_bytes(res.into_body(), 64_000).await.unwrap()).unwrap();
        (status, header, data)
    }
    let (_dir, app, db) = fixture_with_ids(A, B).await;
    let admin = login(&app, A).await;
    let jwt = admin["access_token"].as_str().unwrap();
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let (s, first, data) = fetch(&app, jwt, json!([B, A])).await;
    assert_eq!((s, first.as_deref()), (200, Some("miss")));
    let (s, next, cached) = fetch(&app, jwt, json!([A, null, B, A, ""])).await;
    assert_eq!((s, next.as_deref()), (200, Some("hit")));
    assert_eq!(cached, data);
    assert_eq!(
        fetch(&app, jwt, json!([B])).await.1.as_deref(),
        Some("miss")
    );
    assert_eq!(fetch(&app, jwt, json!([])).await.1, None);
    // A single bad uuid invalidates the entire upstream PostgreSQL uuid[];
    // it is not an unknown user with zero spend and never gets cached.
    for bad in [
        "not-a-uuid",
        " 00000000-0000-4000-a000-000000000001",
        "00000000-0000-4000-a000-000000000001 ",
        "urn:uuid:00000000-0000-4000-a000-000000000001",
        "000-00000000004000a000000000000001",
    ] {
        let (s, h, data) = fetch(&app, jwt, json!([A, bad])).await;
        assert_eq!(
            (s, h, data),
            (
                500,
                None,
                json!({"code":500,"message":"Failed to get user usage stats"})
            )
        );
    }
    sqlx::query("UPDATE users SET role='user' WHERE id=?")
        .bind(A)
        .execute(&db)
        .await
        .unwrap();
    let (s, h, data) = fetch(&app, jwt, json!([A, B])).await;
    assert!(s == 401 || s == 403);
    assert!(h.is_none() && data.get("data").is_none());
}

#[tokio::test]
async fn admin_identity_repair_reuses_owners_and_rolls_back_on_channel_conflict() {
    let owner = uuid::Uuid::now_v7().to_string();
    let operator = uuid::Uuid::now_v7().to_string();
    let (_dir, app, db) = fixture_with_ids(&operator, &owner).await;
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let admin = login(&app, &operator).await;
    let member = login(&app, &owner).await;
    let path = format!("admin/users/{owner}/auth-identities");
    let other = format!("admin/users/{operator}/auth-identities");
    let jwt = admin["access_token"].as_str();
    for (policy, expected) in [
        (json!({"global_permissions":["users.read"]}), 403),
        (json!({"full_access":true}), 200),
    ] {
        let (status, key) = api(
            &app,
            "POST",
            "admin/settings/admin-api-keys",
            Some(
                json!({"name":format!("identity-repair-{expected}"),"enabled":true,"policy":policy,
                "confirm_full_access":true}),
            ),
            jwt,
        )
        .await;
        assert_eq!(status, 200);
        let request = Request::post(format!("/api/v1/{path}"))
            .header("x-api-key",key["data"]["key"].as_str().unwrap())
            .header("content-type","application/json")
            .body(Body::from(r#"{"provider_type":"email","provider_key":"email","provider_subject":"scope-fixture"}"#))
            .unwrap();
        assert_eq!(
            app.clone()
                .oneshot(request)
                .await
                .unwrap()
                .status()
                .as_u16(),
            expected
        );
    }
    for provider in ["oidc", "dingtalk", "wechat"] {
        let unsupported =
            json!({"provider_type":provider,"provider_key":provider,"provider_subject":"fixture"});
        assert_eq!(
            api(&app, "POST", &path, Some(unsupported), jwt).await.0,
            400
        );
    }
    {
        let provider = "email";
        let mut payload = json!({"provider_type":provider,"provider_key":provider,"provider_subject":"synthetic-subject",
            "issuer":"example.test", "metadata":{"previous":true},
            "channel":{"channel":"open","channel_app_id":"demo","channel_subject":"synthetic-channel","metadata":{"note":"retained"}}});
        let send = |path: &str, data: Value, jwt: Option<&str>| {
            let path = path.to_owned();
            let token = jwt.map(str::to_owned);
            let app = app.clone();
            async move { api(&app, "POST", &path, Some(data), token.as_deref()).await }
        };
        assert_eq!(
            send(&path, payload.clone(), member["access_token"].as_str())
                .await
                .0,
            403
        );
        let jwt = admin["access_token"].as_str();
        let (s, first) = send(&path, payload.clone(), jwt).await;
        assert_eq!(s, 200);
        payload["metadata"] = json!({});
        payload["channel"]
            .as_object_mut()
            .unwrap()
            .remove("metadata");
        payload.as_object_mut().unwrap().remove("issuer");
        let (s, repaired) = send(&path, payload.clone(), jwt).await;
        assert_eq!(s, 200);
        let doc = &repaired["data"];
        assert_eq!(doc["created_at"], first["data"]["created_at"]);
        assert_eq!(
            doc["channel"]["created_at"],
            first["data"]["channel"]["created_at"]
        );
        assert_eq!(doc["issuer"], "example.test");
        assert_eq!(doc["metadata"], json!({}));
        assert_eq!(doc["channel"]["metadata"]["note"], "retained");
        assert!(doc.get("id").is_none());
        assert_eq!(doc["provider_key"], payload["provider_key"]);
        let (s, conflict) = send(&other, payload.clone(), jwt).await;
        assert_eq!(s, 409);
        assert_eq!(conflict["reason"], "AUTH_IDENTITY_OWNERSHIP_CONFLICT");
        payload["provider_subject"] = "another-fixture".into();
        let (s, conflict) = send(&other, payload.clone(), jwt).await;
        assert_eq!(s, 409);
        assert_eq!(
            conflict["reason"],
            "AUTH_IDENTITY_CHANNEL_OWNERSHIP_CONFLICT"
        );
        payload.as_object_mut().unwrap().remove("channel");
        // The failed channel operation must also have rolled back its new parent.
        assert_eq!(send(&path, payload, jwt).await.0, 200);
    }
}
