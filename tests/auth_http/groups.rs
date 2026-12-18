use super::*;

/// Install a synthetic legacy rule without changing the other group switches.
pub(super) async fn discount(db: &sqlx::SqlitePool, group: &str, coefficient: &str) {
    let rules = json!([{"id":"offer","name":"Offer","enabled":true,
        "start_at":"2020-01-01T00:00:00Z","end_at":"2099-01-01T00:00:00Z",
        "discount_coefficient":coefficient.parse::<serde_json::Number>().unwrap()}]);
    sqlx::query(
        "UPDATE groups SET config=json_set(config,'$.dynamic_rate_rules',json(?)) WHERE id=?",
    )
    .bind(rules.to_string())
    .bind(group)
    .execute(db)
    .await
    .unwrap();
}

#[tokio::test]
async fn dynamic_offer_matches_group_rates_when_stacking_changes_the_winner() {
    let (_dir, app, db) = fixture().await;
    let user = login(&app, "b").await;
    let get = |path: &'static str| api(&app, "GET", path, None, user["access_token"].as_str());
    let id: String = sqlx::query_scalar("SELECT id FROM groups")
        .fetch_one(&db)
        .await
        .unwrap();
    let rules = [ ("plain",0.5,false), ("stack",0.6,true) ].map(|(id,discount,stack)| json!({"id":id,"enabled":true,"start_at":"2000-01-01T00:00:00Z","end_at":"2099-01-01T00:00:00Z","discount_coefficient":discount,"apply_user_multiplier":stack}));
    sqlx::query("UPDATE groups SET config=?")
        .bind(json!({"dynamic_rate_rules":rules}).to_string())
        .execute(&db)
        .await
        .unwrap();
    for (level, winner, factor) in [(8000, "stack", 0.48), (12000, "plain", 0.5)] {
        sqlx::query("UPDATE user_level_tiers SET multiplier_units=?")
            .bind(level)
            .execute(&db)
            .await
            .unwrap();
        let row = &get("user/dynamic-rate-offers").await.1["data"][0];
        assert_eq!(row["rule_id"], winner);
        assert_eq!(row["apply_user_multiplier"], winner == "stack");
        assert_eq!(get("groups/rates").await.1["data"][&id], json!(factor));
    }
}

#[tokio::test]
async fn dynamic_offers_explain_access_and_rank_eligible_rules_per_group() {
    let (_dir, app, db) = fixture().await;
    let path = "user/dynamic-rate-offers";
    assert_eq!(api(&app, "GET", path, None, None).await.0, 401);
    let user = login(&app, "b").await;
    let list = || api(&app, "GET", path, None, user["access_token"].as_str());
    assert_eq!(list().await.1["data"], json!([]));
    let rule = |id, rate, threshold| json!({"id":id,"name":id,"enabled":true,"start_at":"2020-01-01T01:00:00.010+01:00","end_at":"2099-01-01T00:00:00Z","multiplier":rate,"activation_spend":threshold,"shared_quota_amount":1});
    let cfg = json!({"dynamic_rate_rules":[rule("best",0.2,2),rule("tie-z",0.8,0),rule("tie-a",0.8,0),rule("full-price",1.0,0)]});
    sqlx::query("UPDATE groups SET config=?")
        .bind(cfg.to_string())
        .execute(&db)
        .await
        .unwrap();
    let row = list().await.1["data"][0].clone();
    assert_eq!(row["rule_id"], "tie-a");
    assert_eq!(row["status"], "participating");
    assert_eq!(row["start_at"], "2020-01-01T00:00:00.01Z");
    sqlx::query(
        "INSERT INTO usage_cost_events VALUES ('spend','b',(unixepoch()-5)*1000000,'2.0000000000')",
    )
    .execute(&db)
    .await
    .unwrap();
    let row = list().await.1["data"][0].clone();
    assert_eq!(row["rule_id"], "best");
    assert_eq!(row["usage_7d"], 2);
    sqlx::query("INSERT INTO user_dynamic_rate_usage SELECT 'b',id,'best','2020-01-01T00:00:00.01Z','1' FROM groups").execute(&db).await.unwrap();
    assert_eq!(list().await.1["data"][0]["rule_id"], "tie-a");
    sqlx::query("UPDATE groups SET config=?")
        .bind(json!({"dynamic_rate_rules":[rule("best",0.2,2)]}).to_string())
        .execute(&db)
        .await
        .unwrap();
    let row = list().await.1["data"][0].clone();
    assert_eq!(row["status"], "quota_exhausted");
    assert_eq!(row["personal_used_amount"], 1);
    sqlx::query("DELETE FROM usage_cost_events")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(list().await.1["data"][0]["status"], "below_threshold");
    sqlx::query("DELETE FROM user_level_assignments WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(list().await.1["data"][0]["status"], "level_required");
    sqlx::query("UPDATE groups SET is_exclusive=1")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(list().await.1["data"], json!([]));
    sqlx::query("UPDATE groups SET subscription_type='subscription'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(list().await.1["data"], json!([]));
}

#[tokio::test]
async fn migrated_offer_compares_threshold_and_quota_before_rounding() {
    let (_dir, app, db) = fixture().await;
    let user = login(&app, "b").await;
    let list = || {
        api(
            &app,
            "GET",
            "user/dynamic-rate-offers",
            None,
            user["access_token"].as_str(),
        )
    };
    let rule = json!({"id":"old","enabled":true,"levels":[1],"multiplier":0.75,
        "start_at":"2020-01-01T8:00:00,123+08:00","end_at":"2099-01-01T00:00:00Z",
        "activation_spend":0.000000001,"shared_quota_amount":1.000000001});
    sqlx::query("UPDATE groups SET config=?")
        .bind(json!({"dynamic_rate_rules":[rule]}).to_string())
        .execute(&db)
        .await
        .unwrap();
    let offer = list().await.1["data"][0].clone();
    assert_eq!(offer["status"], "below_threshold");
    assert_eq!(offer["personal_quota_amount"], json!(1.000000001));
    sqlx::query(
        "INSERT INTO usage_cost_events VALUES('cost','b',(unixepoch()-1)*1000000,'0.00000001')",
    )
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO user_dynamic_rate_usage SELECT 'b',id,'old','2020-01-01T00:00:00.123Z','1' FROM groups")
        .execute(&db).await.unwrap();
    let offer = list().await.1["data"][0].clone();
    assert_eq!(offer["status"], "participating");
    assert_eq!(offer["personal_used_amount"], 1);
    sqlx::query("UPDATE user_dynamic_rate_usage SET used_amount='1.00000001'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(list().await.1["data"][0]["status"], "quota_exhausted");
}

#[tokio::test]
async fn rates_use_rolling_spend_and_personal_window_quota() {
    let (_dir, app, db) = fixture().await;
    let b = login(&app, "b").await;
    let a = login(&app, "a").await;
    let id = sqlx::query_scalar::<_, String>("SELECT id FROM groups")
        .fetch_one(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE user_level_rules SET window_days=14")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO user_level_tiers(id,rule_id,name,sort_order,min_spend,multiplier_units) SELECT 'vip',id,'VIP',1,'10.00000000',8500 FROM user_level_rules").execute(&db).await.unwrap();
    sqlx::query("INSERT INTO usage_cost_events VALUES ('past','b',(unixepoch()-8*86400)*1000000,'9.8999999950'), ('recent','b',(unixepoch()-1)*1000000,'0.1000000000'),('future','b',(unixepoch()+100)*1000000,'100.00'),('old','a',(unixepoch()-15*86400)*1000000,'90.00'),('negative','b',(unixepoch()-2)*1000000,'-80')").execute(&db).await.unwrap();
    let rules=[("low","0.55","0.1"),("second","0.75","0.1"),("ineligible","0.05","0.10000001")].map(|(id,c,threshold)|json!({"id":id,"enabled":true,"apply_user_multiplier":true,"start_at":"2020-01-01T01:00:00.01000+01:00","end_at":"2100-01-01T00:00:00Z","discount_coefficient":c.parse::<serde_json::Number>().unwrap(),"activation_spend":threshold.parse::<serde_json::Number>().unwrap(),"personal_quota_amount":1}));
    sqlx::query("UPDATE groups SET rate_units=12345, config=?")
        .bind(
            json!({"dynamic_rate_rules":rules,"level_rate_multipliers":{"retired":0.01}})
                .to_string(),
        )
        .execute(&db)
        .await
        .unwrap();
    // Consuming a different user's quota or a prior window does not retire this offer.
    sqlx::query("INSERT INTO user_dynamic_rate_usage VALUES('a',?,'low','2020-01-01T00:00:00.01Z','1'),('b',?,'low','2019-01-01T00:00:00Z','1')").bind(&id).bind(&id).execute(&db).await.unwrap();
    let rate = |path: &'static str| api(&app, "GET", path, None, b["access_token"].as_str());
    assert_eq!(api(&app, "GET", "user/level", None, None).await.0, 401);
    let (status, level) = rate("user/level").await;
    assert_eq!(status, 200);
    let level = &level["data"];
    assert_eq!(level["user_id"], "b");
    assert_eq!(level["current_tier_ids"], json!(["vip"]));
    assert_eq!(level["level"], 2);
    assert_eq!(level["usage_7d"].to_string(), "0.1");
    assert_eq!(level["rules"][0]["spend"], 10);
    assert_eq!(level["rules"][0]["window_days"], 14);
    assert_eq!(level["rules"][0]["tiers"][1]["name"], "VIP");
    assert_eq!(level["group_rule_multiplier"].to_string(), "1.2345");
    assert_eq!(level["level_multiplier"].to_string(), "1.049325");
    assert_eq!(level["effective_multiplier"].to_string(), "0.57712875");
    assert_eq!(
        rate("groups/rates").await.1["data"][&id].to_string(),
        "0.4675"
    );
    assert_eq!(
        rate("groups/available").await.1["data"][0]["effective_rate_multiplier"].to_string(),
        "0.57712875"
    );
    assert_eq!(
        api(
            &app,
            "GET",
            "groups/rates",
            None,
            a["access_token"].as_str()
        )
        .await
        .1["data"][&id],
        1
    );
    sqlx::query(
        "INSERT INTO user_dynamic_rate_usage VALUES('b',?,'low','2020-01-01T00:00:00.01Z','1')",
    )
    .bind(&id)
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(
        rate("groups/rates").await.1["data"][&id].to_string(),
        "0.6375"
    );
    sqlx::query("UPDATE panel_settings SET backend_mode_enabled=1")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(rate("groups/rates").await.0, 403);
    assert_eq!(rate("user/level").await.0, 403);
    sqlx::query("UPDATE groups SET status='inactive'")
        .execute(&db)
        .await
        .unwrap();
    let (status, empty) = api(&app, "GET", "user/level", None, a["access_token"].as_str()).await;
    assert_eq!(status, 200);
    assert_eq!(empty["data"]["level"], 1);
    assert_eq!(empty["data"]["usage_7d"], 0);
    assert!(empty["data"].get("effective_multiplier").is_none());
    assert_eq!(
        api(
            &app,
            "GET",
            "groups/rates",
            None,
            a["access_token"].as_str()
        )
        .await
        .0,
        200
    );
}

#[tokio::test]
async fn available_groups_and_rates_have_distinct_scopes() {
    let (_dir, app, db) = fixture().await;
    for path in ["groups/available", "groups/rates"] {
        assert_eq!(api(&app, "GET", path, None, None).await.0, 401);
    }
    let reader = login(&app, "b").await;
    let admin = login(&app, "a").await;
    let token = reader["access_token"].as_str();
    let group = |i| format!("00000000-0000-7000-8000-{i:012}");
    sqlx::query("DELETE FROM groups")
        .execute(&db)
        .await
        .unwrap();
    for (i, ord, exclusive, kind, status, deleted) in [
        (1, 2, false, "standard", "active", None),
        (2, 1, true, "standard", "active", None),
        (3, 1, false, "subscription", "active", None),
        (4, 1, false, "subscription", "active", None),
        (5, 1, true, "standard", "active", None),
        (6, 1, false, "standard", "disabled", None),
        (7, 1, false, "standard", "active", Some(1_i64)),
        (8, 1, false, "subscription", "active", None),
        (9, 1, false, "subscription", "active", None),
        (10, 1, false, "subscription", "active", None),
    ] {
        sqlx::query("INSERT INTO groups(id,name,sort_order,is_exclusive,subscription_type,status,deleted_at,platform) VALUES(?,?,?,?,?,?,?,'openai')").bind(group(i)).bind(format!("native-{i}")).bind(ord).bind(exclusive).bind(kind).bind(status).bind(deleted).execute(&db).await.unwrap();
    }
    for (owner, i) in [("b", 2), ("b", 4), ("a", 5)] {
        sqlx::query("INSERT INTO user_allowed_groups(user_id,group_id) VALUES(?,?)")
            .bind(owner)
            .bind(group(i))
            .execute(&db)
            .await
            .unwrap();
    }
    for (i, status, expires, deleted) in [
        (3, "active", 3600, None),
        (4, "active", -1, None),
        (8, "suspended", 3600, None),
        (9, "active", 3600, Some(1_i64)),
        (10, "active", 3600, None),
    ] {
        sqlx::query("INSERT INTO user_subscriptions(id,user_id,group_id,status,starts_at_us,expires_at_us,deleted_at,daily_usage) VALUES(?,'b',?,?,(unixepoch()+60)*1000000,(unixepoch()+?)*1000000,?,'1.0000000001')").bind(group(i)).bind(group(i)).bind(status).bind(expires).bind(deleted).execute(&db).await.unwrap();
    }
    sqlx::query("UPDATE groups SET config=? WHERE id=?").bind(r#"{"daily_limit_usd":1,"model_routing":{"secret":"internal"},"profit_min_margin":0.8,"video_model_prices":{"xai/grok-video":{"hd":0.015,"4k":12},"negative":{"sd":-1}}}"#).bind(group(10)).execute(&db).await.unwrap();
    sqlx::query("UPDATE groups SET rate_units=25000,i18n=? WHERE id=?")
        .bind(r#"{"en":{"name":"Translated"},"zh":{"name":"translated-zh"}}"#)
        .bind(group(1))
        .execute(&db)
        .await
        .unwrap();
    let req = Request::builder()
        .uri("/api/v1/groups/available?user_id=a")
        .header("authorization", format!("Bearer {}", token.unwrap()))
        .header("accept-language", "zh;q=0.2,en-US;q=1")
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), 200);
    let parsed: Value =
        serde_json::from_slice(&to_bytes(res.into_body(), 32768).await.unwrap()).unwrap();
    let rows = parsed["data"].as_array().unwrap();
    assert_eq!(
        rows.iter()
            .map(|r| r["id"].as_str().unwrap().to_string())
            .collect::<Vec<_>>(),
        [2, 3, 10, 1].map(group)
    );
    assert_eq!(rows[3]["name"], "Translated");
    assert_eq!(rows[3]["effective_rate_multiplier"].as_f64(), Some(2.5));
    assert_eq!(rows[2]["daily_limit_points"], rows[2]["daily_limit_usd"]);
    assert_eq!(
        rows[2]["video_model_prices"],
        json!({"grok-imagine-video":{"720p":0.015}})
    );
    assert!(rows[2].get("effective_rate_multiplier").is_none());
    for row in rows {
        for internal in [
            "profit_min_margin",
            "model_routing",
            "i18n",
            "config",
            "account_count",
        ] {
            assert!(row.get(internal).is_none());
        }
    }
    let rates = api(&app, "GET", "groups/rates", None, token).await.1;
    assert_eq!(rates["data"].as_object().unwrap().len(), 8);
    assert_eq!(rates["data"][group(5)].as_f64(), Some(1.0));
    let own = api(
        &app,
        "GET",
        "groups/available",
        None,
        admin["access_token"].as_str(),
    )
    .await
    .1;
    assert_eq!(
        own["data"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["id"].clone())
            .collect::<Vec<_>>(),
        [5, 1].map(|i| json!(group(i)))
    );
    sqlx::query("DELETE FROM user_level_assignments WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    for path in ["groups/available", "groups/rates"] {
        let (s, v) = api(&app, "GET", path, None, token).await;
        assert_eq!(s, 503);
        assert_eq!(v["reason"], "USER_LEVEL_RULES_UNAVAILABLE");
    }
}
