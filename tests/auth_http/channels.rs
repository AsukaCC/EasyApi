use super::*;

const ROOT: &str = "admin/channels";
const GROUP: &str = "00000000-0000-7000-8000-000000000001";

#[tokio::test]
async fn original_form_list_patch_and_binding_conflict() {
    let (_dir, app, _) = fixture().await;
    let session = login(&app, "a").await;
    let token = session["access_token"].as_str();
    let form = json!({"name":"A%_","description":"一组","billing_model_source":"channel_mapped",
        "group_ids":[GROUP],"model_pricing":[],"restrict_models":false,"model_mapping":{"openai":{"public-*":"fixture-channel"}},
        "features_config":{"web_search_emulation":{"openai":false}},
        "apply_pricing_to_account_stats":false,"account_stats_pricing_rules":[]});
    let (s, created) = api(&app, "POST", ROOT, Some(form.clone()), token).await;
    assert_eq!(s, 200, "{created}");
    let first = &created["data"];
    for (k, v) in form.as_object().unwrap() {
        assert_eq!(&first[k], v);
    }
    let path = format!("{ROOT}/{}", first["id"].as_str().unwrap());
    assert_eq!(api(&app, "GET", &path, None, token).await.1["data"], *first);
    assert_eq!(
        api(&app, "POST", ROOT, Some(form), token).await.1["reason"],
        "CHANNEL_EXISTS"
    );
    let (_, updated) = api(
        &app,
        "PUT",
        &path,
        Some(
            json!({"status":"disabled","features_config":{"web_search_emulation":{"openai":true}}}),
        ),
        token,
    )
    .await;
    assert_eq!(
        updated["data"]["features_config"],
        json!({"web_search_emulation":{"openai":true}})
    );
    let (_, second) = api(
        &app,
        "POST",
        ROOT,
        Some(json!({"name":"Axx","description":"saved"})),
        token,
    )
    .await;
    let other = format!("{ROOT}/{}", second["data"]["id"].as_str().unwrap());
    let (s, err) = api(
        &app,
        "PUT",
        &other,
        Some(json!({"description":"lost","group_ids":[GROUP]})),
        token,
    )
    .await;
    assert_eq!(s, 409);
    assert_eq!(err["reason"], "GROUP_ALREADY_IN_CHANNEL");
    assert_eq!(
        api(&app, "GET", &other, None, token).await.1["data"]["description"],
        "saved"
    );
    let (_, page) = api(
        &app,
        "GET",
        "admin/channels?search=%25_&status=disabled",
        None,
        token,
    )
    .await;
    assert_eq!(page["data"]["items"], json!([updated["data"]]));
    for (patch, expected) in [
        (
            json!({"legacy":1}),
            json!({"legacy":1,"web_search_emulation":{"openai":true}}),
        ),
        (
            json!({"web_search_emulation":{}}),
            json!({"web_search_emulation":{}}),
        ),
    ] {
        let (_, v) = api(
            &app,
            "PUT",
            &path,
            Some(json!({"features_config":patch,"group_ids":null})),
            token,
        )
        .await;
        assert_eq!(v["data"]["features_config"], expected);
        assert_eq!(v["data"]["group_ids"], json!([GROUP]));
    }
    assert_eq!(
        api(&app, "DELETE", &path, None, token).await.1["data"]["message"],
        "Channel deleted successfully"
    );
    assert_eq!(
        api(&app, "DELETE", &path, None, token).await.1["reason"],
        "CHANNEL_NOT_FOUND"
    );
    assert_eq!(
        api(
            &app,
            "PUT",
            &other,
            Some(json!({"group_ids":[GROUP]})),
            token
        )
        .await
        .0,
        200
    );
    assert_eq!(
        api(&app, "PUT", &other, Some(json!({"group_ids":[]})), token)
            .await
            .1["data"]["group_ids"],
        json!([])
    );
}

#[tokio::test]
async fn concurrent_channel_creates_have_one_owner_and_check_permissions() {
    let (_dir, app, _) = fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let token = admin["access_token"].as_str();
    let create = |name| {
        api(
            &app,
            "POST",
            ROOT,
            Some(json!({"name":name,"group_ids":[GROUP]})),
            token,
        )
    };
    let (a, b) = tokio::join!(create("a"), create("b"));
    let mut statuses = [a.0, b.0];
    statuses.sort();
    assert_eq!(statuses, [200, 409]);
    assert_eq!(
        api(&app, "GET", ROOT, None, token).await.1["data"]["total"],
        1
    );
    assert_eq!(
        api(&app, "GET", ROOT, None, user["access_token"].as_str())
            .await
            .0,
        403
    );
    assert_eq!(
        api(&app, "GET", "admin/channels/invalid", None, token)
            .await
            .1["reason"],
        "INVALID_CHANNEL_ID"
    );
    for (policy, status) in [
        (json!({"global_permissions":["models.defaults.read"]}), 403),
        (json!({"full_access":true}), 200),
    ] {
        let (s,key)=api(&app,"POST","admin/settings/admin-api-keys",Some(json!({"name":format!("channel-{status}"),"enabled":true,"policy":policy,"confirm_full_access":true})),token).await;
        assert_eq!(s, 200, "{key}");
        let request = Request::get("/api/v1/admin/channels")
            .header("x-api-key", key["data"]["key"].as_str().unwrap())
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            app.clone()
                .oneshot(request)
                .await
                .unwrap()
                .status()
                .as_u16(),
            status
        );
    }
}

#[tokio::test]
async fn channel_prices_and_stats_rules_round_trip_without_group_editor_normalization() {
    let (_dir, app, _) = fixture().await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    let time = json!({"timezone":"Asia/Shanghai","periods":[{"start_time":"22:00","end_time":"00:00","multiplier":1.25}]});
    let card =
        json!({"models":["claude-3.5-*"],"input_price":0.00000001234567,"time_pricing":time});
    let stats = json!({"name":"video","group_ids":[GROUP],"pricing":[{"models":["video"],"billing_mode":"video","per_request_price":2}]});
    let (s, body) = api(
        &app,
        "POST",
        ROOT,
        Some(json!({"name":"prices","model_pricing":[card],"account_stats_pricing_rules":[stats]})),
        token,
    )
    .await;
    assert_eq!(s, 200, "{body}");
    let price = &body["data"]["model_pricing"][0];
    assert_eq!(price["platform"], "openai");
    assert_eq!(price["time_pricing"], time);
    assert_eq!(price["input_price"].as_f64(), Some(0.000000012346));
    assert!(price.get("created_at").is_none());
    assert_eq!(
        body["data"]["account_stats_pricing_rules"][0]["pricing"][0]["billing_mode"],
        "video"
    );
    let path = format!("{ROOT}/{}", body["data"]["id"].as_str().unwrap());
    for (patch, reason) in [
        (
            json!({"model_pricing":[card,{"models":["Claude-3-5-sonnet"]}]}),
            "MODEL_PATTERN_CONFLICT",
        ),
        (
            json!({"model_mapping":{"openai":{"A*":"one","a1":"two"}}}),
            "MAPPING_PATTERN_CONFLICT",
        ),
        (
            json!({"account_stats_pricing_rules":[{"group_ids":[GROUP],"pricing":[card]}]}),
            "ACCOUNT_STATS_TIME_PRICING_UNSUPPORTED",
        ),
        (
            json!({"model_pricing":[{"models":["m"],"time_pricing":{"timezone":"Local","periods":time["periods"]}}]}),
            "INVALID_TIME_PRICING",
        ),
    ] {
        let (s, e) = api(&app, "PUT", &path, Some(patch), token).await;
        assert_eq!(s, 400, "{e}");
        assert_eq!(e["reason"], reason);
    }
    assert_eq!(api(&app, "GET", &path, None, token).await.1, body);
}

#[tokio::test]
async fn publishing_pending_policies_preserves_old_bindings_and_rates() {
    let (_dir, app, _) = fixture().await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    let (_, body) = api(
        &app,
        "POST",
        ROOT,
        Some(json!({"name":"plain","group_ids":[GROUP]})),
        token,
    )
    .await;
    let path = format!("{ROOT}/{}", body["data"]["id"].as_str().unwrap());
    let bridge = json!({"codex_image_generation_bridge":{"openai":true},
        "web_search_emulation":{"openai":true,"opencode_go":true,"minimax":true,"zhipu":true,"command_code":true}});
    let (status, saved) = api(
        &app,
        "PUT",
        &path,
        Some(json!({"features_config":bridge})),
        token,
    )
    .await;
    assert_eq!(status, 200, "{saved}");
    assert_eq!(saved["data"]["features_config"], bridge);
    let pending = json!({"features_config":{"web_search_emulation":{"unknown":true}}});
    assert_eq!(api(&app, "PUT", &path, Some(pending), token).await.0, 501);
    assert_eq!(api(&app, "GET", &path, None, token).await.1, saved);
    let policy = json!({"features_config":{"web_search_emulation":{"anthropic":true}}});
    assert_eq!(api(&app, "PUT", &path, Some(policy), token).await.0, 200);
}

#[tokio::test]
async fn sync_channel_models_uses_the_provider_catalog_and_admin_permissions() {
    let (_dir, app, _) = fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let path = "admin/channels/pricing/sync-models";
    let query = format!("{path}?platform=%20OpEnAI%20");
    let jwt = admin["access_token"].as_str();
    assert_eq!(
        api(&app, "GET", &query, None, user["access_token"].as_str())
            .await
            .0,
        403
    );
    let (status, body) = api(&app, "GET", &query, None, jwt).await;
    assert_eq!(status, 200, "{body}");
    let names: Vec<String> = serde_json::from_value(body["data"]["models"].clone()).unwrap();
    assert!(names.windows(2).all(|w| w[0] < w[1]));
    assert!(names.iter().any(|s| s == "gpt-4.1-mini"));
    assert!(
        !names
            .iter()
            .any(|s| s.starts_with("gpt-5.4") || s.starts_with("claude"))
    );
    for (suffix, reason) in [
        ("", "MISSING_PARAMETER"),
        ("?platform=gemini", "UNSUPPORTED_PLATFORM"),
    ] {
        let (status, body) = api(&app, "GET", &format!("{path}{suffix}"), None, jwt).await;
        assert_eq!(status, 400);
        assert_eq!(body["reason"], reason);
        assert_eq!(body["metadata"]["param"], "platform");
    }
}

#[tokio::test]
async fn channel_editor_fills_default_prices_from_the_offline_catalog() {
    let (_dir, app, _) = fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let token = admin["access_token"].as_str();
    let path = "admin/channels/model-pricing";
    let image = format!("{path}?model=%20OpenAI%2FGPT-IMAGE-1%20");
    assert_eq!(
        api(&app, "GET", &image, None, user["access_token"].as_str())
            .await
            .0,
        403
    );
    let (status, body) = api(&app, "GET", &image, None, token).await;
    assert_eq!(status, 200, "{body}");
    let data = &body["data"];
    assert_eq!(data["found"], true);
    for (field, expected) in [
        ("input_price", 0.000005),
        ("output_price", 0.0),
        ("cache_read_price", 0.00000125),
        ("cache_write_price", 0.0),
        ("image_input_price", 0.00001),
        ("image_output_price", 0.00004),
        ("image_cache_read_price", 0.0000025),
    ] {
        assert_eq!(data[field].as_f64(), Some(expected), "{field}");
    }
    assert_eq!(data.get("cache_write_1h_price"), Some(&Value::Null));
    assert!(data.get("cache_write_12h_price").is_none());

    for (name, field, price) in [
        (
            "claude-haiku-4-5-20990101",
            "cache_write_1h_price",
            0.000002,
        ),
        ("models%2Fgemini-3.6-flash-high", "input_price", 0.0000015),
        (
            "claude-fable-5-2-thinking",
            "cache_write_1h_price",
            0.000016,
        ),
        ("claude-sonnet-5-5", "input_price", 0.000002),
        ("gpt-6-astra", "cache_write_price", 0.0000125),
        ("gpt-5.3-codex-spark-custom", "input_price", 0.00000125),
        ("gpt-image-2.6-flare", "image_output_price", 0.00003),
        ("deepseek-chat", "input_price", 0.00000022),
        ("GLM-4.7-Flash", "input_price", 0.0),
        ("GLM-4.7-FlashX", "input_price", 0.00000007),
        ("coding%2Fk3-256k", "output_price", 0.000015),
        (
            "minimax-m2-7-highspeed-preview",
            "cache_read_price",
            0.00000006,
        ),
        (
            "doubao-embedding-vision-251215",
            "image_input_price",
            0.000000252,
        ),
        ("qwen3-reranker-0-6b", "input_price", 0.00000001),
        ("grok-4.7-latest", "cache_read_price", 0.0000005),
        ("x-ai%2Fgrok-5-preview", "cache_read_price", 0.0000003),
        ("jev-latest", "input_price", 0.000000042),
        ("vendor%2Fdeepseek-chat", "input_price", 0.00000028),
    ] {
        let (status, body) = api(&app, "GET", &format!("{path}?model={name}"), None, token).await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["data"][field].as_f64(), Some(price), "{name}");
    }
    for name in [
        "gpt-5.4-mini",
        "unlisted-model",
        "grok-5-video",
        "kimi-k30",
        "qwen3-reranker-8b-preview",
    ] {
        let (s, b) = api(&app, "GET", &format!("{path}?model={name}"), None, token).await;
        assert_eq!(s, 200);
        assert_eq!(b["data"], json!({"found":false}));
    }
    let (s, b) = api(&app, "GET", &format!("{path}?model=%20"), None, token).await;
    assert_eq!(s, 400);
    assert_eq!(b["reason"], "MISSING_PARAMETER");
    assert_eq!(b["metadata"]["param"], "model");
}
