use super::*;

#[tokio::test]
async fn gateway_client_restrictions_validate_and_round_trip_through_admin_settings() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let get = || api(&app, "GET", "admin/settings", None, jwt);
    let put = |body| api(&app, "PUT", "admin/settings", Some(body), jwt);
    let (_, initial) = get().await;
    let defaults = &initial["data"];
    let signals = "codex_cli_only_engine_fingerprint_signals";
    let allow = "codex_cli_only_whitelist";
    let deny = "codex_cli_only_blacklist";
    let app_server = "codex_cli_only_allow_app_server_clients";
    let seed: Value = serde_json::from_str(defaults[signals].as_str().unwrap()).unwrap();
    assert_eq!(seed.as_array().unwrap().len(), 4);
    assert_eq!(seed[0]["required"], true);
    assert_eq!(defaults[app_server], false);
    let patch = json!({"min_codex_version":"0.9.0","max_codex_version":"0.10.1",
        allow:r#"[{"Originator":"fixture","UA_contains":["fixture/"]}]"#,
        deny:r#"[{"originator":"blocked"}]"#,app_server:true,signals:"[]"});
    assert_eq!(
        api(
            &app,
            "PUT",
            "admin/settings",
            Some(patch.clone()),
            user["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    let (s, saved) = put(patch.clone()).await;
    assert_eq!(s, 200);
    for (key, value) in patch.as_object().unwrap() {
        assert_eq!(&saved["data"][key], value);
    }
    for (field, invalid, message) in [
        (
            "min_codex_version",
            " 0.9.0",
            "min_codex_version must be empty",
        ),
        (
            "max_codex_version",
            "v1.0.0",
            "max_codex_version must be empty",
        ),
        (
            allow,
            r#"[{"originator":"fixture","ua_contains":["ok"," "]}]"#,
            "codex_cli_only_whitelist entry 0",
        ),
        (
            deny,
            r#"[{"skip_engine_fingerprint":1}]"#,
            "codex_cli_only_blacklist must be empty",
        ),
        (
            signals,
            r#"[{"type":"header_prefix","match":[" "]}]"#,
            "codex_cli_only_engine_fingerprint_signals entry 0: match",
        ),
        (
            signals,
            r#"[null]"#,
            "codex_cli_only_engine_fingerprint_signals entry 0: type",
        ),
    ] {
        let (s, error) = put(json!({field:invalid,app_server:false})).await;
        assert_eq!(s, 400);
        assert!(error["message"].as_str().unwrap().starts_with(message));
    }
    assert_eq!(
        put(json!({"min_codex_version":"0.11.0","max_codex_version":"0.9.1"}))
            .await
            .0,
        400
    );
    let persisted = get().await.1;
    for (key, value) in patch.as_object().unwrap() {
        assert_eq!(&persisted["data"][key], value);
    }
    let (s, changed) = put(json!({allow:null,deny:" null ",signals:null,app_server:null})).await;
    assert_eq!(s, 200);
    assert_eq!(changed["data"][signals], defaults[signals]);
    assert_eq!(changed["data"][allow], "");
    assert_eq!(changed["data"][deny], "null");
    assert_eq!(changed["data"][app_server], true);
    assert_eq!(changed["data"]["min_codex_version"], "0.9.0");
    sqlx::query("UPDATE codex_client_settings SET value=' true ' WHERE name=?")
        .bind(app_server)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(get().await.1["data"][app_server], false);
    assert_eq!(put(json!({"min_codex_version":"0.10.0"})).await.0, 200);
    let canonical: String =
        sqlx::query_scalar("SELECT value FROM codex_client_settings WHERE name=?")
            .bind(app_server)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(canonical, "false");
    let (status, public) = api(&app, "GET", "settings/public", None, None).await;
    assert_eq!(status, 200);
    assert!(public["data"].get(allow).is_none());
}

#[tokio::test]
async fn oauth_and_setup_token_editor_switches_survive_view_edit_and_bulk_save() {
    let (_dir, app, _) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let switches = json!({"codex_cli_only":true,"codex_cli_only_allow_app_server":true});
    for kind in ["oauth", "setup-token"] {
        let (s, created) = api(
            &app,
            "POST",
            "admin/accounts",
            Some(json!({"name":"fixture","platform":"openai","type":kind,
        "credentials":{"access_token":uuid::Uuid::now_v7().to_string()},"extra":switches})),
            jwt,
        )
        .await;
        assert_eq!(s, 200);
        let id = created["data"]["id"].as_str().unwrap();
        let path = format!("admin/accounts/{id}");
        let read = || api(&app, "GET", &path, None, jwt);
        assert_eq!(
            read().await.1["data"]["extra"]["codex_cli_only_allow_app_server"],
            true
        );
        assert_eq!(
            api(
                &app,
                "PUT",
                &path,
                Some(json!({"extra":{"codex_cli_only":false}})),
                jwt
            )
            .await
            .0,
            200
        );
        let saved = read().await.1;
        assert_eq!(saved["data"]["extra"]["codex_cli_only"], false);
        assert!(
            saved["data"]["extra"]
                .get("codex_cli_only_allow_app_server")
                .is_none()
        );
        assert_eq!(
            api(
                &app,
                "POST",
                "admin/accounts/bulk-update",
                Some(json!({"account_ids":[id],"extra":switches})),
                jwt
            )
            .await
            .0,
            200
        );
        assert_eq!(
            read().await.1["data"]["extra"]["codex_cli_only_allow_app_server"],
            true
        );
    }
}
