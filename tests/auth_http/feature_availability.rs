use super::*;

async fn public(app: &Router) -> Value {
    let (status, response) = api(app, "GET", "settings/public", None, None).await;
    assert_eq!(status, 200);
    response["data"].clone()
}

#[tokio::test]
async fn empty_install_has_builtin_services_and_ignores_legacy_switches() {
    let (_dir, app, db) = native_fixture().await;
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let user = member["access_token"].as_str();
    let overrides = json!({
        "payment_enabled":true, "payment_user_visible":true,
        "available_channels_enabled":true, "available_channels_user_visible":true,
        "affiliate_enabled":true, "affiliate_user_visible":true,
        "risk_control_enabled":true, "ops_monitoring_enabled":false,
        "support_tickets_enabled":false, "support_tickets_user_visible":false,
        "support_ticket_account_enabled":false, "support_ticket_refund_enabled":true
    });
    sqlx::query(
        "INSERT OR REPLACE INTO ops_settings(name,value) VALUES('ops_monitoring_enabled','false')",
    )
    .execute(&db)
    .await
    .unwrap();
    let path = "admin/settings";
    assert_eq!(
        api(&app, "PUT", path, Some(overrides.clone()), user)
            .await
            .0,
        403
    );
    let (status, result) = api(&app, "PUT", path, Some(overrides), jwt).await;
    assert_eq!(status, 200);
    let exposed = public(&app).await;
    for key in [
        "available_channels_enabled",
        "payment_enabled",
        "risk_control_enabled",
        "support_ticket_refund_enabled",
    ] {
        assert_eq!(result["data"][key], false, "{key}");
        assert_eq!(exposed[key], false, "{key}");
    }
    for key in ["support_tickets_enabled", "support_ticket_account_enabled"] {
        assert_eq!(result["data"][key], true, "{key}");
        assert_eq!(exposed[key], true, "{key}");
    }
    assert_eq!(result["data"]["ops_monitoring_enabled"], true);
    let (status, summary) = api(&app, "GET", "tickets/summary", None, user).await;
    assert_eq!(status, 200);
    assert_eq!(summary["data"]["can_create_account"], true);
    assert_eq!(summary["data"]["can_create_refund"], false);
    assert_eq!(
        api(&app, "GET", "channels/available", None, user).await.0,
        404
    );
    assert_eq!(result["data"]["affiliate_user_visible"], true);
    assert_eq!(result["data"]["affiliate_enabled"], false);
    assert_eq!(exposed["affiliate_enabled"], true);
    assert_eq!(api(&app, "GET", "user/aff", None, user).await.0, 200);
}

#[tokio::test]
async fn payment_and_refund_follow_the_last_usable_checkout_method() {
    let (_dir, app, db) = native_fixture().await;
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let user = member["access_token"].as_str();
    let path = "admin/payment/providers";
    let form = json!({
        "provider_key":"stripe", "name":"checkout", "enabled":true, "supported_types":["card"],
        "config":{"currency":"CNY","publishableKey":format!("pk_test_{}", uuid::Uuid::now_v7().simple()),
            "secretKey":uuid::Uuid::now_v7().to_string()}
    });
    assert_eq!(public(&app).await["payment_enabled"], false);
    let (status, created) = api(&app, "POST", path, Some(form), jwt).await;
    assert_eq!(status, 201);
    let item = format!("{path}/{}", created["data"]["id"].as_str().unwrap());
    sqlx::query("INSERT OR REPLACE INTO payment_feature_settings(scope,enabled,visible) VALUES('native',0,0)")
        .execute(&db).await.unwrap();
    for (action, body, available) in [
        ("PUT", Some(json!({"enabled":true})), true),
        ("PUT", Some(json!({"enabled":false})), false),
        ("PUT", Some(json!({"enabled":true})), true),
        ("DELETE", None, false),
    ] {
        assert_eq!(api(&app, action, &item, body, jwt).await.0, 200);
        let current = public(&app).await;
        assert_eq!(current["payment_enabled"], available);
        assert_eq!(current["support_ticket_refund_enabled"], available);
        for endpoint in ["payment/config", "payment/checkout-info"] {
            let status = api(&app, "GET", endpoint, None, user).await.0;
            assert_eq!(status, if available { 200 } else { 404 }, "{endpoint}");
        }
        let history = "payment/orders/my";
        assert_eq!(api(&app, "GET", history, None, user).await.0, 200);
        assert_eq!(api(&app, "GET", history, None, None).await.0, 401);
        let (_, summary) = api(&app, "GET", "tickets/summary", None, user).await;
        assert_eq!(summary["data"]["can_create_refund"], available);
        let (_, cfg) = api(&app, "GET", "admin/payment/config", None, jwt).await;
        assert_eq!(cfg["data"]["enabled"], available);
        let (_, settings) = api(&app, "GET", "admin/settings", None, jwt).await;
        assert_eq!(settings["data"]["payment_enabled"], available);
        assert_eq!(settings["data"]["payment_user_visible"], available);
    }
}

#[tokio::test]
async fn available_channels_need_a_live_channel_attached_to_a_live_openai_group() {
    let (_dir, app, db) = native_fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let user = user["access_token"].as_str();
    let (status, group) = api(
        &app,
        "POST",
        "admin/groups",
        Some(json!({
            "name":"public-group", "platform":"openai", "rate_multiplier":1
        })),
        admin["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200);
    let id = group["data"]["id"].as_str().unwrap();
    sqlx::query(
        "INSERT INTO model_channels(id,name,description,status,config,created_us,updated_us)
        VALUES('c','shared','','active','{}',0,0)",
    )
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(public(&app).await["available_channels_enabled"], false);
    sqlx::query("INSERT INTO model_channel_groups(channel_id,group_id) VALUES('c',?)")
        .bind(id)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(public(&app).await["available_channels_enabled"], true);
    let (code, list) = api(&app, "GET", "channels/available", None, user).await;
    assert_eq!(code, 200);
    assert_eq!(list["data"][0]["name"], "shared");
    let me = || api(&app, "GET", "auth/me", None, user);
    assert_eq!(me().await.1["data"]["has_available_channels"], true);
    sqlx::query("UPDATE groups SET is_exclusive=1 WHERE id=?")
        .bind(id)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(public(&app).await["available_channels_enabled"], true);
    assert_eq!(me().await.1["data"]["has_available_channels"], false);
    let (_, hidden) = api(&app, "GET", "channels/available", None, user).await;
    assert_eq!(hidden["data"], json!([]));
    sqlx::query("INSERT INTO user_allowed_groups(user_id,group_id) VALUES('b',?)")
        .bind(id)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(me().await.1["data"]["has_available_channels"], true);
    assert_eq!(
        login(&app, "b").await["user"]["has_available_channels"],
        true
    );
    let (_, visible) = api(&app, "GET", "channels/available", None, user).await;
    assert_eq!(visible["data"][0]["name"], "shared");
    sqlx::query("UPDATE model_channels SET status='disabled' WHERE id='c'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(public(&app).await["available_channels_enabled"], false);
    sqlx::query("UPDATE model_channels SET status='active' WHERE id='c'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE groups SET status='inactive' WHERE id=?")
        .bind(id)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(public(&app).await["available_channels_enabled"], false);
}

#[tokio::test]
async fn binding_rewards_alone_do_not_imply_a_rebate_percentage() {
    let owner = uuid::Uuid::now_v7().to_string();
    let (_dir, app, db) = fixture_with_installation("a", &owner, true).await;
    let path = format!("admin/affiliates/users/{owner}/overview");
    let admin = login(&app, "a").await;
    let member = login(&app, &owner).await;
    let jwt = admin["access_token"].as_str();
    let user = member["access_token"].as_str();
    let (_, saved) = api(
        &app,
        "PUT",
        "admin/settings",
        Some(json!({"affiliate_invitee_binding_reward_points":3})),
        jwt,
    )
    .await;
    assert_eq!(saved["data"]["affiliate_enabled"], true);
    assert_eq!(saved["data"]["affiliate_rebate_rate"].as_f64(), Some(0.0));
    for (custom, expected) in [(None, 0.0), (Some("7.125"), 7.125), (None, 0.0)] {
        sqlx::query("UPDATE user_affiliates SET aff_rebate_rate_percent=? WHERE user_id=?")
            .bind(custom)
            .bind(&owner)
            .execute(&db)
            .await
            .unwrap();
        let (status, detail) = api(&app, "GET", "user/aff", None, user).await;
        assert_eq!(status, 200);
        assert_eq!(
            detail["data"]["effective_rebate_rate_percent"].as_f64(),
            Some(expected)
        );
        assert_eq!(
            detail["data"]["invitee_binding_reward_points"].as_f64(),
            Some(3.0)
        );
        let (status, overview) = api(&app, "GET", &path, None, jwt).await;
        assert_eq!(status, 200);
        assert_eq!(
            overview["data"]["rebate_rate_percent"].as_f64(),
            Some(expected)
        );
    }
}
