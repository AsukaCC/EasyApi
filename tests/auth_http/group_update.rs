use super::*;

const ID: &str = "00000000-0000-7000-8000-000000000001";

#[tokio::test]
async fn group_reasoning_policy_replaces_valid_rules_and_rejects_invalid_edits() {
    let (_dir, app, _) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let create = |v| api(&app, "POST", "admin/groups", Some(v), jwt);
    let (s,group)=create(json!({"name":"policy","platform":"openai","max_reasoning_effort":" Extra-High ","max_reasoning_effort_over_limit":" DENY ","reasoning_effort_mappings":[{"from":"NONE","to":"high","model":" Demo " }]})).await;
    assert_eq!(s, 200, "{group}");
    assert_eq!(group["data"]["max_reasoning_effort"], "xhigh");
    assert_eq!(group["data"]["max_reasoning_effort_over_limit"], "deny");
    let initial = json!([{"from":"none","to":"high","model":"Demo","match_type":"exact"}]);
    assert_eq!(group["data"]["reasoning_effort_mappings"], initial);
    let path = format!("admin/groups/{}", group["data"]["id"].as_str().unwrap());
    let put = |v| api(&app, "PUT", &path, Some(v), jwt);
    for (reason, message, mut bad) in [
        (
            "INVALID_MAX_REASONING_EFFORT",
            r#"reasoning effort "none" is not supported for platform "openai"; allowed values: minimal, low, medium, high, xhigh, max, ultra"#,
            json!({"max_reasoning_effort":"none"}),
        ),
        (
            "INVALID_MAX_REASONING_EFFORT_OVER_LIMIT",
            r#"reasoning effort over-limit action "drop" is not supported; allowed values: downgrade, deny"#,
            json!({"max_reasoning_effort_over_limit":"drop"}),
        ),
        (
            "INVALID_REASONING_EFFORT_MAPPING",
            r#"duplicate reasoning effort mapping source "none" for exact model "a""#,
            json!({"reasoning_effort_mappings":[{"from":"none","to":"low","model":"a"},{"from":"NONE","to":"high","model":"A","match_type":"exact"}]}),
        ),
        (
            "INVALID_REASONING_EFFORT_MAPPING",
            "reasoning effort mappings cannot exceed 64 entries",
            json!({"reasoning_effort_mappings":vec![json!({"from":"low","to":"high"});65]}),
        ),
        (
            "INVALID_REASONING_EFFORT_MAPPING",
            "reasoning effort mapping 2 contains an empty or unknown value",
            json!({"reasoning_effort_mappings":[{"from":"low","to":"high"},null]}),
        ),
        (
            "INVALID_REASONING_EFFORT_MAPPING",
            r#"reasoning effort mapping 1: invalid match_type "glob""#,
            json!({"reasoning_effort_mappings":[{"from":"low","to":"high","model":"demo","match_type":"GLOB"}]}),
        ),
        (
            "INVALID_REASONING_EFFORT_MAPPING",
            "reasoning effort mapping 1 model cannot exceed 200 characters",
            json!({"reasoning_effort_mappings":[{"from":"low","to":"high","model":"字".repeat(67)}]}),
        ),
    ] {
        bad["description"] = json!("discard");
        let (s, e) = put(bad).await;
        assert_eq!(s, 400, "{e}");
        assert_eq!(e["reason"], reason);
        assert_eq!(e["message"], message);
    }
    let (s,g)=put(json!({"max_reasoning_effort":"","max_reasoning_effort_over_limit":"","reasoning_effort_mappings":null})).await;
    assert_eq!(s, 200);
    assert_eq!(g["data"]["max_reasoning_effort"], "");
    assert_eq!(g["data"]["max_reasoning_effort_over_limit"], "downgrade");
    assert_eq!(g["data"]["reasoning_effort_mappings"], initial);
    assert_ne!(g["data"]["description"], "discard");
    assert_eq!(
        put(json!({"reasoning_effort_mappings":[]})).await.1["data"]["reasoning_effort_mappings"],
        json!([])
    );
    let (s, e) = create(
        json!({"name":"wrong-platform","platform":"anthropic","max_reasoning_effort":"low"}),
    )
    .await;
    assert_eq!(s, 400);
    assert_eq!(e["message"], "Invalid group platform");
}

#[tokio::test]
async fn fallback_groups_check_chains_and_revalidate_invalid_request_targets() {
    let (_dir, app, _) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let create = |v| api(&app, "POST", "admin/groups", Some(v), jwt);
    let update = async |id: &str, v: Value| {
        api(&app, "PUT", &format!("admin/groups/{id}"), Some(v), jwt).await
    };
    let (s, g) = create(json!({"name":"fallback target","platform":"openai"})).await;
    assert_eq!(s, 200, "{g}");
    let target = g["data"]["id"].as_str().unwrap();
    let (s, g) = create(json!({"name":"fallback source","fallback_group_id":target})).await;
    assert_eq!(s, 200, "{g}");
    let source = g["data"]["id"].as_str().unwrap();
    assert_eq!(g["data"]["fallback_group_id"], target);
    assert!(g["data"]["fallback_group_id_on_invalid_request"].is_null());
    assert_eq!(
        update(target, json!({"fallback_group_id":source})).await.0,
        500
    );
    assert_eq!(
        update(
            target,
            json!({"fallback_group_id_on_invalid_request":source})
        )
        .await
        .0,
        500
    );
    assert_eq!(
        update(source, json!({"subscription_type":"subscription","fallback_group_id_on_invalid_request":target}))
            .await
            .0,
        500
    );
    assert_eq!(update(source, json!({"platform":"anthropic"})).await.0, 400);
    let after = api(&app, "GET", &format!("admin/groups/{source}"), None, jwt).await;
    assert_eq!(after.1["data"]["platform"], "openai");
    let (s, g) = update(
        source,
        json!({"fallback_group_id":null,"fallback_group_id_on_invalid_request":null}),
    )
    .await;
    assert_eq!(s, 200);
    assert_eq!(g["data"]["fallback_group_id"], target);
    assert!(g["data"]["fallback_group_id_on_invalid_request"].is_null());
    let (s,g)=update(source,json!({"subscription_type":"subscription","fallback_group_id":"","fallback_group_id_on_invalid_request":""})).await;
    assert_eq!(s, 200);
    assert_eq!(g["data"]["fallback_group_id"], Value::Null);
    assert_eq!(
        g["data"]["fallback_group_id_on_invalid_request"],
        Value::Null
    );
    assert_eq!(
        update(target, json!({"claude_code_only":true})).await.0,
        200
    );
    assert_eq!(
        update(source, json!({"fallback_group_id":target})).await.0,
        500
    );
    assert_eq!(
        update(source, json!({"fallback_group_id":uuid::Uuid::now_v7()}))
            .await
            .0,
        404
    );
}

#[tokio::test]
async fn video_model_price_edits_replace_preserve_or_clear_the_table() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let path = format!("admin/groups/{ID}");
    let put = |v| api(&app, "PUT", &path, Some(v), jwt);
    let old = json!({"xai/grok-video":{"hd":0.123},"old-only":{"480p":2}});
    sqlx::query(
        "UPDATE groups SET config=json_set(config,'$.video_model_prices',json(?)) WHERE id=?",
    )
    .bind(old.to_string())
    .bind(ID)
    .execute(&db)
    .await
    .unwrap();
    for body in [
        json!({"description":"keep"}),
        json!({"video_model_prices":null}),
    ] {
        assert_eq!(put(body).await.0, 200);
        let raw: String = sqlx::query_scalar(
            "SELECT json_extract(config,'$.video_model_prices') FROM groups WHERE id=?",
        )
        .bind(ID)
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(serde_json::from_str::<Value>(&raw).unwrap(), old);
    }
    let (s, g) = put(json!({"video_model_prices":{
        "grok-video":{"480p":1,"sd":0,"hd":3,"fhd":-1,"4K":99},
        "xai/grok-video":{"720":0.0123456789},"extra":null,"Custom":{"fhd":null}
    }}))
    .await;
    assert_eq!(s, 200, "{g}");
    let prices = json!({"grok-imagine-video":{"480p":0,"720p":0.0123456789},"custom":{"1080p":0}});
    assert_eq!(g["data"]["video_model_prices"], prices);
    assert_eq!(
        put(json!({"description":"discard","video_model_prices":{"x":{"720p":"bad"}}}))
            .await
            .0,
        400
    );
    let (_, g) = api(&app, "GET", &path, None, jwt).await;
    assert_eq!(g["data"]["description"], "keep");
    assert_eq!(g["data"]["video_model_prices"], prices);
    let (s, g) = put(json!({"video_model_prices":{}})).await;
    assert_eq!(s, 200);
    assert!(g["data"].get("video_model_prices").is_none());
}

#[tokio::test]
async fn group_translations_replace_as_a_set_and_keep_imported_data_on_omission() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let path = format!("admin/groups/{ID}");
    let put = |v| api(&app, "PUT", &path, Some(v), jwt);
    let old = r#"{"EN":{"name":"Imported"}}"#;
    sqlx::query("UPDATE groups SET i18n=? WHERE id=?")
        .bind(old)
        .bind(ID)
        .execute(&db)
        .await
        .unwrap();
    for body in [json!({"description":"base"}), json!({"i18n":null})] {
        assert_eq!(put(body).await.0, 200);
        let raw: String = sqlx::query_scalar("SELECT i18n FROM groups WHERE id=?")
            .bind(ID)
            .fetch_one(&db)
            .await
            .unwrap();
        assert_eq!(raw, old);
    }
    let max_name = "名".repeat(100);
    let (status,g)=put(json!({"i18n":{"ZH-hant-tw":{"name":max_name,"description":" 說明 "},"de":null,"es":{"name":" ","description":null}}})).await;
    assert_eq!(status, 200, "{g}");
    let saved = json!({"zh-Hant-TW":{"name":max_name,"description":"說明"}});
    assert_eq!(g["data"]["i18n"], saved);
    for bad in [
        json!({"en":{},"EN":null}),
        json!({"en_US":{}}),
        json!({"zh":{"name":"名".repeat(101)}}),
    ] {
        let (status, e) = put(json!({"description":"discard","i18n":bad})).await;
        assert_eq!(status, 400);
        assert_eq!(e["reason"], "INVALID_GROUP_I18N");
    }
    let (_, g) = api(&app, "GET", &path, None, jwt).await;
    assert_eq!(g["data"]["description"], "base");
    assert_eq!(g["data"]["i18n"], saved);
    let (status, g) = put(json!({"i18n":{}})).await;
    assert_eq!(status, 200);
    assert!(g["data"].get("i18n").is_none());
}

#[tokio::test]
async fn dispatch_settings_follow_the_edited_group_platform() {
    let (_dir, app, _) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    for platform in ["openai", "composite", "anthropic"] {
        let (s, g) = api(
            &app,
            "POST",
            "admin/groups",
            Some(json!({"name":platform,"platform":platform})),
            jwt,
        )
        .await;
        if platform != "openai" {
            assert_eq!(s, 400);
            assert_eq!(g["message"], "Invalid group platform");
            continue;
        }
        assert_eq!(s, 200, "{g}");
        let path = format!("admin/groups/{}", g["data"]["id"].as_str().unwrap());
        let put = |v| api(&app, "PUT", &path, Some(v), jwt);
        let (s,g)=put(json!({"allow_live":true,"allow_messages_dispatch":true,"ccs_codex_ws_enabled":true,
            "force_openai_fast":true,"force_openai_ultrafast":true,"free_openai_fast":true,
            "default_mapped_model":"custom","messages_dispatch_model_config":{"haiku_mapped_model":" vendor/GPT62_ASTRA_high "}})).await;
        assert_eq!(s, 200, "{g}");
        for k in [
            "allow_live",
            "allow_messages_dispatch",
            "ccs_codex_ws_enabled",
        ] {
            assert_eq!(g["data"][k], true, "{k}");
        }
        for k in [
            "force_openai_fast",
            "force_openai_ultrafast",
            "free_openai_fast",
        ] {
            assert_eq!(g["data"][k], true, "{k}");
        }
        let (mapped, config) = ("custom", json!({"haiku_mapped_model":"gpt-6.2-astra"}));
        assert_eq!(g["data"]["default_mapped_model"], mapped);
        assert_eq!(g["data"]["messages_dispatch_model_config"], config);
        let (s, g) = put(json!({"allow_live":false,"messages_dispatch_model_config":null})).await;
        assert_eq!(s, 200);
        assert_eq!(g["data"]["allow_live"], false);
        assert_eq!(g["data"]["messages_dispatch_model_config"], config);
        assert_eq!(
            put(json!({"description":"discard","allow_live":"yes"}))
                .await
                .0,
            400
        );
        assert_ne!(
            api(&app, "GET", &path, None, jwt).await.1["data"]["description"],
            "discard"
        );
        assert_eq!(
            put(json!({"messages_dispatch_model_config":{}})).await.1["data"]["messages_dispatch_model_config"],
            json!({})
        );
    }
}

#[tokio::test]
async fn group_update_validates_merged_policy_and_rolls_back_all_fields() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let path = format!("admin/groups/{ID}");
    let put = |v| api(&app, "PUT", &path, Some(v), jwt);
    let get = || api(&app, "GET", &path, None, jwt);
    let account = uuid::Uuid::now_v7().to_string();
    sqlx::query("UPDATE groups SET platform='openai',admin_config=json_set(admin_config,'$.codex_models_manifest_config',json('{\"enabled\":true,\"account_ids\":[\"missing\"]}'))").execute(&db).await.unwrap();
    sqlx::query("INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES(?,'fixture','openai','apikey')").bind(&account).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,auto_pause,schedulable) VALUES(?,zeroblob(50),zeroblob(32),'fixture',0,1,1,10000,0,0)").bind(&account).execute(&db).await.unwrap();
    let good=put(json!({"description":"current","subscription_type":"subscription","peak_rate_enabled":true,"peak_start":"9:15","peak_end":"15:00","peak_rate_multiplier":0,"profit_control_enabled":true,"profit_min_margin":0.2345,"profit_safety_buffer":0.1})).await;
    assert_eq!(good.0, 200, "{}", good.1);
    assert_eq!(
        good.1["data"]["codex_models_manifest_config"]["account_ids"],
        json!(["missing"])
    );
    for (mut v, status, reason) in [
        (
            json!({"codex_models_manifest_config":{"enabled":true,"account_ids":[account]}}),
            400,
            "INVALID_CODEX_MODELS_MANIFEST_CONFIG",
        ),
        (json!({"peak_end":"8:59"}), 400, "INVALID_PEAK_RATE_CONFIG"),
        (json!({"profit_safety_buffer":0.9}), 500, ""),
        (json!({"copy_accounts_from_group_ids":[ID]}), 500, ""),
    ] {
        v["description"] = json!("lost");
        let (s, e) = put(v).await;
        assert_eq!(s, status, "{e}");
        if !reason.is_empty() {
            assert_eq!(e["reason"], reason);
        }
        assert_eq!(get().await.1, good.1);
    }
    sqlx::query("INSERT INTO upstream_account_groups(account_id,group_id) VALUES(?,?)")
        .bind(&account)
        .bind(ID)
        .execute(&db)
        .await
        .unwrap();
    let (s,v)=put(json!({"codex_models_manifest_config":{"enabled":true,"account_ids":[format!(" {account} "),"",account],"fallback_to_scheduler":true},"models_list_config":{"enabled":true,"models":[" a ","a","b"]},"subscription_type":"standard"})).await;
    assert_eq!(s, 200);
    assert_eq!(
        v["data"]["codex_models_manifest_config"]["account_ids"],
        json!([account])
    );
    assert_eq!(v["data"]["models_list_config"]["models"], json!(["a", "b"]));
    assert_eq!(v["data"]["peak_rate_enabled"], false);
    sqlx::query("UPDATE upstream_account_data SET status='inactive'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        put(json!({"codex_models_manifest_config":v["data"]["codex_models_manifest_config"]}))
            .await
            .0,
        400
    );
    let (s, v) =
        put(json!({"codex_models_manifest_config":{"enabled":false,"account_ids":[account]}}))
            .await;
    assert_eq!(s, 200);
    assert_eq!(
        v["data"]["codex_models_manifest_config"]["account_ids"],
        json!([account])
    );
    let before = get().await.1;
    let (s, switched) = put(json!({"platform":"gemini","allow_live":true})).await;
    assert_eq!(s, 400, "{switched}");
    let read = get().await.1;
    assert_eq!(read, before);
    assert_eq!(read["data"]["platform"], "openai");
    assert_eq!(read["data"]["allow_live"], false);
    assert_eq!(
        read["data"]["codex_models_manifest_config"]["enabled"],
        false
    );
    assert_eq!(read["data"]["profit_control_enabled"], true);
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM upstream_account_groups WHERE group_id=? AND account_id=?"
        )
        .bind(ID)
        .bind(&account)
        .fetch_one(&db)
        .await
        .unwrap(),
        1
    );
    assert_eq!(
        put(json!({"platform":"unknown","allow_live":true})).await.0,
        400
    );
    assert_eq!(get().await.1, read);
    assert_eq!(
        put(json!({"platform":"openai","allow_live":true})).await.1["data"]["allow_live"],
        true
    );
    sqlx::query("UPDATE users SET role='user' WHERE id='a'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(put(json!({})).await.0, 401);
}

#[tokio::test]
async fn group_update_limits_and_prices_preserve_distinct_wire_semantics() {
    let (_dir, app, db) = fixture().await;
    let path = format!("admin/groups/{ID}");
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let put = |v| api(&app, "PUT", &path, Some(v), jwt);
    let get = || api(&app, "GET", &path, None, jwt);
    for (token, expected) in [(None, 401), (user["access_token"].as_str(), 403)] {
        assert_eq!(
            api(
                &app,
                "PUT",
                &path,
                Some(json!({"daily_limit_usd":0})),
                token
            )
            .await
            .0,
            expected
        );
    }
    sqlx::query("UPDATE groups SET config=json_set(config,'$.daily_limit_usd',11,'$.monthly_limit_usd',3,'$.image_price_1k',5,'$.x_migration',42)").execute(&db).await.unwrap();
    let (s,v)=put(json!({"name":"edited","description":"fixture","rate_multiplier":0.3456,"daily_limit_points":" 2.00000001 ","daily_limit_usd":2.00000001,"weekly_limit_points":null,"image_price_1k":null,"image_price_2k":0})).await;
    assert_eq!(s, 200, "{v}");
    let g = &v["data"];
    assert_eq!(g["weekly_limit_usd"], 0);
    assert_eq!(g["daily_limit_points"], json!(2.00000001));
    assert_eq!(g["monthly_limit_points"], 3);
    assert_eq!(g["image_price_1k"], 5);
    assert_eq!(g["image_price_2k"], 0);
    assert_eq!(g["rate_multiplier"], json!(0.3456));
    assert_eq!(get().await.1["data"], *g);
    for invalid in [
        json!({"weekly_limit_points":null,"weekly_limit_usd":0}),
        json!({"monthly_limit_points":1.00000001,"monthly_limit_usd":1.00000002}),
        json!({"daily_limit_points":true}),
        json!({"image_price_1k":"1"}),
        json!({"daily_limit_usd":"NaN"}),
    ] {
        let mut bad = invalid;
        bad["name"] = json!("never committed");
        assert_eq!(put(bad).await.0, 400);
        assert_eq!(get().await.1["data"], *g);
    }
    let (s, v) =
        put(json!({"daily_limit_points":-1,"monthly_limit_points":" ","image_price_1k":-1})).await;
    assert_eq!(s, 200);
    assert!(v["data"]["daily_limit_usd"].is_null());
    assert_eq!(v["data"]["monthly_limit_usd"], 0);
    assert!(v["data"]["image_price_1k"].is_null());
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT json_extract(config,'$.x_migration') FROM groups")
            .fetch_one(&db)
            .await
            .unwrap(),
        42
    );
    let (a, b) = tokio::join!(
        put(json!({"description":"concurrent"})),
        put(json!({"video_price_720p":5.00000001}))
    );
    assert_eq!((a.0, b.0), (200, 200));
    let last = get().await.1;
    assert_eq!(last["data"]["description"], "concurrent");
    assert_eq!(last["data"]["video_price_720p"], json!(5.00000001));
    sqlx::query("CREATE TRIGGER fail_group_write AFTER UPDATE ON groups BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    assert_eq!(put(json!({"description":"rollback"})).await.0, 503);
    assert_eq!(get().await.1, last);
}
