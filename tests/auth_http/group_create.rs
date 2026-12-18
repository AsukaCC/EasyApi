use super::*;

const PATH: &str = "admin/groups";
const SOURCE: &str = "00000000-0000-7000-8000-000000000001";

#[tokio::test]
async fn group_create_dispatch_normalizes_config_but_not_arbitrary_model_names() {
    let (_dir, app, _) = fixture().await;
    let admin = login(&app, "a").await;
    let post = |v| api(&app, "POST", PATH, Some(v), admin["access_token"].as_str());
    let config = json!({"opus_mapped_model":" vendor/GPT62_ASTRA_high ","sonnet_mapped_model":" provider/Custom-Model ","haiku_mapped_model":"vendor/gpt-5.3-codex-high","exact_model_mappings":{" ignored ":"  ","  ":"ignored"," claude-X ":"gpt61-sol-2024-02-29","A":"vendor/gpt-6.2-sol-2025-02-29"}});
    let (s,g)=post(json!({"name":"mapped","platform":"openai","messages_dispatch_model_config":config,"extra_editor_state":true})).await;
    assert_eq!(s, 200, "{g}");
    assert_eq!(
        g["data"]["messages_dispatch_model_config"],
        json!({"opus_mapped_model":"gpt-6.2-astra","sonnet_mapped_model":"provider/Custom-Model","haiku_mapped_model":"gpt-5.3-codex","exact_model_mappings":{"claude-X":"gpt-6.1-sol","A":"vendor/gpt-6.2-sol-2025-02-29"}})
    );
    let explicit = &g["data"]["messages_dispatch_model_config"];
    let (s, g) =
        post(json!({"name":"implicit openai","messages_dispatch_model_config":config})).await;
    assert_eq!(s, 200, "{g}");
    assert_eq!(g["data"]["platform"], "openai");
    assert_eq!(&g["data"]["messages_dispatch_model_config"], explicit);
    assert_eq!(post(json!({"name":"bad","messages_dispatch_model_config":{"exact_model_mappings":{"wrong":false}}})).await.0,400);
}

#[tokio::test]
async fn group_model_forwarding_create_replace_preserve_and_clear() {
    let (_dir, app, _) = fixture().await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    let rules = json!({"旧-*":"vendor/target","old":"new","*":"default"});
    let (status, created) = api(
        &app,
        "POST",
        PATH,
        Some(json!({
            "name":"forwarded","platform":"openai",
            "model_forwarding":{" 旧-* ":" vendor/target ","old":"new","*":"default"}
        })),
        token,
    )
    .await;
    assert_eq!(status, 200, "{created}");
    assert_eq!(created["data"]["model_forwarding"], rules);
    let path = format!("{PATH}/{}", created["data"]["id"].as_str().unwrap());
    let put = |body| api(&app, "PUT", &path, Some(body), token);
    for body in [
        json!({"description":"saved"}),
        json!({"model_forwarding":null}),
    ] {
        let (status, g) = put(body).await;
        assert_eq!(status, 200, "{g}");
        assert_eq!(g["data"]["model_forwarding"], rules);
    }
    for (invalid, reason) in [
        (json!({" x ":"a","x":"b"}), "INVALID_MODEL_FORWARDING"),
        (json!({"x*y":"v"}), "INVALID_MODEL_FORWARDING"),
        (json!({"x":"v*"}), "INVALID_MODEL_FORWARDING"),
        (json!({"x":"v v"}), "INVALID_MODEL_FORWARDING"),
        (json!({"x":""}), "INVALID_MODEL_FORWARDING"),
        (json!({"x":"vendor/gpt-5.4"}), "MODEL_RETIRED"),
    ] {
        let (status, e) = put(json!({"description":"lost","model_forwarding":invalid})).await;
        assert_eq!(status, 400, "{e}");
        assert_eq!(e["reason"], reason);
    }
    let (_, g) = api(&app, "GET", &path, None, token).await;
    assert_eq!(g["data"]["description"], "saved");
    assert_eq!(g["data"]["model_forwarding"], rules);
    for rules in [
        json!({"gpt-5.4":"replacement","active":"-gpt-5.4"}),
        json!({}),
    ] {
        let (status, g) = put(json!({"model_forwarding":rules})).await;
        assert_eq!(status, 200, "{g}");
        assert_eq!(g["data"]["model_forwarding"], rules);
    }
}

#[tokio::test]
async fn group_create_checks_missing_source_before_duplicate_name() {
    let (_dir, app, _) = fixture().await;
    let admin = login(&app, "a").await;
    let post = |v| api(&app, "POST", PATH, Some(v), admin["access_token"].as_str());
    assert_eq!(post(json!({"name":"taken"})).await.0, 200);
    let (s, e) = post(
        json!({"name":"taken","copy_accounts_from_group_ids":[uuid::Uuid::now_v7().to_string()]}),
    )
    .await;
    assert_eq!(s, 404);
    assert_eq!(e["reason"], "GROUP_NOT_FOUND");
}

#[tokio::test]
async fn group_create_raw_defaults_permissions_conflict_and_archived_name_reuse() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let post = |v| api(&app, "POST", PATH, Some(v), admin["access_token"].as_str());
    for (token, status) in [(None, 401), (user["access_token"].as_str(), 403)] {
        assert_eq!(
            api(&app, "POST", PATH, Some(json!({"name":"fresh"})), token)
                .await
                .0,
            status
        );
    }
    for v in [
        json!({}),
        json!({"name":""}),
        json!({"name":"bad","platform":"unknown"}),
        json!({"name":"bad","subscription_type":"other"}),
    ] {
        assert_eq!(post(v).await.0, 400);
    }
    let create = json!({"name":"fresh","id":SOURCE,"status":"inactive","sort_order":90});
    let (s, v) = post(create.clone()).await;
    assert_eq!(s, 200, "{v}");
    let g = &v["data"];
    let id = g["id"].as_str().unwrap();
    assert_eq!(uuid::Uuid::parse_str(id).unwrap().get_version_num(), 7);
    assert_ne!(id, SOURCE);
    for (k, expected) in [
        ("platform", json!("openai")),
        ("status", json!("active")),
        ("subscription_type", json!("standard")),
        ("rate_multiplier", json!(0)),
        ("sort_order", json!(0)),
        ("long_context_pricing_enabled", json!(false)),
        ("model_pricing", json!([])),
        ("daily_limit_usd", Value::Null),
        ("image_rate_multiplier", json!(1)),
        ("peak_rate_multiplier", json!(1)),
    ] {
        assert_eq!(g[k], expected, "{k}");
    }
    assert_eq!(g["created_at"], g["updated_at"]);
    let (s, err) = post(create.clone()).await;
    assert_eq!(s, 409);
    assert_eq!(err["reason"], "GROUP_EXISTS");
    assert_eq!(
        api(
            &app,
            "GET",
            &format!("{PATH}/{id}"),
            None,
            admin["access_token"].as_str()
        )
        .await
        .1["data"],
        *g
    );
    sqlx::query("UPDATE groups SET deleted_at=1 WHERE id=?")
        .bind(id)
        .execute(&db)
        .await
        .unwrap();
    let (a, b) = tokio::join!(post(create.clone()), post(create));
    assert!(matches!((a.0, b.0), (200, 409) | (409, 200)));
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM groups WHERE name='fresh'")
            .fetch_one(&db)
            .await
            .unwrap(),
        2
    );
}

#[tokio::test]
async fn group_create_copies_members_and_preserves_precision_with_atomic_failure() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let post = |v| api(&app, "POST", PATH, Some(v), admin["access_token"].as_str());
    sqlx::query("INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES ('a1','one','openai','oauth'),('a2','two','openai','apikey')").execute(&db).await.unwrap();
    sqlx::query("INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,auto_pause) SELECT id,zeroblob(50),zeroblob(32),id,0,1,1,10000,0 FROM upstream_accounts").execute(&db).await.unwrap();
    sqlx::query("INSERT INTO upstream_account_groups(account_id,group_id) SELECT id,? FROM upstream_accounts")
        .bind(SOURCE)
        .execute(&db)
        .await
        .unwrap();
    let v = json!({"name":"copy","rate_multiplier":1.2345,"i18n":{"EN-us":{"name":" Group "}},"subscription_type":"subscription","daily_limit_points":"2.00000001","weekly_limit_points":null,"image_price_1k":0,"require_oauth_only":true,"model_pricing":[{"models":["demo"],"input_price":0.00000000125}],"model_routing_enabled":true,"copy_accounts_from_group_ids":[SOURCE,SOURCE]});
    let (s, result) = post(v.clone()).await;
    assert_eq!(s, 200, "{result}");
    let g = &result["data"];
    for (k, expected) in [
        ("i18n", json!({"en-US":{"name":"Group"}})),
        ("model_routing_enabled", json!(false)),
        ("account_count", json!(1)),
        ("rate_multiplier", json!(1.2345)),
        ("daily_limit_usd", json!(2.00000001)),
        ("weekly_limit_points", json!(0)),
        ("monthly_limit_points", Value::Null),
        ("image_price_1k", json!(0)),
    ] {
        assert_eq!(g[k], expected, "{k}");
    }
    assert_eq!(g["model_pricing"][0]["input_price"], json!(0.00000000125));
    assert!(g.get("active_account_count").is_none());
    let id = g["id"].as_str().unwrap();
    assert_eq!(
        api(
            &app,
            "GET",
            &format!("{PATH}/{id}"),
            None,
            admin["access_token"].as_str()
        )
        .await
        .1["data"]["active_account_count"],
        1
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>(
            "SELECT account_id FROM upstream_account_groups WHERE group_id=?"
        )
        .bind(id)
        .fetch_all(&db)
        .await
        .unwrap(),
        ["a1"]
    );
    sqlx::query("CREATE TRIGGER broken_link BEFORE INSERT ON upstream_account_groups BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    let mut fail = v;
    fail["name"] = json!("lost");
    assert_eq!(post(fail).await.0, 500);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM groups WHERE name='lost'")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM upstream_account_groups WHERE group_id=?"
        )
        .bind(SOURCE)
        .fetch_one(&db)
        .await
        .unwrap(),
        2
    );
}

#[tokio::test]
async fn group_create_validates_platform_defaults_and_create_only_constraints() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let post = |v| api(&app, "POST", PATH, Some(v), admin["access_token"].as_str());
    let no_match = uuid::Uuid::now_v7().to_string();
    for (mut body, status, reason) in [
        (
            json!({"platform":"openai","codex_models_manifest_config":{"enabled":true}}),
            400,
            "INVALID_CODEX_MODELS_MANIFEST_CONFIG",
        ),
        (
            json!({"platform":"gemini","profit_control_enabled":true}),
            400,
            "",
        ),
        (
            json!({"profit_control_enabled":true,"profit_min_margin":0.9,"profit_safety_buffer":0.1}),
            400,
            "",
        ),
        (json!({"peak_rate_enabled":true}), 400, ""),
        (
            json!({"subscription_type":"subscription","peak_rate_enabled":true,"peak_start":"8:00","peak_end":"7:00"}),
            400,
            "",
        ),
        (json!({"rate_multiplier":-1}), 500, ""),
        (json!({"i18n":{"en":{},"EN":{}}}), 400, "INVALID_GROUP_I18N"),
        (
            json!({"copy_accounts_from_group_ids":[no_match]}),
            404,
            "GROUP_NOT_FOUND",
        ),
        (
            json!({"platform":"gemini","copy_accounts_from_group_ids":[SOURCE]}),
            400,
            "",
        ),
    ] {
        body["name"] = json!("invalid");
        let (s, v) = post(body).await;
        assert_eq!(s, status, "{v}");
        assert_eq!(v["reason"].as_str().unwrap_or(""), reason, "{v}");
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM groups WHERE name='invalid'")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    for retired in ["grok", "anthropic", "composite"] {
        let (s, e) = post(json!({"name":"retired","platform":retired})).await;
        assert_eq!(s, 400);
        assert_eq!(e["message"], "Invalid group platform");
    }
    let (s, g) =
        post(json!({"name":"no-images","allow_image_generation":false,"image_count_billing":true}))
            .await;
    assert_eq!(s, 200);
    assert_eq!(g["data"]["allow_image_generation"], false);
    assert_eq!(g["data"]["image_count_billing"], false);
}
