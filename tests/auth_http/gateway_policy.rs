use super::*;

const ENDPOINT: &str = "admin/gateway/policy";

#[tokio::test]
async fn policy_is_admin_only_applies_atomically_and_can_follow_deployment_again() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let user = user["access_token"].as_str();
    for (method, body) in [
        ("GET", None),
        ("PUT", Some(json!({"revision":0,"policy":null}))),
    ] {
        assert_eq!(api(&app, method, ENDPOINT, body.clone(), None).await.0, 401);
        assert_eq!(api(&app, method, ENDPOINT, body, user).await.0, 403);
    }
    let (status, data) = api(&app, "GET", ENDPOINT, None, jwt).await;
    assert_eq!(status, 200);
    assert_eq!(data["data"]["source"], "deployment");
    let mut p = data["data"]["policy"].clone();
    let update = |revision: i64, policy: Value| {
        api(
            &app,
            "PUT",
            ENDPOINT,
            Some(json!({"revision":revision,"policy":policy})),
            jwt,
        )
    };
    assert_eq!(update(0, json!({"strategy":"smart"})).await.0, 400);
    let (s, group) = api(
        &app,
        "POST",
        "admin/groups",
        Some(json!({"platform":"openai","name":"night"})),
        jwt,
    )
    .await;
    assert_eq!(s, 200);
    let (s, choices) = api(&app, "GET", "admin/gateway/targets", None, jwt).await;
    assert_eq!(s, 200);
    assert_eq!(
        api(&app, "GET", "admin/gateway/targets", None, user)
            .await
            .0,
        403
    );
    for key in ["groups", "accounts"] {
        for choice in choices["data"][key].as_array().unwrap() {
            assert!(choice.get("name").is_some() && choice.get("id").is_some());
            assert_eq!(choice.as_object().unwrap().len(), 2);
        }
    }
    assert!(
        choices["data"]["groups"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| g["id"] == group["data"]["id"])
    );
    p["strategy"] = json!("round_robin");
    p["affinity"] = json!("preferred");
    p["key_rpm"] = json!(31);
    p["session_hours"] = json!(7);
    p["timezone"] = json!("Asia/Shanghai");
    p["shifts"] = json!([{"accounts":[],"groups":["unknown"],"days":[1,4],"start_minute":1200,"end_minute":120}]);
    assert_eq!(update(0, p.clone()).await.0, 400);
    p["shifts"][0]["groups"][0] = group["data"]["id"].clone();
    let (left, right) = tokio::join!(update(0, p.clone()), update(0, p.clone()));
    assert!(
        matches!((left.0, right.0), (200, 409) | (409, 200)),
        "{} {}",
        left.0,
        right.0
    );
    let (_, after) = api(&app, "GET", ENDPOINT, None, jwt).await;
    assert_eq!(after["data"]["policy"], p);
    assert_eq!(after["data"]["source"], "admin");
    assert_eq!(after["data"]["revision"], 1);
    let raw: String =
        sqlx::query_scalar("SELECT policy FROM openai_gateway_policy WHERE singleton=1")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(serde_json::from_str::<Value>(&raw).unwrap(), p);
    let (s, settings) = api(&app, "GET", "admin/settings", None, jwt).await;
    assert_eq!(s, 200);
    assert_eq!(settings["data"]["openai_gateway_policy"]["key_rpm"], 31);
    assert_eq!(settings["data"]["openai_gateway_policy"]["shift_count"], 1);
    for key in [
        "openai_advanced_scheduler_enabled",
        "openai_advanced_scheduler_weight_load",
        "openai_oauth_scheduling_rate_multiplier",
        "openai_low_upstream_rate_priority_enabled",
    ] {
        assert!(settings["data"].get(key).is_none());
        assert_eq!(
            api(
                &app,
                "PUT",
                "admin/settings",
                Some(json!({(key):true})),
                jwt
            )
            .await
            .0,
            400
        );
    }
    assert_eq!(update(0, Value::Null).await.0, 409);
    let (status, reset) = update(1, Value::Null).await;
    assert_eq!(status, 200);
    assert_eq!(reset["data"]["revision"], 2);
    assert_eq!(reset["data"]["source"], "deployment");
    assert_eq!(reset["data"]["policy"], data["data"]["policy"]);
    assert_eq!(update(0, p).await.0, 409);
}

#[tokio::test]
async fn model_rules_and_visible_catalog_save_together_without_changing_access_or_price() {
    let (_dir, app, _db) = fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let (s,initial)=api(&app,"POST","admin/groups",Some(json!({"name":"catalog","platform":"openai","rate_multiplier":1.25,"description":"unchanged"})),jwt).await;
    assert_eq!(s, 200);
    let id = initial["data"]["id"].as_str().unwrap();
    let path = format!("admin/groups/{id}");
    let patch = json!({"models_list_config":{"enabled":true,"models":["chat","fast"]},"model_forwarding":{"chat":"gpt-4.1","fast":"gpt-4.1-mini"}});
    assert_eq!(
        api(
            &app,
            "PUT",
            &path,
            Some(patch.clone()),
            user["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    let mut conditional = patch.clone();
    conditional["expected_model_settings"] = json!({
        "model_forwarding":initial["data"]["model_forwarding"],
        "models_list_config":initial["data"]["models_list_config"]
    });
    let (s, _) = api(&app, "PUT", &path, Some(conditional.clone()), jwt).await;
    assert_eq!(s, 200);
    conditional["model_forwarding"] = json!({"stale":"gpt-4.1"});
    assert_eq!(api(&app, "PUT", &path, Some(conditional), jwt).await.0, 409);
    let invalid = json!({"models_list_config":{"enabled":false,"models":[]},"model_forwarding":{"bad*key":"invalid"}});
    assert_eq!(api(&app, "PUT", &path, Some(invalid), jwt).await.0, 400);
    let (s, saved) = api(&app, "GET", &path, None, jwt).await;
    assert_eq!(s, 200);
    for key in ["model_forwarding", "models_list_config"] {
        assert_eq!(saved["data"][key], patch[key]);
    }
    for key in [
        "description",
        "rate_multiplier",
        "is_exclusive",
        "name",
        "status",
    ] {
        assert_eq!(saved["data"][key], initial["data"][key]);
    }
}

#[tokio::test]
async fn group_form_saves_preserve_concurrent_forwarding_and_check_only_the_catalog() {
    let (_dir, app, _db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let (status, created) = api(
        &app,
        "POST",
        "admin/groups",
        Some(json!({"name":"catalog-editor","platform":"openai"})),
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    let path = format!("admin/groups/{}", created["data"]["id"].as_str().unwrap());
    let put = |body| api(&app, "PUT", &path, Some(body), jwt);
    let previous = &created["data"]["models_list_config"];
    let rules = json!({"chat-*":"gpt-4.1-mini", "chat-full":"gpt-4.1"});
    let (status, _) = put(json!({
        "model_forwarding":rules,
        "expected_model_settings":{
            "model_forwarding":created["data"]["model_forwarding"],
            "models_list_config":previous
        }
    }))
    .await;
    assert_eq!(status, 200);

    let (status, saved) = put(json!({"description":"edited"})).await;
    assert_eq!(status, 200);
    assert_eq!(saved["data"]["model_forwarding"], rules);
    let list = json!({"enabled":true,"models":["gpt-4.1"]});
    let mut edit = json!({
        "models_list_config":list,
        "expected_model_settings":{"models_list_config":previous}
    });
    let (status, saved) = put(edit.clone()).await;
    assert_eq!(status, 200);
    assert_eq!(saved["data"]["model_forwarding"], rules);
    assert_eq!(saved["data"]["models_list_config"], list);

    // Another group editor has an outdated catalog. No part of that write may apply.
    edit["description"] = json!("stale");
    edit["models_list_config"] = json!({"enabled":false,"models":[]});
    assert_eq!(put(edit.clone()).await.0, 409);
    edit["expected_model_settings"]["models_list_config"] = list.clone();
    edit["model_forwarding"] = json!({});
    assert_eq!(put(edit).await.0, 409);
    let (status, current) = api(&app, "GET", &path, None, jwt).await;
    assert_eq!(status, 200);
    assert_eq!(current["data"]["description"], "edited");
    assert_eq!(current["data"]["models_list_config"], list);
    assert_eq!(current["data"]["model_forwarding"], rules);
}

#[tokio::test]
async fn retired_native_provider_settings_are_not_public_endpoints() {
    let (_dir, app, _) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let (status, settings) = api(&app, "GET", "admin/settings", None, jwt).await;
    assert_eq!(status, 200);
    assert!(
        settings["data"]
            .get("web_search_emulation_enabled")
            .is_none()
    );
    for endpoint in ["rectifier", "beta-policy", "web-search-emulation"] {
        let path = format!("admin/settings/{endpoint}");
        for method in ["GET", "PUT"] {
            assert_eq!(
                api(&app, method, &path, Some(json!({})), jwt).await.0,
                404,
                "{method} {path}"
            );
        }
    }
    for op in ["test", "reset-usage"] {
        let path = format!("admin/settings/web-search-emulation/{op}");
        assert_eq!(api(&app, "POST", &path, Some(json!({})), jwt).await.0, 404);
    }
}

#[tokio::test]
async fn request_rules_only_update_the_selected_openai_fields() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let token = admin["access_token"].as_str();
    let path = "admin/gateway/rules";
    for method in ["GET", "PUT"] {
        assert_eq!(api(&app, method, path, Some(json!({})), None).await.0, 401);
        assert_eq!(
            api(
                &app,
                method,
                path,
                Some(json!({})),
                user["access_token"].as_str()
            )
            .await
            .0,
            403
        );
    }
    let (s, before) = api(&app, "GET", path, None, token).await;
    assert_eq!(s, 200);
    let before = &before["data"];
    assert_eq!(before.as_object().unwrap().len(), 14);
    assert!(before.get("smtp_host").is_none() && before.get("site_name").is_none());
    let write = |v| api(&app, "PUT", path, Some(v), token);
    for payload in [
        json!({"changes":{"site_name":"invalid"},"expected":{"site_name":""}}),
        json!({"changes":{"openai_ttft_mode":"semantic"},"expected":{}}),
        json!({"changes":{"account_scheduling_thresholds":{}},"expected":{"account_scheduling_thresholds":{}}}),
        json!({"changes":{"openai_ttft_mode":"bad"},"expected":{"openai_ttft_mode":"visible"}}),
        json!({"changes":{"min_codex_version":"1.2.3"},"expected":{"min_codex_version":""}}),
    ] {
        assert_eq!(write(payload).await.0, 400);
    }
    let patch = json!({"expected":{"openai_ttft_mode":before["openai_ttft_mode"]},
        "changes":{"openai_ttft_mode":if before["openai_ttft_mode"]=="visible" {"semantic"} else {"visible"}}});
    let (s, saved) = write(patch.clone()).await;
    assert_eq!(s, 200);
    assert_eq!(
        saved["data"]["openai_ttft_mode"],
        patch["changes"]["openai_ttft_mode"]
    );
    assert_eq!(write(patch).await.0, 409);
    let (s, saved) = write(
        json!({"expected":{"account_scheduling_thresholds":before["account_scheduling_thresholds"]},
        "changes":{"account_scheduling_thresholds":{"openai":83}}}),
    )
    .await;
    assert_eq!(s, 200);
    assert_eq!(saved["data"]["account_scheduling_thresholds"]["openai"], 83);
    assert_ne!(
        saved["data"]["openai_ttft_mode"],
        before["openai_ttft_mode"]
    );
    assert_eq!(
        saved["data"]["openai_fast_policy_settings"],
        before["openai_fast_policy_settings"]
    );
    assert_eq!(
        api(&app, "GET", path, None, token).await.1["data"],
        saved["data"]
    );
    sqlx::query("INSERT OR REPLACE INTO model_fallback_settings(name,value) VALUES('fallback_model_openai','archived')")
        .execute(&db).await.unwrap();
    let settings = api(&app, "GET", "admin/settings", None, token).await.1;
    for field in [
        "enable_model_fallback",
        "fallback_model_anthropic",
        "fallback_model_openai",
        "min_claude_code_version",
        "max_claude_code_version",
        "claude_code_client_version",
        "claude_code_version_auto_sync_enabled",
        "enable_anthropic_cache_ttl_1h_injection",
    ] {
        assert!(settings["data"].get(field).is_none());
        assert_eq!(
            api(
                &app,
                "PUT",
                "admin/settings",
                Some(json!({(field):"changed"})),
                token
            )
            .await
            .0,
            400
        );
    }
    assert_eq!(
        sqlx::query_scalar::<_, String>(
            "SELECT value FROM model_fallback_settings WHERE name='fallback_model_openai'"
        )
        .fetch_one(&db)
        .await
        .unwrap(),
        "archived"
    );
}
