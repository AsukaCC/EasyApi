use super::*;

const RULES: &str = "admin/users/level-rules";
const DEFAULT: &str = "00000000-0000-7000-8000-000000000002";

#[tokio::test]
async fn profile_batch_preserves_order_and_separates_rule_spend_from_seven_day_spend() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let reader = login(&app, "b").await;
    let path = "admin/users/level-profiles/batch";
    let post = |ids: Value| {
        api(
            &app,
            "POST",
            path,
            Some(json!({"user_ids":ids})),
            admin["access_token"].as_str(),
        )
    };
    let first = "00000000-0000-4000-8000-000000000010";
    let second = "00000000-0000-4000-8000-000000000020";
    for id in [first, second] {
        sqlx::query("INSERT INTO users(id,email,password_hash,role) SELECT ?,?,password_hash,'user' FROM users WHERE id='b'")
            .bind(id).bind(format!("{id}@example.test")).execute(&db).await.unwrap();
    }
    assert_eq!(
        api(
            &app,
            "POST",
            path,
            Some(json!({})),
            reader["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    for ids in [json!([]), json!(vec![first; 501]), json!(["bad"])] {
        assert_eq!(post(ids).await.0, 400);
    }
    sqlx::query("UPDATE user_level_rules SET window_days=14 WHERE id=?")
        .bind(DEFAULT)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO user_level_tiers(id,rule_id,name,sort_order,min_spend,multiplier_units) VALUES('tier',?,'Special',1,'2',7500)").bind(DEFAULT).execute(&db).await.unwrap();
    for (days, cost) in [
        (1, "0.5000000050"),
        (10, "1.5000000050"),
        (20, "42"),
        (-1, "2"),
    ] {
        sqlx::query("INSERT INTO usage_cost_events(id,user_id,at_us,actual_cost) VALUES(?,?,(unixepoch()-86400*?)*1000000,?)")
            .bind(days.to_string()).bind(second).bind(days).bind(cost).execute(&db).await.unwrap();
    }
    let (status, got) = post(json!([second, first, second])).await;
    assert_eq!(status, 200, "{got}");
    let profiles = got["data"].as_array().unwrap();
    assert_eq!(profiles.len(), 2);
    let paid = &profiles[0];
    assert_eq!(paid["user_id"], second);
    assert_eq!(paid["usage_7d"].to_string(), "0.50000001");
    assert_eq!(paid["rules"][0]["spend"].to_string(), "2.00000001");
    for (policy, expected) in [
        (json!({"full_access":true}), 200),
        (json!({"global_permissions":["users.read"]}), 403),
    ] {
        let key = issue_admin_key(&app, admin["access_token"].as_str(), policy).await;
        let (status, body) =
            admin_key_request(&app, &key, "POST", path, Some(json!({"user_ids":[second]}))).await;
        assert_eq!(status, expected);
        if expected == 200 {
            assert_eq!(
                body["data"][0]["current_tier_ids"],
                paid["current_tier_ids"]
            );
        }
    }
    assert_eq!(paid["level"], 2);
    assert_eq!(paid["current_tier_ids"], json!(["tier"]));
    assert_eq!(paid["user_level_multiplier"].to_string(), "0.75");
    assert!(paid.get("window_hours").is_none());
    assert_eq!(profiles[1]["user_id"], first);
    assert_eq!(profiles[1]["level"], 1);
    assert_eq!(profiles[1]["calculated_at"], paid["calculated_at"]);
    assert_eq!(
        post(json!([second, "00000000-0000-4000-8000-000000000099"]))
            .await
            .1["reason"],
        "USER_LEVEL_RULES_UNAVAILABLE"
    );
}

#[tokio::test]
async fn editor_keeps_base_id_and_exact_thresholds_and_protects_references() {
    let (_dir, app, db) = fixture().await;
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    let (s, result) = api(&app, "POST", RULES, Some(json!({"name":"  VIP  "})), token).await;
    assert_eq!(s, 200, "{result}");
    let rule = &result["data"];
    let id = rule["id"].as_str().unwrap();
    let base = &rule["tiers"][0]["id"];
    let path = format!("{RULES}/{id}");
    assert_eq!(uuid::Uuid::parse_str(id).unwrap().get_version_num(), 7);
    assert_eq!(rule["name"], "VIP");
    assert_eq!(rule["window_days"], 7);
    assert!(rule["created_at"].is_string());
    let put = |v| api(&app, "PUT", &path, Some(v), token);
    let base_row = json!({"name":"基础","sort_order":0,"min_spend":0});
    let threshold: Value = serde_json::from_str("999999999999.99999999").unwrap();
    let high =
        json!({"name":"Gold","sort_order":1,"min_spend":threshold,"default_multiplier":0.9876});
    let (s, updated) = put(json!({"window_days":30,"tiers":[high,base_row]})).await;
    assert_eq!(s, 200, "{updated}");
    assert_eq!(updated["data"]["tiers"][0]["id"], *base);
    let tier = &updated["data"]["tiers"][1];
    assert_eq!(tier["min_spend"].to_string(), "999999999999.99999999");
    assert_eq!(tier["default_multiplier"].to_string(), "0.9876");
    for bad in [
        json!({"window_days":15}),
        json!({"name":"x".repeat(101)}),
        json!({"tiers":[]}),
        json!({"tiers":[high]}),
        json!({"tiers":[base_row,base_row]}),
        json!({"tiers":[base_row,{"name":"flat","min_spend":0,"sort_order":1}]}),
        json!({"tiers":[{"name":"wrong","min_spend":0,"sort_order":0,"default_multiplier":100.0001}]}),
    ] {
        assert_eq!(put(bad).await.1["reason"], "USER_LEVEL_RULE_INVALID");
    }
    let refs = json!({"level_rate_multipliers":{(base.as_str().unwrap()):1,(tier["id"].as_str().unwrap()):1},"dynamic_rate_rules":[{"level_tier_ids":[tier["id"]]},{"level_tier_ids":[tier["id"]]}]});
    sqlx::query("UPDATE groups SET config=?")
        .bind(refs.to_string())
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        put(json!({"name":"rollback","tiers":[base_row]})).await.1["reason"],
        "USER_LEVEL_RULE_REFERENCED"
    );
    let get = api(&app, "GET", &path, None, token).await.1;
    assert_eq!(get["data"]["reference_count"], 3);
    assert_eq!(get["data"]["name"], "VIP");
    assert_eq!(
        api(&app, "DELETE", &path, None, token).await.1["reason"],
        "USER_LEVEL_RULE_REFERENCED"
    );
    sqlx::query("UPDATE groups SET config='{}'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(put(json!({"enabled":false})).await.0, 200);
    let default_path = format!("{path}/default");
    assert_eq!(
        api(&app, "PUT", &default_path, None, token).await.1["reason"],
        "USER_LEVEL_RULE_DISABLED"
    );
    assert_eq!(put(json!({"enabled":true})).await.0, 200);
    assert_eq!(
        api(&app, "PUT", &default_path, None, token).await.1["data"],
        json!({"is_default":true})
    );
    assert_eq!(
        put(json!({"enabled":false})).await.1["reason"],
        "USER_LEVEL_DEFAULT_PROTECTED"
    );
    assert_eq!(
        api(&app, "DELETE", &path, None, token).await.1["reason"],
        "USER_LEVEL_DEFAULT_PROTECTED"
    );
    let previous: String =
        sqlx::query_scalar("SELECT rule_id FROM user_level_assignments WHERE user_id='b'")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(previous, DEFAULT);
    assert_eq!(
        api(
            &app,
            "PUT",
            &format!("{RULES}/{DEFAULT}/default"),
            None,
            token
        )
        .await
        .0,
        200
    );
    assert_eq!(
        api(&app, "DELETE", &path, None, token).await.1["data"],
        json!({"deleted":true})
    );
    assert_eq!(api(&app, "GET", &path, None, token).await.0, 404);
}

#[tokio::test]
async fn partial_update_refreshes_tier_timestamps_and_destructive_edits_need_complete_references() {
    let (_dir, app, db) = fixture().await;
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,0)")
        .execute(&db)
        .await
        .unwrap();
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let r = api(
        &app,
        "POST",
        RULES,
        Some(json!({"name":"History","window_days":0})),
        jwt,
    )
    .await
    .1;
    let r = &r["data"];
    let id = r["id"].as_str().unwrap();
    let base = r["tiers"][0]["id"].as_str().unwrap();
    let path = format!("{RULES}/{id}");
    let put = |body| api(&app, "PUT", &path, Some(body), jwt);
    sqlx::query("UPDATE user_level_tiers SET multiplier_units=NULL,created_at=NULL WHERE id=?")
        .bind(base)
        .execute(&db)
        .await
        .unwrap();
    let (_, out) = put(json!({"name":" ","window_days":0,"tiers":null})).await;
    assert_eq!(out["data"]["name"], "History");
    assert_eq!(out["data"]["window_days"], 7);
    assert_eq!(out["data"]["created_at"], r["created_at"]);
    assert!(out["data"]["tiers"][0].get("default_multiplier").is_none());
    assert_eq!(
        out["data"]["tiers"][0]["created_at"],
        out["data"]["updated_at"]
    );
    assert!(out["data"]["updated_at"].is_string());
    let b = json!({"name":"base"});
    let t = json!({"name":"upgrade","sort_order":1,"min_spend":0.123456785,"default_multiplier":0.987649999});
    let (_, out) = put(json!({"tiers":[b,t]})).await;
    let added = &out["data"]["tiers"][1];
    assert_eq!(added["min_spend"].to_string(), "0.12345679");
    assert_eq!(added["default_multiplier"].to_string(), "0.98765");
    let stored = api(&app, "GET", &path, None, jwt).await.1;
    assert_eq!(
        stored["data"]["tiers"][1]["default_multiplier"].to_string(),
        "0.9877"
    );
    assert_eq!(
        put(json!({"tiers":[b,{"name":"collides","id":base,"sort_order":1,"min_spend":1}]}))
            .await
            .0,
        400
    );
    assert_eq!(put(json!({"tiers":[b]})).await.0, 503);
    assert_eq!(api(&app, "DELETE", &path, None, jwt).await.0, 503);
    sqlx::query("UPDATE installation SET native_dispatch=1")
        .execute(&db)
        .await
        .unwrap();
    let tier = added["id"].as_str().unwrap();
    let group: String = sqlx::query_scalar("SELECT id FROM groups LIMIT 1")
        .fetch_one(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_level_tier_refs VALUES (?,'announcement','fixture'),(?,'dynamic_group',?)").bind(tier).bind(tier).bind(&group).execute(&db).await.unwrap();
    sqlx::query("UPDATE groups SET config=? WHERE id=?")
        .bind(json!({"dynamic_rate_rules":[{"level_tier_ids":[tier,tier]}]}).to_string())
        .bind(&group)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(&app, "GET", &path, None, jwt).await.1["data"]["reference_count"],
        2
    );
    assert_eq!(
        put(json!({"tiers":[b]})).await.1["reason"],
        "USER_LEVEL_RULE_REFERENCED"
    );
    sqlx::query("CREATE TRIGGER fail_fixture BEFORE INSERT ON user_level_tiers WHEN NEW.name='abort-fixture' BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    let mut t = added.clone();
    t["name"] = json!("abort-fixture");
    assert_eq!(put(json!({"name":"discard","tiers":[b,t]})).await.0, 503);
    let got = api(&app, "GET", &path, None, jwt).await.1;
    assert_eq!(got["data"]["tiers"], stored["data"]["tiers"]);
    assert_eq!(got["data"]["name"], "History");
    assert_eq!(
        api(&app, "PUT", &format!("{path}/default"), None, jwt)
            .await
            .0,
        200
    );
    sqlx::query("INSERT INTO users(id,email,role,password_hash) VALUES('new','new@example.test','user','synthetic')").execute(&db).await.unwrap();
    let rules: Vec<(String, String)> =
        sqlx::query_as("SELECT user_id,rule_id FROM user_level_assignments ORDER BY user_id")
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(
        rules,
        vec![
            ("a".into(), DEFAULT.into()),
            ("b".into(), DEFAULT.into()),
            ("new".into(), id.into())
        ]
    );
}

#[tokio::test]
async fn members_and_batch_only_change_selected_live_assignments() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let b = login(&app, "b").await;
    let jwt = a["access_token"].as_str();
    let (s, r) = api(&app, "POST", RULES, Some(json!({"name":"Custom"})), jwt).await;
    assert_eq!(s, 200, "{r}");
    let id = &r["data"]["id"];
    let path = format!("{RULES}/{}", id.as_str().unwrap());
    let members = format!("{path}/members");
    let batch = format!("{RULES}/assignments/batch");
    for (method, p) in [
        ("POST", RULES),
        ("GET", &path),
        ("PUT", &path),
        ("DELETE", &path),
        ("PUT", &format!("{path}/default")),
        ("GET", &members),
        ("POST", &batch),
    ] {
        assert_eq!(
            api(&app, method, p, Some(json!({})), b["access_token"].as_str())
                .await
                .0,
            403
        );
    }
    let mut ids = vec![];
    for n in 0..3 {
        let uid = uuid::Uuid::now_v7().to_string();
        sqlx::query("INSERT INTO users(id,email,username,role,password_hash) VALUES(?,?,?,'user','synthetic')").bind(&uid).bind(format!("member{n}@example.test")).bind(format!("Group-{n}")).execute(&db).await.unwrap();
        ids.push(uid);
    }
    let send = |op, users: Value, rules: Value| {
        api(
            &app,
            "POST",
            &batch,
            Some(json!({"operation":op,"user_ids":users,"rule_ids":rules})),
            jwt,
        )
    };
    assert_eq!(
        send("add", json!([ids[0], ids[1], ids[0]]), json!([id]))
            .await
            .1["data"]["affected"],
        2
    );
    assert_eq!(
        send("replace", json!([ids[0], ids[1]]), json!([id]))
            .await
            .1["data"]["affected"],
        0
    );
    for (q, expected) in [
        ("?search=GROUP-&page_size=1&page=2", 2),
        ("?search=MEMBER1@", 1),
        ("?search=%25", 0),
    ] {
        let r = api(&app, "GET", &format!("{members}{q}"), None, jwt)
            .await
            .1;
        assert_eq!(r["data"]["total"], expected, "{r}");
        if expected > 0 {
            let row = &r["data"]["items"][0];
            assert!(row["email"].is_string());
            assert!(row.get("password_hash").is_none());
        }
    }
    assert_eq!(
        api(&app, "DELETE", &path, None, jwt).await.1["reason"],
        "USER_LEVEL_RULE_HAS_MEMBERS"
    );
    assert_eq!(
        api(&app, "PUT", &path, Some(json!({"enabled":false})), jwt)
            .await
            .1["reason"],
        "USER_LEVEL_RULE_HAS_MEMBERS"
    );
    sqlx::query("UPDATE users SET deleted_at='archived' WHERE id=?")
        .bind(&ids[1])
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        send("replace", json!([ids[0], ids[1]]), json!([])).await.0,
        404
    );
    assert_eq!(
        api(&app, "GET", &members, None, jwt).await.1["data"]["total"],
        1
    );
    assert_eq!(
        send("remove", json!([ids[0], ids[2]]), json!([id])).await.1["data"]["affected"],
        1
    );
    assert_eq!(
        api(&app, "GET", &members, None, jwt).await.1["data"]["total"],
        0
    );
    assert_eq!(send("add", json!([ids[0]]), json!([])).await.0, 400);
    assert_eq!(send(" remove ", json!([ids[0]]), json!([id])).await.0, 400);
    assert_eq!(
        send("remove", json!([ids[0], ids[2]]), json!([id])).await.1["data"]["affected"],
        0
    );
    assert_eq!(
        send("replace", json!([ids[2]]), json!([id])).await.1["data"]["affected"],
        1
    );
    assert_eq!(
        send("remove", json!([ids[0], ids[2]]), json!([])).await.1["data"]["affected"],
        1
    );
    let unknown = format!("{RULES}/{}/members?page_size=201", uuid::Uuid::now_v7());
    assert_eq!(
        api(&app, "GET", &unknown, None, jwt).await.1["data"],
        json!({"total":0,"pages":1,"items":[],"page_size":201,"page":1})
    );
    assert_eq!(
        send("replace", json!(vec![&ids[0]; 501]), json!([id]))
            .await
            .0,
        400
    );
}

#[tokio::test]
async fn member_search_uses_literal_text_and_caps_database_pages_at_200() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    sqlx::query(
        "WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<203)
         INSERT INTO users(id,email,username,role,password_hash)
         SELECT printf('00000000-0000-7000-8000-%012d',n+1000),
                printf('member%d@example.test',n),
                CASE n WHEN 202 THEN 'ÉX%' WHEN 203 THEN 'É_0' ELSE 'É_%' END || n,
                'user','synthetic' FROM seq",
    )
    .execute(&db)
    .await
    .unwrap();
    let path = format!("{RULES}/{DEFAULT}/members?search=%C3%A9_%25&page_size=250");
    for (page, expected_rows) in [(1, 200), (2, 1)] {
        let (status, reply) = api(
            &app,
            "GET",
            &format!("{path}&page={page}"),
            None,
            admin["access_token"].as_str(),
        )
        .await;
        assert_eq!(status, 200, "{reply}");
        let data = &reply["data"];
        assert_eq!(data["total"], 201);
        assert_eq!(data["page_size"], 250);
        assert_eq!(data["pages"], 1);
        assert_eq!(data["page"], page);
        let rows = data["items"].as_array().unwrap();
        assert_eq!(rows.len(), expected_rows);
        if page == 2 {
            assert_eq!(rows[0]["username"], "É_%1");
        }
    }
}

#[tokio::test]
async fn level_management_keys_move_members_and_restore_the_default() {
    let user = "00000000-0000-7000-8000-000000000021";
    let (_dir, app, db) = fixture_with_ids("a", user).await;
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let session = login(&app, "a").await;
    let token = session["access_token"].as_str();
    let full = issue_admin_key(&app, token, json!({"full_access":true})).await;
    let reader = issue_admin_key(&app, token, json!({"global_permissions":["users.read"]})).await;
    let (status, created) = admin_key_request(
        &app,
        &full,
        "POST",
        RULES,
        Some(json!({"name":"Temporary"})),
    )
    .await;
    assert_eq!(status, 200);
    let rule = created["data"]["id"].as_str().unwrap();
    let item = format!("{RULES}/{rule}");
    let default = format!("{item}/default");
    let members = format!("{item}/members");
    let assignment = format!("admin/users/{user}/level-rules");
    let batch = format!("{RULES}/assignments/batch");
    for (method, path) in [
        ("GET", RULES),
        ("POST", RULES),
        ("GET", &item),
        ("PUT", &item),
        ("DELETE", &item),
        ("PUT", &default),
        ("GET", &members),
        ("GET", &assignment),
        ("PUT", &assignment),
        ("POST", &batch),
    ] {
        assert_eq!(
            admin_key_request(&app, &reader, method, path, None).await.0,
            403,
            "{method} {path}"
        );
    }
    assert_eq!(
        admin_key_request(&app, &full, "PUT", &default, None)
            .await
            .0,
        200
    );
    let reply = admin_key_request(
        &app,
        &full,
        "PUT",
        &assignment,
        Some(json!({"rule_ids":[]})),
    )
    .await;
    assert_eq!(reply.1["data"], json!({"user_id":user,"rule_ids":[rule]}));
    let reply = admin_key_request(&app, &full, "GET", &assignment, None).await;
    assert_eq!(reply.1["data"][0]["id"], rule);
    assert_eq!(reply.1["data"][0]["is_default"], false);
    assert_eq!(reply.1["data"][0]["assigned_user_count"], 0);
    let reply = admin_key_request(&app, &full, "GET", &item, None).await;
    assert_eq!(reply.1["data"]["is_default"], true);
    assert_eq!(reply.1["data"]["reference_count"], 2);
    let reply = admin_key_request(&app, &full, "PUT", &item, Some(json!({"name":"Renamed"}))).await;
    assert_eq!(reply.1["data"]["reference_count"], 0);
    let reply = admin_key_request(&app, &full, "GET", &members, None).await;
    assert_eq!(reply.1["data"]["total"], 1);
    let reply = admin_key_request(&app, &full, "GET", RULES, None).await;
    assert!(
        reply.1["data"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == rule && r["reference_count"] == 2)
    );
    assert_eq!(
        admin_key_request(
            &app,
            &full,
            "PUT",
            &format!("{RULES}/{DEFAULT}/default"),
            None
        )
        .await
        .0,
        200
    );
    for count in [1, 0] {
        let reply = admin_key_request(
            &app,
            &full,
            "POST",
            &batch,
            Some(json!({"operation":"replace","user_ids":[user,user],"rule_ids":[]})),
        )
        .await;
        assert_eq!(reply.1["data"]["affected"], count);
    }
    assert_eq!(
        admin_key_request(&app, &full, "DELETE", &item, None)
            .await
            .0,
        200
    );
    assert_eq!(
        admin_key_request(&app, &full, "GET", &item, None).await.0,
        404
    );
    let missing = format!("admin/users/{}/level-rules", uuid::Uuid::now_v7());
    let (status, reply) = admin_key_request(&app, &full, "GET", &missing, None).await;
    assert_eq!(status, 200);
    assert_eq!(reply.get("data"), Some(&Value::Null));
}
