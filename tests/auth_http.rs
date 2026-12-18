use axum::{
    Router,
    body::{Body, to_bytes},
    http::Request,
};
use serde_json::{Value, json};
use tower::ServiceExt;
#[path = "auth_http/account_batch_reset.rs"]
mod account_batch_reset;
#[path = "auth_http/account_bulk_rates.rs"]
mod account_bulk_rates;
#[path = "auth_http/account_bulk_update.rs"]
mod account_bulk_update;
#[path = "auth_http/account_connection.rs"]
mod account_connection;
#[path = "auth_http/account_delete.rs"]
mod account_delete;
#[path = "auth_http/account_export.rs"]
mod account_export;
#[path = "auth_http/account_fingerprint.rs"]
mod account_fingerprint;
#[path = "auth_http/account_recovery.rs"]
mod account_recovery;
#[path = "auth_http/account_schedulable.rs"]
mod account_schedulable;
#[path = "auth_http/account_scheduled_tests.rs"]
mod account_scheduled_tests;
#[path = "auth_http/accounts.rs"]
mod accounts;
#[path = "auth_http/admin_assign.rs"]
mod admin_assign;
#[path = "auth_http/admin_bulk_action.rs"]
mod admin_bulk_action;
#[path = "auth_http/admin_bulk_assign.rs"]
mod admin_bulk_assign;
#[path = "auth_http/admin_compliance.rs"]
mod admin_compliance;
#[path = "auth_http/admin_extend.rs"]
mod admin_extend;
#[path = "auth_http/admin_groups.rs"]
mod admin_groups;
#[path = "auth_http/admin_issue.rs"]
mod admin_issue;
#[path = "auth_http/admin_reset_quota.rs"]
mod admin_reset_quota;
#[path = "auth_http/admin_subscription_list.rs"]
mod admin_subscription_list;
#[path = "auth_http/admin_usage.rs"]
mod admin_usage;
#[path = "auth_http/admin_usage_charts.rs"]
mod admin_usage_charts;
#[path = "auth_http/admin_user_keys.rs"]
mod admin_user_keys;
#[path = "auth_http/admin_weekly.rs"]
mod admin_weekly;
#[path = "auth_http/alpha_search.rs"]
mod alpha_search;
#[path = "auth_http/announcements.rs"]
mod announcements;
#[path = "auth_http/archived_gateway.rs"]
mod archived_gateway;
#[path = "auth_http/attribute_definitions.rs"]
mod attribute_definitions;
#[path = "auth_http/balance_history.rs"]
mod balance_history;
#[path = "auth_http/balance_write.rs"]
mod balance_write;
#[path = "auth_http/bulk_limits.rs"]
mod bulk_limits;
#[path = "auth_http/channels.rs"]
mod channels;
#[path = "auth_http/chat_completions.rs"]
mod chat_completions;
#[path = "auth_http/codex_restrictions.rs"]
mod codex_restrictions;
#[path = "auth_http/composite_gateway.rs"]
mod composite_gateway;
#[path = "auth_http/composite_routes.rs"]
mod composite_routes;
#[path = "auth_http/count_tokens.rs"]
mod count_tokens;
#[path = "auth_http/dashboard_quotas.rs"]
mod dashboard_quotas;
#[path = "auth_http/dashboard_users.rs"]
mod dashboard_users;
#[path = "auth_http/data_management.rs"]
mod data_management;
#[path = "auth_http/dingtalk.rs"]
mod dingtalk;
#[path = "auth_http/email_oauth.rs"]
mod email_oauth;
#[path = "auth_http/embeddings.rs"]
mod embeddings;
#[path = "auth_http/error_history.rs"]
mod error_history;
#[path = "auth_http/gateway_admission.rs"]
mod gateway_admission;
#[path = "auth_http/gateway_usage.rs"]
mod gateway_usage;
#[path = "auth_http/grok_media.rs"]
mod grok_media;
#[path = "auth_http/grok_oauth.rs"]
mod grok_oauth;
#[path = "auth_http/grok_realtime.rs"]
mod grok_realtime;
#[path = "auth_http/grok_search.rs"]
mod grok_search;
#[path = "auth_http/grok_speech.rs"]
mod grok_speech;
#[path = "auth_http/grok_usage.rs"]
mod grok_usage;
#[path = "auth_http/grok_voices.rs"]
mod grok_voices;
#[path = "auth_http/group_candidates.rs"]
mod group_candidates;
#[path = "auth_http/group_copy.rs"]
mod group_copy;
#[path = "auth_http/group_create.rs"]
mod group_create;
#[path = "auth_http/group_delete.rs"]
mod group_delete;
#[path = "auth_http/group_duplicate.rs"]
mod group_duplicate;
#[path = "auth_http/group_pricing.rs"]
mod group_pricing;
#[path = "auth_http/group_update.rs"]
mod group_update;
#[path = "auth_http/groups.rs"]
mod groups;
#[path = "auth_http/images.rs"]
mod images;
#[path = "auth_http/import_probes.rs"]
mod import_probes;
#[path = "auth_http/mcp_oauth.rs"]
mod mcp_oauth;
#[path = "auth_http/messages.rs"]
mod messages;
#[path = "auth_http/mfa.rs"]
mod mfa;
#[path = "auth_http/mixed_history.rs"]
mod mixed_history;
#[path = "auth_http/my_orders.rs"]
mod my_orders;
#[path = "auth_http/object_storage.rs"]
mod object_storage;
#[path = "auth_http/oidc.rs"]
mod oidc;
#[path = "auth_http/payment_config.rs"]
mod payment_config;
#[path = "auth_http/payment_dashboard.rs"]
mod payment_dashboard;
#[path = "auth_http/payment_orders.rs"]
mod payment_orders;
#[path = "auth_http/pending_account.rs"]
mod pending_account;
#[path = "auth_http/personal_keys.rs"]
mod personal_keys;
#[path = "auth_http/point_changes.rs"]
mod point_changes;
#[path = "auth_http/prompt_audit.rs"]
mod prompt_audit;
#[path = "auth_http/proxies.rs"]
mod proxies;
#[path = "auth_http/proxy_batch_create.rs"]
mod proxy_batch_create;
#[path = "auth_http/proxy_create.rs"]
mod proxy_create;
#[path = "auth_http/proxy_delete.rs"]
mod proxy_delete;
#[path = "auth_http/proxy_edit.rs"]
mod proxy_edit;
#[path = "auth_http/proxy_expiry.rs"]
mod proxy_expiry;
#[path = "auth_http/proxy_export.rs"]
mod proxy_export;
#[path = "auth_http/proxy_test.rs"]
mod proxy_test;
#[path = "auth_http/reconciliation.rs"]
mod reconciliation;
#[path = "auth_http/reset_card.rs"]
mod reset_card;
#[path = "auth_http/responses_account_state.rs"]
mod responses_account_state;
#[path = "auth_http/responses_http.rs"]
mod responses_http;
#[path = "auth_http/responses_ws.rs"]
mod responses_ws;
#[path = "auth_http/session_network.rs"]
mod session_network;
#[cfg(feature = "legacy-postgres")]
#[path = "auth_http/stripe_webhook.rs"]
mod stripe_webhook;
#[path = "auth_http/subscription_activation.rs"]
mod subscription_activation;
#[path = "auth_http/subscription_lifecycle.rs"]
mod subscription_lifecycle;
#[path = "auth_http/subscription_progress.rs"]
mod subscription_progress;
#[path = "auth_http/subscription_scheduled.rs"]
mod subscription_scheduled;
#[path = "auth_http/subscriptions.rs"]
mod subscriptions;
#[path = "auth_http/support_tickets.rs"]
mod support_tickets;
#[path = "auth_http/system_restart.rs"]
mod system_restart;
#[path = "auth_http/tls_profiles.rs"]
mod tls_profiles;
#[path = "auth_http/usage_cleanup.rs"]
mod usage_cleanup;
#[path = "auth_http/user_attributes.rs"]
mod user_attributes;
#[path = "auth_http/user_breakdown.rs"]
mod user_breakdown;
#[path = "auth_http/user_create.rs"]
mod user_create;
#[path = "auth_http/user_directory.rs"]
mod user_directory;
#[path = "auth_http/user_grants.rs"]
mod user_grants;
#[path = "auth_http/user_levels.rs"]
mod user_levels;
#[path = "auth_http/wechat_oauth.rs"]
mod wechat_oauth;

#[tokio::test]
async fn profile_wallet_preserves_points_and_separates_users() {
    let (_dir, app, db) = fixture().await;
    let user = login(&app, "b").await;
    assert!(user["user"]["available_balance"].is_number());
    sqlx::query("UPDATE wallet_balances SET recharge_balance='-2.00000001',bonus_balance='1.00000000',frozen_bonus_balance='0.25000000',total_recharged='999999999999.99999999' WHERE user_id='b'").execute(&db).await.unwrap();
    let (status, body) = request(&app, "me", None, user["access_token"].as_str()).await;
    assert_eq!(status, 200);
    let profile = &body["data"];
    for (k, v) in [
        ("available_balance", "0.00000000"),
        ("overdraft_amount", "1.00000001"),
        ("total_balance", "-0.75000001"),
        ("total_recharged", "999999999999.99999999"),
    ] {
        assert!(profile[k].is_number());
        assert_eq!(profile[k].to_string(), v);
    }
    assert_eq!(
        login(&app, "a").await["user"]["total_recharged"].to_string(),
        "0.00000000"
    );
    sqlx::query("DELETE FROM wallet_balances WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        request(&app, "me", None, user["access_token"].as_str())
            .await
            .0,
        503
    );
}

async fn request(
    app: &Router,
    path: &str,
    payload: Option<Value>,
    token: Option<&str>,
) -> (u16, Value) {
    api(
        app,
        if path == "me" { "GET" } else { "POST" },
        &format!("auth/{path}"),
        payload,
        token,
    )
    .await
}

async fn api(
    app: &Router,
    method: &str,
    path: &str,
    payload: Option<Value>,
    token: Option<&str>,
) -> (u16, Value) {
    let mut req = Request::builder()
        .method(method)
        .uri(format!("/api/v1/{path}"));
    if let Some(jwt) = token {
        req = req.header("authorization", format!("Bearer {jwt}"));
    }
    let body = if let Some(v) = payload {
        req = req.header("content-type", "application/json");
        Body::from(v.to_string())
    } else {
        Body::empty()
    };
    let res = app.clone().oneshot(req.body(body).unwrap()).await.unwrap();
    let status = res.status().as_u16();
    (
        status,
        // A valid 200-user breakdown exceeds 32 KiB; bound only the in-process test reader here.
        serde_json::from_slice(&to_bytes(res.into_body(), 256 * 1024).await.unwrap())
            .unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn grok_gateway_settings_are_archive_only() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    let path = "admin/settings";
    let model = "grok_default_text_model";
    let mapping = "grok_cross_client_model_map_enabled";
    let mode = "grok_default_base_url_mode";
    let read = async || api(&app, "GET", path, None, token).await.1["data"].clone();
    let save = async |body| api(&app, "PUT", path, Some(body), token).await;
    sqlx::query("INSERT INTO grok_gateway_settings(name,value) VALUES(?, '  OFF  '),(?, ' EU-WEST-1 '),(?, '  old  ')")
        .bind(mapping).bind(mode).bind(model).execute(&db).await.unwrap();
    let before = read().await;
    for (name, value, archived) in [
        (model, json!("new"), "  old  "),
        (mode, json!("api"), " EU-WEST-1 "),
        (mapping, json!(true), "  OFF  "),
    ] {
        assert!(before.get(name).is_none());
        assert_eq!(
            save(json!({(name):value,"account_scheduling_thresholds":{"openai":47}}))
                .await
                .0,
            400
        );
        let raw: String =
            sqlx::query_scalar("SELECT value FROM grok_gateway_settings WHERE name=?")
                .bind(name)
                .fetch_one(&db)
                .await
                .unwrap();
        assert_eq!(raw, archived);
    }
    assert_eq!(
        read().await["account_scheduling_thresholds"],
        before["account_scheduling_thresholds"]
    );
}

#[tokio::test]
async fn model_fallback_settings_match_gateway_form_and_legacy_values() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    let enabled = "enable_model_fallback";
    let anthropic = "fallback_model_anthropic";
    let openai = "fallback_model_openai";
    let path = "admin/settings";
    let read = async || api(&app, "GET", path, None, token).await.1["data"].clone();
    let save = async |body| api(&app, "PUT", path, Some(body), token).await;
    let original = read().await;
    assert_eq!(original[enabled], false);
    assert_eq!(original[anthropic], "claude-3-5-sonnet-20241022");
    assert_eq!(original[openai], "gpt-4o");
    sqlx::query("INSERT INTO model_fallback_settings(name,value) VALUES(?, 'TRUE'),(?, '')")
        .bind(enabled)
        .bind(openai)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(read().await[enabled], false);
    assert_eq!(
        save(json!({(enabled):true,(anthropic):" fixture ",(openai):"other"}))
            .await
            .0,
        200
    );
    assert_eq!(
        save(json!({(enabled):"false",(openai):"wrong"})).await.0,
        400
    );
    let stored = read().await;
    assert_eq!(stored[enabled], true);
    assert_eq!(stored[anthropic], " fixture ");
    assert_eq!(stored[openai], "other");
    let (status, restored) = save(json!({(enabled):null,(anthropic):null})).await;
    assert_eq!(status, 200);
    assert_eq!(restored["data"][enabled], false);
    assert_eq!(restored["data"][anthropic], original[anthropic]);
    assert_eq!(restored["data"][openai], "other");
}

#[tokio::test]
async fn claude_version_bounds_validate_together_before_gateway_settings_commit() {
    let (_dir, app, _) = fixture().await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    let path = "admin/settings";
    let min = "min_claude_code_version";
    let max = "max_claude_code_version";
    let ttl = "enable_anthropic_cache_ttl_1h_injection";
    let save = async |body| api(&app, "PUT", path, Some(body), token).await;
    let initial = api(&app, "GET", path, None, token).await.1;
    assert_eq!(initial["data"][min], "");
    assert_eq!(initial["data"][max], "");
    for (body, message) in [
        (
            json!({(min):"v2.0.0"}),
            "min_claude_code_version must be empty or a valid semver (e.g. 2.1.63)",
        ),
        (
            json!({(max):"2.0"}),
            "max_claude_code_version must be empty or a valid semver (e.g. 3.0.0)",
        ),
        (
            json!({(min):"2.10.0",(max):"2.9.9",(ttl):true}),
            "max_claude_code_version must be greater than or equal to min_claude_code_version",
        ),
    ] {
        let (status, reply) = save(body).await;
        assert_eq!(status, 400);
        assert_eq!(reply["message"], message);
    }
    let after = api(&app, "GET", path, None, token).await.1;
    assert_eq!(after["data"][ttl], false);
    for (low, high) in [("2.09.9", "2.10.0"), ("2.1.193", "2.1.193"), ("", "")] {
        let (status, reply) = save(json!({(min):low,(max):high})).await;
        assert_eq!(status, 200);
        assert_eq!(reply["data"][min], low);
        assert_eq!(reply["data"][max], high);
    }
    assert_eq!(save(json!({(min):"2.0.0",(max):"3.0.0"})).await.0, 200);
    let (status, reply) = save(json!({(min):null})).await;
    assert_eq!(status, 200);
    assert_eq!(reply["data"][min], "");
    assert_eq!(reply["data"][max], "3.0.0");
}

#[tokio::test]
async fn anthropic_cache_ttl_injection_retains_admin_and_imported_settings() {
    let (_dir, app, db) = fixture().await;
    let field = "enable_anthropic_cache_ttl_1h_injection";
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let token = admin["access_token"].as_str();
    let path = "admin/settings";
    assert_eq!(
        api(&app, "GET", path, None, token).await.1["data"][field],
        false
    );
    for (raw, enabled) in [("TRUE", false), ("true", true)] {
        sqlx::query("INSERT OR REPLACE INTO anthropic_gateway_settings(name,value) VALUES(?,?)")
            .bind(field)
            .bind(raw)
            .execute(&db)
            .await
            .unwrap();
        assert_eq!(
            api(&app, "GET", path, None, token).await.1["data"][field],
            enabled
        );
    }
    assert_eq!(
        api(
            &app,
            "PUT",
            path,
            Some(json!({(field):false})),
            member["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    for (change, expected) in [
        (json!({"account_quota_notify_enabled":true}), true),
        (json!({(field):null}), true),
        (json!({(field):false}), false),
        (json!({(field):true}), true),
    ] {
        let (status, reply) = api(&app, "PUT", path, Some(change), token).await;
        assert_eq!(status, 200);
        assert_eq!(reply["data"][field], expected);
        assert_eq!(
            api(&app, "GET", path, None, token).await.1["data"][field],
            expected
        );
    }
    assert!(
        api(&app, "GET", "settings/public", None, None).await.1["data"]
            .get(field)
            .is_none()
    );
}

#[tokio::test]
async fn subscription_expiry_notice_is_admin_only_and_survives_partial_updates() {
    let (_dir, app, _) = fixture().await;
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let token = admin["access_token"].as_str();
    let path = "admin/settings";
    let field = "subscription_expiry_notify_enabled";
    let (status, initial) = api(&app, "GET", path, None, token).await;
    assert_eq!(status, 200);
    assert_eq!(initial["data"][field], true);
    assert_eq!(
        api(
            &app,
            "PUT",
            path,
            Some(json!({(field):false})),
            member["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    for (body, expected) in [
        (json!({(field):false}), false),
        (json!({"account_quota_notify_enabled":true}), false),
        (json!({(field):null}), false),
        (json!({(field):true}), true),
    ] {
        let (status, response) = api(&app, "PUT", path, Some(body), token).await;
        assert_eq!(status, 200);
        assert_eq!(response["data"][field], expected);
        assert_eq!(
            api(&app, "GET", path, None, token).await.1["data"][field],
            expected
        );
        assert!(
            api(&app, "GET", "settings/public", None, None).await.1["data"]
                .get(field)
                .is_none()
        );
    }
}

#[tokio::test]
async fn notify_email_failures_keep_profile_and_send_budget() {
    let (_dir, app, db) = fixture().await;
    let member = login(&app, "b").await;
    let token = member["access_token"].as_str();
    let send = "user/notify-email/send-code";
    let verify = "user/notify-email/verify";
    let mail = json!({"email":"new@example.test"});
    assert_eq!(
        api(&app, "POST", send, Some(mail.clone()), None).await.0,
        401
    );
    assert_eq!(
        api(&app, "POST", send, Some(json!({"email":"invalid"})), token)
            .await
            .0,
        400
    );
    for _ in 0..2 {
        assert_eq!(
            api(&app, "POST", send, Some(mail.clone()), token).await.0,
            503
        );
    }
    let wrong = json!({"email":"new@example.test","code":"000000"});
    assert_eq!(
        api(&app, "POST", verify, Some(wrong), token).await.1["reason"],
        "INVALID_VERIFY_CODE"
    );
    for sql in [
        "SELECT count(*) FROM notify_email_codes",
        "SELECT count(*) FROM notify_email_sends",
        "SELECT count(*) FROM notify_email_user_rates",
    ] {
        assert_eq!(
            sqlx::query_scalar::<_, i64>(sql)
                .fetch_one(&db)
                .await
                .unwrap(),
            0
        );
    }
}

#[tokio::test]
async fn email_template_editor_preserves_locales_and_previews_without_saving() {
    let (_dir, app, _) = fixture().await;
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let token = admin["access_token"].as_str();
    let list = "admin/settings/email-templates";
    assert_eq!(
        api(&app, "GET", list, None, member["access_token"].as_str())
            .await
            .0,
        403
    );
    let (status, catalog) = api(&app, "GET", list, None, token).await;
    assert_eq!(status, 200);
    assert_eq!(catalog["data"]["templates"].as_array().unwrap().len(), 26);
    assert_eq!(catalog["data"]["events"].as_array().unwrap().len(), 13);
    let path = format!("{list}/account.quota_alert/zh-CN");
    let original = api(&app, "GET", &path, None, token).await.1;
    let body = json!({"subject":"  {{account_name}}  ","html":"<p>{{quota_used}}</p>"});
    let (status, saved) = api(&app, "PUT", &path, Some(body), token).await;
    assert_eq!(status, 200);
    assert_eq!(saved["data"]["subject"], "{{account_name}}");
    assert_eq!(saved["data"]["is_custom"], true);
    assert!(saved["data"]["updated_at"].is_string());
    let preview = json!({"event":"account.quota_alert","locale":"zh","variables":{"account_name":"A\nB","quota_used":"<&"}});
    let (status, rendered) = api(
        &app,
        "POST",
        "admin/settings/email-template-preview",
        Some(preview),
        token,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        rendered["data"],
        json!({"subject":"AB","html":"<p>&lt;&amp;</p>"})
    );
    assert_eq!(
        api(
            &app,
            "PUT",
            &path,
            Some(json!({"subject":"test","html":"{{reset_url}}"})),
            token
        )
        .await
        .0,
        400
    );
    assert_eq!(api(&app, "GET", &path, None, token).await.1, saved);
    assert!(
        api(
            &app,
            "GET",
            &format!("{list}/account.quota_alert/en"),
            None,
            token
        )
        .await
        .1["data"]
            .get("is_custom")
            .is_none()
    );
    assert_eq!(
        api(
            &app,
            "POST",
            &format!("{path}/restore-official"),
            None,
            token
        )
        .await
        .1,
        original
    );
}

#[tokio::test]
async fn balance_notice_site_settings_follow_public_and_admin_contract() {
    let (_dir, app, _) = fixture().await;
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let public = || api(&app, "GET", "settings/public", None, None);
    let settings = "admin/settings";
    let initial = public().await.1;
    assert_eq!(initial["data"]["balance_low_notify_enabled"], false);
    assert_eq!(
        initial["data"]["balance_low_notify_threshold"].as_f64(),
        Some(0.0)
    );
    assert_eq!(initial["data"]["balance_low_notify_recharge_url"], "");
    let changes = json!({"balance_low_notify_enabled":true,"balance_low_notify_threshold":12.123456789,"balance_low_notify_recharge_url":"https://example.test/recharge"});
    assert_eq!(
        api(
            &app,
            "PUT",
            settings,
            Some(changes.clone()),
            member["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    let saved = api(
        &app,
        "PUT",
        settings,
        Some(changes),
        admin["access_token"].as_str(),
    )
    .await;
    assert_eq!(saved.0, 200);
    let public = public().await.1;
    for body in [&saved.1, &public] {
        assert_eq!(body["data"]["balance_low_notify_enabled"], true);
        assert_eq!(
            body["data"]["balance_low_notify_threshold"].as_f64(),
            Some(12.12345679)
        );
        assert_eq!(
            body["data"]["balance_low_notify_recharge_url"],
            "https://example.test/recharge"
        );
    }
    let off = api(
        &app,
        "PUT",
        settings,
        Some(json!({"balance_low_notify_enabled":false,"balance_low_notify_threshold":null})),
        admin["access_token"].as_str(),
    )
    .await;
    assert_eq!(off.0, 200);
    assert_eq!(off.1["data"]["balance_low_notify_enabled"], false);
    assert_eq!(
        off.1["data"]["balance_low_notify_threshold"],
        public["data"]["balance_low_notify_threshold"]
    );
    assert_eq!(
        off.1["data"]["balance_low_notify_recharge_url"],
        public["data"]["balance_low_notify_recharge_url"]
    );
}

#[tokio::test]
async fn guide_permissions_publication_restart_and_demotion() {
    let (dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let b = login(&app, "b").await;
    let admin = a["access_token"].as_str();
    let reader = b["access_token"].as_str();
    let settings = "admin/settings";
    let guide = "usage-guide";
    let public = "settings/public";
    let get = api(&app, "GET", public, None, None).await;
    assert_eq!(get.0, 200);
    assert_eq!(get.1["data"]["usage_guide_enabled"], false);
    assert!(get.1["data"].get("usage_guide_content_md").is_none());
    assert_eq!(
        api(&app, "GET", settings, None, None).await,
        (
            401,
            json!({"code":"UNAUTHORIZED","message":"Authorization required"})
        )
    );
    for method in ["GET", "PUT"] {
        assert_eq!(
            api(&app, method, settings, None, reader).await,
            (
                403,
                json!({"code":"FORBIDDEN","message":"Admin access required"})
            )
        );
    }
    assert!(
        api(&app, "GET", settings, None, admin).await.1["data"]["usage_guide_content_md"]
            .as_str()
            .unwrap()
            .starts_with("# 使用说明")
    );
    assert_eq!(api(&app, "GET", guide, None, None).await.0, 401);
    assert_eq!(
        api(&app, "GET", guide, None, reader).await,
        (404, json!({"code":404,"message":"Feature is disabled"}))
    );
    assert_eq!(
        api(&app, "GET", guide, None, admin).await,
        (404, json!({"error":"usage guide not found"}))
    );
    let draft = "# GUIDE\n\nPrivate draft content";
    let (toggle, edit) = tokio::join!(
        api(
            &app,
            "PUT",
            settings,
            Some(json!({"usage_guide_enabled":true})),
            admin
        ),
        api(
            &app,
            "PUT",
            settings,
            Some(json!({"usage_guide_content_md":draft})),
            admin
        )
    );
    assert_eq!((toggle.0, edit.0), (200, 200));
    let app = easyapi::router(
        easyapi::Store::open(&dir.path().join("app.sqlite"))
            .await
            .unwrap(),
    );
    let get = api(&app, "GET", guide, None, reader).await;
    assert_eq!(get.1["data"]["content_md"], draft);
    assert!(get.1["data"]["updated_at"].as_str().unwrap().ends_with('Z'));
    let get = api(&app, "GET", public, None, None).await;
    assert_eq!(get.1["data"]["usage_guide_enabled"], true);
    assert!(!get.1.to_string().contains(draft));
    let too_long = "界".repeat((1 << 20) / 3 + 1);
    for bad in [
        json!({"usage_guide_enabled":false,"usage_guide_content_md":too_long}),
        json!({"usage_guide_enabled":false,"not_implemented":1}),
    ] {
        assert_eq!(api(&app, "PUT", settings, Some(bad), admin).await.0, 400);
    }
    assert_eq!(
        api(&app, "GET", guide, None, reader).await.1["data"]["content_md"],
        draft
    );
    assert_eq!(
        api(
            &app,
            "PUT",
            settings,
            Some(json!({"usage_guide_content_md":""})),
            admin
        )
        .await
        .0,
        200
    );
    assert_eq!(
        api(&app, "GET", guide, None, reader).await.1["data"]["content_md"],
        ""
    );
    assert_eq!(
        api(
            &app,
            "PUT",
            settings,
            Some(json!({"usage_guide_enabled":false})),
            admin
        )
        .await
        .0,
        200
    );
    assert_eq!(api(&app, "GET", guide, None, reader).await.0, 404);
    sqlx::query("UPDATE users SET role='user' WHERE id='a'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(
            &app,
            "PUT",
            settings,
            Some(json!({"usage_guide_enabled":true})),
            admin
        )
        .await
        .0,
        401
    );
}

#[tokio::test]
async fn backend_mode_gates_live_sessions_login_and_refresh() {
    let (_dir, app, _db) = fixture().await;
    let a = login(&app, "a").await;
    let b = login(&app, "b").await;
    let admin = a["access_token"].as_str();
    let user = b["access_token"].as_str();
    let r = api(
        &app,
        "PUT",
        "admin/settings",
        Some(json!({"backend_mode_enabled":true,"usage_guide_enabled":true})),
        admin,
    )
    .await;
    assert_eq!(r.0, 200);
    assert_eq!(
        api(&app, "GET", "settings/public", None, None).await.1["data"]["backend_mode_enabled"],
        true
    );
    assert_eq!(request(&app, "me", None, user).await.0, 403);
    assert_eq!(request(&app, "me", None, admin).await.0, 200);
    assert_eq!(
        request(
            &app,
            "login",
            Some(json!({"email":"b@example.test","password":"test-password-only"})),
            None
        )
        .await
        .1["reason"],
        "BACKEND_MODE_ADMIN_ONLY"
    );
    assert_eq!(api(&app, "GET", "usage-guide", None, user).await.0, 403);
    assert_eq!(api(&app, "GET", "usage-guide", None, admin).await.0, 200);
    assert_eq!(
        request(&app, "revoke-all-sessions", None, user).await.0,
        403
    );
    let refresh = Some(json!({"refresh_token":b["refresh_token"]}));
    assert_eq!(request(&app, "refresh", refresh.clone(), None).await.0, 403);
    assert_eq!(
        api(
            &app,
            "PUT",
            "admin/settings",
            Some(json!({"backend_mode_enabled":false})),
            admin
        )
        .await
        .0,
        200
    );
    assert_eq!(request(&app, "me", None, user).await.0, 200);
}

// Run configuration-dependent gateway cases in an isolated environment.
fn private_price_cache() -> Option<std::path::PathBuf> {
    private_price_cache_with_env(&[])
}

fn private_price_cache_with_env(env: &[(&str, &str)]) -> Option<std::path::PathBuf> {
    const CACHE: &str = "EASYAPI_RESPONSES_CATALOG_FIXTURE";
    if let Some(dir) = std::env::var_os(CACHE) {
        return Some(dir.into());
    }
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config.yaml");
    std::fs::write(&config, "pricing: {}").unwrap();
    std::fs::write(
        dir.path().join("model_pricing.json"),
        r#"{"fixture":{"input_cost_per_token":0}}"#,
    )
    .unwrap();
    let test = std::thread::current();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test.name().expect("named test thread")])
        .env(CACHE, dir.path())
        .env("CONFIG_FILE", config)
        .env("PRICING_DATA_DIR", dir.path())
        .env("PRICING_REMOTE_URL", "")
        .env("PRICING_OVERRIDE_FILE", dir.path().join("override.json"))
        .env_remove("PRICING_FALLBACK_FILE")
        .envs(env.iter().copied())
        .status()
        .unwrap();
    assert!(status.success());
    None
}

async fn fixture() -> (tempfile::TempDir, Router, sqlx::SqlitePool) {
    fixture_with_ids("a", "b").await
}

#[tokio::test]
async fn refresh_attachment_failure_returns_a_revocable_access_only_session() {
    let (_dir, app, db) = fixture().await;
    sqlx::query("CREATE TRIGGER reject_refresh BEFORE UPDATE OF refresh_hash ON auth_sessions BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    let login = || {
        request(
            &app,
            "login",
            Some(json!({"email":"b@example.test","password":"test-password-only"})),
            None,
        )
    };
    let (status, response) = login().await;
    assert_eq!(status, 200);
    let data = &response["data"];
    assert_eq!(data["token_type"], "Bearer");
    assert!(data.get("refresh_token").is_none() && data.get("expires_in").is_none());
    let access = data["access_token"].as_str().unwrap();
    assert_eq!(request(&app, "me", None, Some(access)).await.0, 200);
    assert_eq!(
        request(&app, "revoke-all-sessions", None, Some(access))
            .await
            .0,
        200
    );
    assert_eq!(request(&app, "me", None, Some(access)).await.0, 401);
    sqlx::query("CREATE TRIGGER reject_access BEFORE INSERT ON auth_sessions BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    let (status, response) = login().await;
    assert_ne!(status, 200);
    assert!(response.get("data").is_none());
}

#[tokio::test]
async fn login_backfills_missing_identity_and_tracks_activity_only_on_success() {
    let (_dir, app, db) = fixture().await;
    let bad = Some(json!({"email":"b@example.test","password":"wrong-test-password"}));
    assert_eq!(request(&app, "login", bad, None).await.0, 401);
    let before: (Option<String>,i64) = sqlx::query_as("SELECT last_login_at,(SELECT count(*) FROM email_login_identities WHERE user_id='b') FROM users WHERE id='b'")
        .fetch_one(&db).await.unwrap();
    assert_eq!(before, (None, 0));
    login_only(&app, "b").await;
    let original: (String,String,String,String,String)=sqlx::query_as(
        "SELECT i.identity_id,i.source,i.verified_at,u.last_login_at,d.last_active_at FROM users u JOIN user_directory_profiles d ON d.user_id=u.id JOIN email_login_identities i ON i.user_id=u.id WHERE u.id='b' AND i.subject='b@example.test'")
        .fetch_one(&db).await.unwrap();
    assert_eq!(original.1, "auth_service_login_backfill");
    assert_eq!(original.2, original.3);
    assert_eq!(original.3, original.4);
    login_only(&app, "b").await;
    let after: (String, String) = sqlx::query_as(
        "SELECT identity_id,verified_at FROM email_login_identities WHERE subject='b@example.test'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(after, (original.0, original.2));
    sqlx::query("UPDATE email_login_identities SET user_id='a' WHERE subject='b@example.test'")
        .execute(&db)
        .await
        .unwrap();
    login_only(&app, "b").await;
    let owner: String = sqlx::query_scalar(
        "SELECT user_id FROM email_login_identities WHERE subject='b@example.test'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(owner, "a");
}

#[tokio::test]
async fn panel_activity_preserves_login_and_ignores_public_admin_and_revoked_requests() {
    let (_dir, app, db) = native_fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let jwt = user["access_token"].as_str();
    let admin_jwt = admin["access_token"].as_str();
    let old = "2024-05-06T07:08:09+04:00";
    sqlx::query("UPDATE user_directory_profiles SET last_active_at=?")
        .bind(old)
        .execute(&db)
        .await
        .unwrap();
    let activity = |id: &'static str| {
        sqlx::query_scalar::<_, String>(
            "SELECT last_active_at FROM user_directory_profiles WHERE user_id=?",
        )
        .bind(id)
        .fetch_one(&db)
    };
    let login_time = || {
        sqlx::query_scalar::<_, String>("SELECT last_login_at FROM users WHERE id='b'")
            .fetch_one(&db)
    };
    let before = login_time().await.unwrap();
    assert_eq!(api(&app, "GET", "settings/public", None, jwt).await.0, 200);
    assert_eq!(
        api(&app, "GET", "admin/users", None, admin_jwt).await.0,
        200
    );
    assert_eq!(api(&app, "GET", "auth/me", None, None).await.0, 401);
    assert_eq!(activity("a").await.unwrap(), old);
    assert_eq!(activity("b").await.unwrap(), old);

    assert_eq!(api(&app, "GET", "user/passkeys", None, jwt).await.0, 403);
    let first = activity("b").await.unwrap();
    assert!(
        chrono::DateTime::parse_from_rfc3339(&first).unwrap()
            >= chrono::DateTime::parse_from_rfc3339(&before).unwrap()
    );
    assert_eq!(api(&app, "GET", "auth/me", None, jwt).await.0, 200);
    assert_eq!(activity("b").await.unwrap(), first);
    assert_eq!(login_time().await.unwrap(), before);
    assert_eq!(activity("a").await.unwrap(), old);

    sqlx::query("DELETE FROM auth_sessions WHERE user_id='a'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "GET", "auth/me", None, admin_jwt).await.0, 401);
    assert_eq!(activity("a").await.unwrap(), old);
}

#[tokio::test]
async fn activity_write_failure_allows_the_profile_request() {
    let (_dir, app, db) = fixture().await;
    let user = login_only(&app, "b").await;
    sqlx::query("UPDATE user_directory_profiles SET last_active_at=NULL WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query(
        "CREATE TRIGGER fail_activity BEFORE UPDATE OF last_active_at ON user_directory_profiles
                 BEGIN SELECT RAISE(ABORT,'fixture'); END",
    )
    .execute(&db)
    .await
    .unwrap();
    let jwt = user["access_token"].as_str();
    assert_eq!(api(&app, "GET", "auth/me", None, jwt).await.0, 200);
    sqlx::query("DROP TRIGGER fail_activity")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "GET", "auth/me", None, jwt).await.0, 200);
    let last: Option<String> =
        sqlx::query_scalar("SELECT last_active_at FROM user_directory_profiles WHERE user_id='b'")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(last, None);
}

#[tokio::test]
async fn unconfigured_passkey_management_validates_auth_and_input_in_upstream_order() {
    let (_dir, app, _db) = fixture().await;
    let session = login(&app, "b").await;
    let token = session["access_token"].as_str();
    let public = api(&app, "GET", "settings/public", None, None).await.1;
    let public = &public["data"];
    assert_eq!(public["tencent_captcha_enabled"], false);
    assert_eq!(public["tencent_captcha_region"], "cn");
    assert_eq!(public["aliyun_captcha_region"], "cn");
    assert!(public.get("aliyun_captcha_access_key_id").is_none());
    assert!(public.get("turnstile_secret_key_configured").is_none());
    let (status, err) = api(&app, "POST", "auth/passkey/login/begin", None, None).await;
    assert_eq!(status, 403);
    assert_eq!(err["reason"], "PASSKEY_DISABLED");
    let invalid = "user/passkeys/not-a-uuid";
    let valid = "user/passkeys/00000000-0000-0000-0000-000000000001";
    assert_eq!(api(&app, "GET", "user/passkeys", None, None).await.0, 401);
    for route in [
        "user/passkeys/register/begin",
        "user/passkeys/register/finish",
    ] {
        let (status, error) = api(&app, "POST", route, Some(json!({})), token).await;
        assert_eq!(status, 403);
        assert_eq!(error["reason"], "PASSKEY_DISABLED");
    }
    let (status, error) = api(&app, "GET", "user/passkeys", None, token).await;
    assert_eq!(status, 403);
    assert_eq!(error["reason"], "PASSKEY_DISABLED");
    let (status, error) = api(&app, "DELETE", invalid, None, token).await;
    assert_eq!(status, 400);
    assert_eq!(error, json!({"code":400,"message":"Invalid passkey ID"}));
    let (status, error) = api(&app, "PATCH", valid, Some(json!({"name":" "})), token).await;
    assert_eq!(status, 400);
    assert_eq!(
        error,
        json!({"code":400,"message":"Passkey name is required"})
    );
    assert_eq!(
        api(&app, "DELETE", valid, None, token).await.1["reason"],
        "PASSKEY_DISABLED"
    );
}

// Materialize the empty schema once per HTTP test process. Every test still
// opens its own WAL database, verifies the migration chain and generates its
// own key before inserting users. No signing key or user data is shared.
async fn empty_http_schema() -> &'static [u8] {
    use sqlx::Connection;
    static SCHEMA: tokio::sync::OnceCell<Vec<u8>> = tokio::sync::OnceCell::const_new();
    SCHEMA
        .get_or_init(|| async {
            let dir = tempfile::tempdir().unwrap();
            let copy = dir.path().join("empty.sqlite");
            let options = sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&copy)
                .create_if_missing(true);
            let mut db = sqlx::SqliteConnection::connect_with(&options).await.unwrap();
            sqlx::migrate!("./migrations").run(&mut db).await.unwrap();
            // These tests insert users directly and bypass create_installation.
            // Match its native bootstrap without changing historical migrations.
            let seed = sqlx::query("UPDATE groups SET platform='openai' WHERE id='00000000-0000-7000-8000-000000000001' AND name='default' AND platform='anthropic'")
                .execute(&mut db).await.unwrap();
            assert_eq!(seed.rows_affected(), 1);
            db.close().await.unwrap();
            std::fs::read(copy).unwrap()
        })
        .await
}

async fn fixture_with_ids(
    admin: &str,
    user: &str,
) -> (tempfile::TempDir, Router, sqlx::SqlitePool) {
    fixture_with_installation(admin, user, false).await
}

// Exercise native dispatch through the actual installer on an empty database.
// Pre-existing identities intentionally select the migration path instead.
async fn native_fixture() -> (tempfile::TempDir, Router, sqlx::SqlitePool) {
    fixture_with_installation("a", "b", true).await
}

async fn fixture_with_installation(
    admin: &str,
    user: &str,
    native: bool,
) -> (tempfile::TempDir, Router, sqlx::SqlitePool) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app.sqlite");
    std::fs::write(&path, empty_http_schema().await).unwrap();
    let store = easyapi::Store::open(&path).await.unwrap();
    let db =
        sqlx::SqlitePool::connect_with(sqlx::sqlite::SqliteConnectOptions::new().filename(path))
            .await
            .unwrap();
    if native {
        let installer = easyapi::router(store.clone());
        assert_eq!(count_tokens::api_setup(&installer).await, 200);
        let ready: bool =
            sqlx::query_scalar("SELECT native_dispatch FROM installation WHERE singleton=1")
                .fetch_one(&db)
                .await
                .unwrap();
        assert!(ready);
    }
    let hash = bcrypt::hash("test-password-only", 4).unwrap();
    for (id, role) in [(admin, "admin"), (user, "user")] {
        sqlx::query("INSERT INTO users(id,email,password_hash,role) VALUES(?,?,?,?)")
            .bind(id)
            .bind(format!("{id}@example.test"))
            .bind(&hash)
            .bind(role)
            .execute(&db)
            .await
            .unwrap();
    }
    (dir, easyapi::router(store), db)
}

async fn admin_key_request(
    app: &Router,
    key: &str,
    method: &str,
    path: &str,
    payload: Option<Value>,
) -> (u16, Value) {
    let mut req = Request::builder()
        .method(method)
        .uri(format!("/api/v1/{path}"))
        .header("x-api-key", key);
    let body = match payload {
        Some(data) => {
            req = req.header("content-type", "application/json");
            Body::from(data.to_string())
        }
        None => Body::empty(),
    };
    let reply = app.clone().oneshot(req.body(body).unwrap()).await.unwrap();
    (
        reply.status().as_u16(),
        serde_json::from_slice(&to_bytes(reply.into_body(), 65536).await.unwrap()).unwrap(),
    )
}

async fn issue_admin_key(app: &Router, jwt: Option<&str>, policy: Value) -> String {
    let (status, reply) = api(
        app,
        "POST",
        "admin/settings/admin-api-keys",
        Some(json!({"name":uuid::Uuid::now_v7(),"enabled":true,
                "confirm_full_access":policy["full_access"] == true,"policy":policy})),
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    reply["data"]["key"].as_str().unwrap().to_owned()
}

async fn login(app: &Router, id: &str) -> Value {
    let session = login_only(app, id).await;
    if session["user"]["role"] == "admin" {
        admin_compliance::acknowledge_fixture(app, session["access_token"].as_str()).await;
    }
    session
}

async fn login_only(app: &Router, id: &str) -> Value {
    login_with_address(app, id, &format!("{id}@example.test")).await
}
async fn login_with_address(app: &Router, id: &str, address: &str) -> Value {
    let (s, v) = request(
        app,
        "login",
        Some(json!({"email":address,"password":"test-password-only"})),
        None,
    )
    .await;
    assert_eq!(s, 200);
    assert_eq!(v["code"], 0);
    assert_eq!(v["data"]["user"]["id"], id);
    assert_eq!(v["data"]["token_type"], "Bearer");
    assert!(v["data"]["expires_in"].as_i64().unwrap() > 0);
    assert!(
        v["data"]["refresh_token"]
            .as_str()
            .unwrap()
            .starts_with("rt_")
    );
    v["data"].clone()
}

#[tokio::test]
async fn public_oidc_settings_follow_stored_overrides_without_exposing_private_fields() {
    let (_dir, app, db) = fixture().await;
    let read = || api(&app, "GET", "settings/public", None, None);
    let initial = read().await.1;
    assert!(initial["data"]["oidc_oauth_enabled"].is_boolean());
    assert!(initial["data"]["oidc_oauth_provider_name"].is_string());
    for enabled in [true, false] {
        sqlx::query("UPDATE panel_settings SET oidc_connect_enabled=?,oidc_connect_provider_name='  Example Identity  ' WHERE singleton=1")
            .bind(enabled).execute(&db).await.unwrap();
        let (status, response) = read().await;
        assert_eq!(status, 200);
        assert_eq!(response["data"]["oidc_oauth_enabled"], enabled);
        assert_eq!(
            response["data"]["oidc_oauth_provider_name"],
            "Example Identity"
        );
        assert!(response["data"].get("oidc_connect_client_secret").is_none());
    }
}

#[tokio::test]
async fn binding_preparation_requires_current_session_and_keeps_local_redirect() {
    let (_dir, app, _) = fixture().await;
    let auth = login_only(&app, "b").await;
    let jwt = auth["access_token"].as_str();
    let path = "user/auth-identities/bind/start";
    assert_eq!(api(&app, "POST", path, None, None).await.0, 401);
    for provider in ["oidc", "wechat", "dingtalk"] {
        let (status, value) = api(
            &app,
            "POST",
            path,
            Some(json!({"provider":provider.to_uppercase(),"redirect_to":" /profile?a=~* &b=1 "})),
            jwt,
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            value["data"],
            json!({"provider":provider,"method":"GET","use_browser_redirect":true,
            "authorize_url":format!("/api/v1/auth/oauth/{provider}/bind/start?intent=bind_current_user&redirect=%2Fprofile%3Fa%3D~%2A+%26b%3D1")})
        );
    }
    let default = api(
        &app,
        "POST",
        path,
        Some(json!({"provider":"wechat","redirect_to":null})),
        jwt,
    )
    .await;
    assert!(
        default.1["data"]["authorize_url"]
            .as_str()
            .unwrap()
            .ends_with("redirect=%2Fsettings%2Fprofile")
    );
    for (body, reason) in [
        (json!({"provider":"email"}), "IDENTITY_PROVIDER_INVALID"),
        (json!({"provider":"linuxdo"}), "IDENTITY_PROVIDER_INVALID"),
        (
            json!({"provider":"oidc","redirect_to":"//example.test"}),
            "IDENTITY_REDIRECT_INVALID",
        ),
        (
            json!({"provider":"oidc","redirect_to":format!("/{}","é".repeat(1024))}),
            "IDENTITY_REDIRECT_INVALID",
        ),
    ] {
        let (status, result) = api(&app, "POST", path, Some(body), jwt).await;
        assert_eq!(status, 400);
        assert_eq!(result["reason"], reason);
    }
}

#[tokio::test]
async fn binding_cookie_is_scoped_and_cleared_on_logout() {
    let (_dir, app, _) = fixture().await;
    let auth = login_only(&app, "b").await;
    let token = auth["access_token"].as_str().unwrap();
    let send = |path: &'static str, proto: &'static str, body: Body| {
        app.clone().oneshot(
            Request::post(path)
                .header("authorization", format!("Bearer {token}"))
                .header("x-forwarded-proto", proto)
                .body(body)
                .unwrap(),
        )
    };
    let path = "/api/v1/auth/oauth/bind-token";
    for (proto, secure) in [("http", false), ("HTTPS", true)] {
        let r = send(path, proto, Body::empty()).await.unwrap();
        assert_eq!(r.status(), 204);
        let cookie = r.headers()["set-cookie"].to_str().unwrap();
        assert!(cookie.split(';').next() == Some(&format!("oauth_bind_access_token={token}")));
        for attr in [
            "Path=/api/v1/auth/oauth",
            "Max-Age=600",
            "HttpOnly",
            "SameSite=Lax",
        ] {
            assert!(cookie.split("; ").any(|v| v == attr));
        }
        assert_eq!(cookie.split("; ").any(|v| v == "Secure"), secure);
        assert!(to_bytes(r.into_body(), 128).await.unwrap().is_empty());
    }
    let r = send(
        "/api/v1/auth/logout",
        "https",
        Body::from(json!({"refresh_token":auth["refresh_token"]}).to_string()),
    )
    .await
    .unwrap();
    assert_eq!(r.status(), 200);
    let cleared = r.headers()["set-cookie"].to_str().unwrap();
    assert!(cleared.starts_with("oauth_bind_access_token=;"));
    assert!(cleared.contains("Max-Age=0"));
    let r = send(path, "https", Body::empty()).await.unwrap();
    assert_eq!(r.status(), 401);
    assert!(!r.headers().contains_key("set-cookie"));
}

#[tokio::test]
async fn profile_sources_follow_primary_identity_and_current_values() {
    let (_dir, app, db) = fixture().await;
    let login = login_only(&app, "b").await;
    let jwt = login["access_token"].as_str();
    use sha2::{Digest, Sha256};
    for (id, owner, provider, key, time, name, url) in [
        (
            "old",
            "b",
            "oidc",
            "a",
            5,
            "Old",
            "https://example.test/old",
        ),
        ("current", "b", "oidc", "a", 6, "Shared", ""),
        (
            "tie",
            "b",
            "oidc",
            "b",
            6,
            "Different",
            "https://example.test/current",
        ),
        (
            "chat",
            "b",
            "wechat",
            "w",
            1,
            "Shared",
            "https://example.test/current",
        ),
        (
            "foreign",
            "a",
            "oidc",
            "a",
            7,
            "Different",
            "https://example.test/current",
        ),
    ] {
        sqlx::query("INSERT INTO profile_identity_sources VALUES(?,?,?,?,?,?,?)")
            .bind(id)
            .bind(owner)
            .bind(provider)
            .bind(key)
            .bind(time)
            .bind(Sha256::digest(name).to_vec())
            .bind(Sha256::digest(url).to_vec())
            .execute(&db)
            .await
            .unwrap();
    }
    let profile = api(
        &app,
        "PUT",
        "user",
        Some(json!({"username":"Shared","avatar_url":"https://example.test/current"})),
        jwt,
    )
    .await
    .1;
    let data = &profile["data"];
    let oidc = json!({"provider":"oidc","source":"oidc"});
    let wechat = json!({"provider":"wechat","source":"wechat"});
    assert_eq!(data["avatar_source"], wechat);
    assert_eq!(data["profile_sources"]["avatar"], wechat);
    for key in ["username", "display_name", "nickname"] {
        assert_eq!(data[format!("{key}_source")], oidc);
        assert_eq!(data["profile_sources"][key], oidc);
    }
    let changed = api(
        &app,
        "PUT",
        "user",
        Some(json!({"username":"Different","avatar_url":""})),
        jwt,
    )
    .await
    .1;
    assert_eq!(changed["data"]["username"], "Different");
    for key in [
        "profile_sources",
        "avatar_source",
        "display_name_source",
        "nickname_source",
        "username_source",
    ] {
        assert!(changed["data"].get(key).is_none());
    }
}

#[tokio::test]
async fn email_binding_summary_uses_owner_records_and_legacy_fallback() {
    let (_dir, app, db) = fixture().await;
    let member = login_only(&app, "b").await;
    // Model the legacy fallback for an existing session with no email identity.
    sqlx::query("DELETE FROM email_login_identities WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    let jwt = member["access_token"].as_str();
    let get = || api(&app, "GET", "user/profile", None, jwt);
    let fallback = get().await.1;
    assert_eq!(fallback["data"]["email_bound"], true);
    assert_eq!(
        fallback["data"]["identities"]["email"]["subject_hint"],
        "b***@example.test"
    );
    assert!(
        fallback["data"]["identities"]["email"]
            .get("verified_at")
            .is_none()
    );
    sqlx::query("INSERT INTO email_login_identities(subject,user_id,identity_id,verified_at,source) VALUES('first@example.test','b','first','2020-02-01T00:00:00Z','legacy')")
        .execute(&db).await.unwrap();
    sqlx::query("INSERT INTO profile_email_identities(identity_id,user_id,provider_key,subject,display_email,verified_at,sort_time,login_identity) VALUES('second','b','alternate','alias','éva@example.test','2025-01-01T00:00:00Z','2025-01-01T00:00:00Z',0)")
        .execute(&db).await.unwrap();
    let data = get().await.1["data"].clone();
    let summary = &data["identities"]["email"];
    assert_eq!(summary["bound_count"], 2);
    assert_eq!(summary["display_name"], "éva@example.test");
    assert_eq!(summary["subject_hint"], "é***a@example.test");
    assert_eq!(summary["verified_at"], "2025-01-01T00:00:00Z");
    assert_eq!(summary["provider_key"], "alternate");
    assert_eq!(data["auth_bindings"]["email"], *summary);
    assert_eq!(data["identity_bindings"]["email"], *summary);
    let a = login_only(&app, "a").await;
    assert_eq!(
        api(&app, "GET", "auth/me", None, a["access_token"].as_str())
            .await
            .1["data"]["identities"]["email"]["display_name"],
        "a@example.test"
    );
    sqlx::query("UPDATE users SET email='test@OIDC-CONNECT.INVALID' WHERE id='a'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("DELETE FROM email_login_identities WHERE user_id='a'")
        .execute(&db)
        .await
        .unwrap();
    let (_, login) = request(
        &app,
        "login",
        Some(json!({"email":"test@OIDC-CONNECT.INVALID","password":"test-password-only"})),
        None,
    )
    .await;
    let hidden = api(
        &app,
        "GET",
        "user/profile",
        None,
        login["data"]["access_token"].as_str(),
    )
    .await
    .1;
    assert_eq!(hidden["data"]["email_bound"], false);
    assert!(
        hidden["data"]["identities"]["email"]
            .get("display_name")
            .is_none()
    );
}

#[tokio::test]
async fn profile_avatar_write_read_replace_and_clear() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let (_dir, app, db) = fixture().await;
    let member = login_only(&app, "b").await;
    let admin = login_only(&app, "a").await;
    let jwt = member["access_token"].as_str();
    let save = |v| api(&app, "PUT", "user", Some(v), jwt);
    let inline = "data:image/png;base64,YWJj";
    let mut png = std::io::Cursor::new(Vec::new());
    let mut state = 1u32;
    image::RgbImage::from_fn(130, 130, |_, _| {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        let [r, g, b, _] = state.to_be_bytes();
        image::Rgb([r, g, b])
    })
    .write_to(&mut png, image::ImageFormat::Png)
    .unwrap();
    assert!((20481..=102400).contains(&png.get_ref().len()));
    let compressed = save(
        json!({"avatar_url":format!("data:image/png;base64,{}",STANDARD.encode(png.into_inner()))}),
    )
    .await;
    assert_eq!(compressed.0, 200);
    let jpeg = STANDARD
        .decode(
            compressed.1["data"]["avatar_url"]
                .as_str()
                .unwrap()
                .strip_prefix("data:image/jpeg;base64,")
                .unwrap(),
        )
        .unwrap();
    assert!(jpeg.len() <= 20480 && image::load_from_memory(&jpeg).is_ok());
    let large = save(
        json!({"avatar_url":format!("data:image/png;base64,{}",STANDARD.encode(vec![0;102401]))}),
    )
    .await;
    assert_eq!(large.1["reason"], "AVATAR_TOO_LARGE");
    assert_eq!(
        save(json!({"avatar_url":inline})).await.1["data"]["avatar_url"],
        inline
    );
    let metadata: (String, i64, String) = sqlx::query_as(
        "SELECT content_type,byte_size,storage_provider FROM user_avatars WHERE user_id='b'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(metadata, ("image/png".into(), 3, "inline".into()));
    assert!(
        api(&app, "GET", "auth/me", None, admin["access_token"].as_str())
            .await
            .1["data"]
            .get("avatar_url")
            .is_none()
    );
    for (url, reason) in [
        ("data:text/plain;base64,YWJj", "AVATAR_NOT_IMAGE"),
        ("file:///tmp/avatar", "AVATAR_INVALID"),
    ] {
        let bad = save(json!({"avatar_url":url,"username":"must-rollback"})).await;
        assert_eq!(bad.0, 400);
        assert_eq!(bad.1["reason"], reason);
    }
    let kept = save(json!({"avatar_url":null})).await;
    assert_eq!(kept.1["data"]["avatar_url"], inline);
    assert_ne!(kept.1["data"]["username"], "must-rollback");
    let remote = "https://example.test/photo.png";
    assert_eq!(
        save(json!({"avatar_url":remote})).await.1["data"]["avatar_url"],
        remote
    );
    assert_eq!(
        api(&app, "GET", "user/profile", None, jwt).await.1["data"]["avatar_url"],
        remote
    );
    assert!(
        save(json!({"avatar_url":""})).await.1["data"]
            .get("avatar_url")
            .is_none()
    );
    assert!(
        api(&app, "GET", "auth/me", None, jwt).await.1["data"]
            .get("avatar_url")
            .is_none()
    );
}

#[tokio::test]
async fn notify_email_changes_preserve_owner_order_verification_and_duplicates() {
    let (_dir, app, db) = fixture().await;
    let member = login_only(&app, "b").await;
    let admin = login_only(&app, "a").await;
    let jwt = member["access_token"].as_str();
    let toggle = "user/notify-email/toggle";
    let remove = "user/notify-email";
    let payload = json!({"email":"old@example.test","disabled":true});
    sqlx::query("UPDATE user_directory_profiles SET notice_emails=? WHERE user_id='b'")
        .bind(r#"["Old@example.test","old@example.test","keep@example.test"]"#)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(&app, "PUT", toggle, Some(payload.clone()), None)
            .await
            .0,
        401
    );
    let denied = api(
        &app,
        "DELETE",
        remove,
        Some(payload.clone()),
        admin["access_token"].as_str(),
    )
    .await;
    assert_eq!(denied.0, 400);
    assert_eq!(denied.1["reason"], "EMAIL_NOT_FOUND");
    let changed = api(&app, "PUT", toggle, Some(payload.clone()), jwt).await;
    assert_eq!(changed.0, 200);
    let entries = &changed.1["data"]["balance_notify_extra_emails"];
    assert_eq!(
        entries[0],
        json!({"email":"Old@example.test","verified":false,"disabled":true})
    );
    assert_eq!(entries[1]["disabled"], false);
    let kept = api(&app, "DELETE", remove, Some(payload), jwt).await;
    assert_eq!(kept.0, 200);
    assert_eq!(
        kept.1["data"]["balance_notify_extra_emails"],
        json!([{"email":"keep@example.test","verified":false,"disabled":false}])
    );
    assert_eq!(api(&app, "GET", "user/profile", None, jwt).await.1, kept.1);
    let empty = api(
        &app,
        "DELETE",
        remove,
        Some(json!({"email":"keep@example.test"})),
        jwt,
    )
    .await;
    assert_eq!(
        empty.1["data"].get("balance_notify_extra_emails"),
        Some(&Value::Null)
    );
}

#[tokio::test]
async fn personal_notice_updates_are_partial_owner_scoped_and_durable() {
    let (_dir, app, db) = fixture().await;
    let member = login_only(&app, "b").await;
    let admin = login_only(&app, "a").await;
    let jwt = member["access_token"].as_str();
    let save = |payload| api(&app, "PUT", "user", Some(payload), jwt);
    assert_eq!(api(&app, "PUT", "user", None, None).await.0, 401);
    let (toggle, threshold) = tokio::join!(
        save(json!({"balance_notify_enabled":false})),
        save(json!({"balance_notify_threshold":12.123456789}))
    );
    assert_eq!((toggle.0, threshold.0), (200, 200));
    let kept = save(json!({"balance_notify_threshold":null})).await;
    assert_eq!(kept.1["data"]["balance_notify_enabled"], false);
    assert_eq!(
        kept.1["data"]["balance_notify_threshold"].as_f64(),
        Some(12.12345679)
    );
    assert_eq!(
        api(&app, "GET", "auth/me", None, admin["access_token"].as_str())
            .await
            .1["data"]["balance_notify_enabled"],
        true
    );
    sqlx::query("UPDATE panel_settings SET backend_mode_enabled=1")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(save(json!({"balance_notify_enabled":true})).await.0, 403);
    sqlx::query("UPDATE panel_settings SET backend_mode_enabled=0")
        .execute(&db)
        .await
        .unwrap();
    let cleared = save(json!({"balance_notify_threshold":0})).await;
    assert_eq!(
        cleared.1["data"].get("balance_notify_threshold"),
        Some(&Value::Null)
    );
    assert_eq!(cleared.1["data"]["balance_notify_enabled"], false);
}

#[tokio::test]
async fn session_profile_reads_only_owners_balance_notice_preferences() {
    let (_dir, app, db) = fixture().await;
    let member = login_only(&app, "b").await;
    let admin = login_only(&app, "a").await;
    let read = |token| api(&app, "GET", "auth/me", None, token);
    sqlx::query("UPDATE user_directory_profiles SET notify_enabled=0,threshold_type='percentage',threshold_value='0.00000001',notice_emails=? WHERE user_id='b'")
        .bind(r#"[" archived@example.test "]"#).execute(&db).await.unwrap();
    let (status, body) = read(member["access_token"].as_str()).await;
    assert_eq!(status, 200);
    let user = &body["data"];
    assert_eq!(user["balance_notify_enabled"], false);
    assert_eq!(user["balance_notify_threshold_type"], "percentage");
    assert_eq!(
        user["balance_notify_threshold"].as_number(),
        "0.00000001".parse::<serde_json::Number>().ok().as_ref()
    );
    assert_eq!(
        user["balance_notify_extra_emails"],
        json!([{"email":"archived@example.test","verified":false,"disabled":false}])
    );
    let entries = json!([{"email":"","disabled":true,"verified":true},{"email":"second@example.test","verified":true,"disabled":false}]);
    sqlx::query("UPDATE user_directory_profiles SET notice_emails=? WHERE user_id='b'")
        .bind(entries.to_string())
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        read(member["access_token"].as_str()).await.1["data"]["balance_notify_extra_emails"],
        entries
    );
    let other = read(admin["access_token"].as_str()).await.1;
    assert_eq!(other["data"]["balance_notify_enabled"], true);
    for key in ["balance_notify_threshold", "balance_notify_extra_emails"] {
        assert_eq!(other["data"].get(key), Some(&Value::Null));
    }
}

#[tokio::test]
async fn rotate_once_persist_and_isolate_revocation() {
    let (dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    use sha2::{Digest, Sha256};
    let persisted: Vec<u8> =
        sqlx::query_scalar("SELECT refresh_hash FROM auth_sessions WHERE user_id='a'")
            .fetch_one(&db)
            .await
            .unwrap();
    assert!(
        persisted.as_slice()
            == Sha256::digest(a["refresh_token"].as_str().unwrap().as_bytes()).as_slice()
    );
    let b = login(&app, "b").await;
    drop(app);
    let app = easyapi::router(
        easyapi::Store::open(&dir.path().join("app.sqlite"))
            .await
            .unwrap(),
    );
    let me = request(&app, "me", None, a["access_token"].as_str()).await;
    assert_eq!(me.0, 200);
    assert_eq!(me.1["data"]["role"], "admin");
    assert_eq!(me.1["data"]["run_mode"], "standard");
    for secret in [
        "password_hash",
        "token_version",
        "totp_enabled",
        "refresh_token",
    ] {
        assert!(me.1["data"].get(secret).is_none());
    }
    let old = Some(json!({"refresh_token":a["refresh_token"]}));
    let (x, y) = tokio::join!(
        request(&app, "refresh", old.clone(), None),
        request(&app, "refresh", old, None)
    );
    let (ok, err) = if x.0 == 200 { (x, y) } else { (y, x) };
    assert_eq!((ok.0, err.0), (200, 401));
    assert_eq!(err.1["reason"], "REFRESH_TOKEN_INVALID");
    assert!(ok.1["data"].get("user").is_none());
    assert_eq!(
        request(
            &app,
            "revoke-all-sessions",
            None,
            a["access_token"].as_str()
        )
        .await
        .0,
        200
    );
    assert_eq!(
        request(&app, "me", None, ok.1["data"]["access_token"].as_str())
            .await
            .0,
        401
    );
    assert_eq!(
        request(
            &app,
            "refresh",
            Some(json!({"refresh_token":ok.1["data"]["refresh_token"]})),
            None
        )
        .await
        .0,
        401
    );
    assert_eq!(
        request(&app, "me", None, b["access_token"].as_str())
            .await
            .0,
        200
    );
    assert_eq!(
        request(
            &app,
            "logout",
            Some(json!({"refresh_token":b["refresh_token"]})),
            None
        )
        .await
        .1["data"]["message"],
        "Logged out successfully"
    );
    assert_eq!(
        request(&app, "me", None, b["access_token"].as_str())
            .await
            .0,
        401
    );
    assert_eq!(request(&app, "logout", None, None).await.0, 200);
}

#[tokio::test]
async fn independent_login_refresh_limits() {
    let (_dir, app, _) = fixture().await;
    for (path, n) in [("login", 20), ("refresh", 30)] {
        for _ in 0..n {
            assert_eq!(request(&app, path, Some(json!({})), None).await.0, 400);
        }
        assert_eq!(request(&app, path, Some(json!({})), None).await.0, 429);
    }
}

#[tokio::test]
async fn credentials_status_mfa_and_expiry_fail_closed() {
    let (_dir, app, db) = fixture().await;
    assert_eq!(
        request(&app, "me", None, None).await,
        (
            401,
            json!({"code":"UNAUTHORIZED","message":"Authorization header is required"})
        )
    );
    assert_eq!(
        request(&app, "me", None, Some("not-a-jwt")).await.1["code"],
        "INVALID_TOKEN"
    );
    let bad = Some(json!({"email":"a@example.test","password":"not-the-test-password"}));
    let (s, v) = request(&app, "login", bad, None).await;
    assert_eq!(s, 401);
    assert_eq!(v["reason"], "INVALID_CREDENTIALS");
    assert!(!v.to_string().contains("not-the-test-password"));
    let a = login(&app, "a").await;
    sqlx::query("UPDATE auth_sessions SET refresh_expires=0")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        request(
            &app,
            "refresh",
            Some(json!({"refresh_token":a["refresh_token"]})),
            None
        )
        .await
        .1["reason"],
        "REFRESH_TOKEN_EXPIRED"
    );
    let a = login(&app, "a").await;
    sqlx::query("UPDATE users SET status='disabled' WHERE id='a'")
        .execute(&db)
        .await
        .unwrap();
    let good = Some(json!({"email":"a@example.test","password":"test-password-only"}));
    assert_ne!(
        request(&app, "me", None, a["access_token"].as_str())
            .await
            .0,
        200
    );
    assert_eq!(
        request(&app, "login", good.clone(), None).await.1["reason"],
        "USER_NOT_ACTIVE"
    );
    sqlx::query("UPDATE users SET status='active',totp_enabled=1 WHERE id='a'")
        .execute(&db)
        .await
        .unwrap();
    let (_, denied) = request(&app, "login", good.clone(), None).await;
    assert!(denied["data"].get("access_token").is_none());
    sqlx::query("UPDATE users SET deleted_at=CURRENT_TIMESTAMP,totp_enabled=0 WHERE id='a'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        request(&app, "login", good, None).await.1["reason"],
        "INVALID_CREDENTIALS"
    );
}

#[tokio::test]
async fn totp_password_binding_contract() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let status = api(&app, "GET", "user/totp/status", None, jwt).await;
    assert_eq!(status.0, 200);
    assert_eq!(
        status.1["data"],
        json!({"feature_enabled":false,"enabled":false})
    );
    assert_eq!(
        api(&app, "GET", "user/totp/verification-method", None, jwt)
            .await
            .1["data"],
        json!({"method":"password"})
    );
    assert_eq!(
        api(&app, "POST", "user/totp/setup", Some(json!({})), jwt)
            .await
            .1["reason"],
        "TOTP_NOT_ENABLED"
    );
    mfa::seed_enabled_totp_policy(&db).await;
    assert_eq!(
        api(&app, "POST", "user/totp/setup", Some(json!({})), jwt)
            .await
            .1["reason"],
        "PASSWORD_REQUIRED"
    );
    assert_eq!(
        api(
            &app,
            "POST",
            "user/totp/setup",
            Some(json!({"password":"wrong"})),
            jwt
        )
        .await
        .1["reason"],
        "PASSWORD_INCORRECT"
    );
}
#[path = "auth_http/affiliate_code.rs"]
mod affiliate_code;
#[path = "auth_http/audit_retention.rs"]
mod audit_retention;
#[path = "auth_http/auth_source_settings.rs"]
mod auth_source_settings;
#[path = "auth_http/captcha_settings.rs"]
mod captcha_settings;
#[path = "auth_http/email_blacklist.rs"]
mod email_blacklist;
#[path = "auth_http/forwarded_settings.rs"]
mod forwarded_settings;
#[path = "auth_http/mcp_grants.rs"]
mod mcp_grants;
#[path = "auth_http/password.rs"]
mod password;
#[path = "auth_http/promo_validation.rs"]
mod promo_validation;
#[path = "auth_http/registration_settings.rs"]
mod registration_settings;
#[path = "auth_http/scoped_keys.rs"]
mod scoped_keys;

#[tokio::test]
async fn account_scheduling_threshold_settings_replace_validate_and_read_legacy_rows() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    let field = "account_scheduling_thresholds";
    let read =
        async || api(&app, "GET", "admin/settings", None, token).await.1["data"][field].clone();
    let save = async |value| {
        api(
            &app,
            "PUT",
            "admin/settings",
            Some(json!({(field):value})),
            token,
        )
        .await
    };
    let defaults = json!({"openai":100});
    assert_eq!(read().await, defaults);
    let mut archive = json!({"openai":71,"kimi":120,"unknown":{"legacy":true},"grok":"old"});
    sqlx::query("INSERT INTO scheduling_threshold_settings(name,value) VALUES(?,?)")
        .bind(field)
        .bind(archive.to_string())
        .execute(&db)
        .await
        .unwrap();
    let raw = async || {
        sqlx::query_scalar::<_, String>(
            "SELECT value FROM scheduling_threshold_settings WHERE name=?",
        )
        .bind(field)
        .fetch_one(&db)
        .await
        .unwrap()
    };
    assert_eq!(read().await, json!({"openai":71}));
    let original = raw().await;
    for invalid in [
        json!({"openai":0}),
        json!({"openai":101}),
        json!({"openai":null}),
        json!({"deepseek":50}),
        json!({"grok":90,"opencode_go":62}),
        json!({"openai":90,"anthropic":70}),
    ] {
        let (status, body) = save(invalid).await;
        assert_eq!(status, 400);
        assert_eq!(body["reason"], "INVALID_ACCOUNT_SCHEDULING_THRESHOLDS");
        assert_eq!(raw().await, original);
    }
    for (input, expected) in [(json!({"openai":1}), 1), (Value::Null, 1), (json!({}), 100)] {
        let (status, reply) = save(input).await;
        assert_eq!(status, 200);
        assert_eq!(reply["data"][field], json!({"openai":expected}));
        assert_eq!(read().await, reply["data"][field]);
        archive["openai"] = expected.into();
        assert_eq!(
            serde_json::from_str::<Value>(&raw().await).unwrap(),
            archive
        );
    }
    for invalid in ["[]", "broken"] {
        sqlx::query("UPDATE scheduling_threshold_settings SET value=? WHERE name=?")
            .bind(invalid)
            .bind(field)
            .execute(&db)
            .await
            .unwrap();
        assert_eq!(read().await, defaults);
        assert!(save(json!({"openai":90})).await.0 >= 500);
        assert_eq!(raw().await, invalid);
    }
}

#[cfg(feature = "legacy-postgres")]
#[path = "auth_http/global_admin_key.rs"]
mod global_admin_key;
#[path = "auth_http/ops_settings.rs"]
mod ops_settings;

#[path = "auth_http/redeem_records.rs"]
mod redeem_records;

#[path = "auth_http/web_search.rs"]
mod web_search;
