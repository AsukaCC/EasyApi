use super::*;

const PATH: &str = "admin/accounts/bulk-update";

#[tokio::test]
async fn bulk_rpm_and_queue_merge_only_submitted_keys() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let rows: Vec<_> = [3,7].into_iter().map(|buffer| json!({
        "platform":"openai","type":"oauth","name":format!("capacity-{buffer}"),
        "credentials":{"access_token":uuid::Uuid::now_v7()},
        "extra":{"rpm_sticky_buffer":buffer,"user_msg_queue_enabled":true,"max_sessions":buffer}
    })).collect();
    let pack = json!({"data":{"accounts":rows,"proxies":[]}});
    assert_eq!(
        api(&app, "POST", "admin/accounts/data", Some(pack), jwt)
            .await
            .1["data"]["account_created"],
        2
    );
    let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM upstream_accounts ORDER BY name")
        .fetch_all(&db)
        .await
        .unwrap();
    let read = async |id: &str| {
        api(
            &app,
            "GET",
            &format!("admin/accounts/data?ids={id}"),
            None,
            jwt,
        )
        .await
        .1["data"]["accounts"][0]["extra"]
            .clone()
    };
    let patch = async |extra: Value| {
        api(
            &app,
            "POST",
            PATH,
            Some(json!({"filters":{"search":"capacity-"},"extra":extra})),
            jwt,
        )
        .await
    };
    assert_eq!(read(&ids[0]).await["user_msg_queue_enabled"], true);
    assert_eq!(
        patch(json!({"base_rpm":12000,"rpm_strategy":"tiered","user_msg_queue_mode":"throttle"}))
            .await
            .1["data"]["success"],
        2
    );
    for (id, buffer) in ids.iter().zip([3, 7]) {
        let row = read(id).await;
        assert_eq!(row["base_rpm"], 10000);
        assert_eq!(row["rpm_sticky_buffer"], buffer);
        assert_eq!(row["max_sessions"], buffer);
        assert_eq!(row["user_msg_queue_mode"], "throttle");
    }
    assert_eq!(patch(json!({"base_rpm":0,"rpm_strategy":"","rpm_sticky_buffer":0,"user_msg_queue_mode":"","user_msg_queue_enabled":false})).await.0,200);
    for id in ids {
        let row = read(&id).await;
        assert_eq!(row["base_rpm"], 0);
        assert_eq!(row["user_msg_queue_mode"], "");
        assert_eq!(row["user_msg_queue_enabled"], false);
        assert_eq!(row["rpm_sticky_buffer"], 0);
    }
}

#[tokio::test]
async fn opencode_bulk_protocol_updates_merge_rules_and_roll_back_together() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let rows:Vec<_>=["go","zen"].iter().map(|mode|json!({
        "name":mode,"platform":"opencode_go","type":"apikey",
        "credentials":{"api_key":uuid::Uuid::now_v7(),"account_mode":mode,"model_mapping":{"alias":"model"}}
    })).collect();
    let pack = json!({"data":{"accounts":rows,"proxies":[]}});
    assert_eq!(
        api(&app, "POST", "admin/accounts/data", Some(pack), jwt)
            .await
            .1["data"]["account_created"],
        2
    );
    let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM upstream_accounts ORDER BY name")
        .fetch_all(&db)
        .await
        .unwrap();
    let bulk = |v| api(&app, "POST", PATH, Some(v), jwt);
    // The old protocol definitions survive a backup round trip, but cannot
    // be edited by filters, IDs or an otherwise valid mixed request.
    let snapshot = async || {
        let (code, data) = api(
            &app,
            "GET",
            "admin/accounts/data?sort_by=name&sort_order=asc",
            None,
            jwt,
        )
        .await;
        assert_eq!(code, 200);
        data["data"]["accounts"].clone()
    };
    let before = snapshot().await;
    for (index, mode) in ["go", "zen"].iter().enumerate() {
        let creds = &before[index]["credentials"];
        assert_eq!(creds["account_mode"], *mode);
        assert_eq!(creds["model_mapping"]["alias"], "model");
        assert_eq!(
            api(
                &app,
                "GET",
                &format!("admin/accounts/{}", ids[index]),
                None,
                jwt
            )
            .await
            .0,
            404
        );
    }
    let protocol = json!({"api_protocol":"adaptive","protocol_rules":[{"pattern":" X* ","protocol":" responses "},{"pattern":"*","protocol":"anthropic"}]});
    let (code, result) =
        bulk(json!({"filters":{"platform":"opencode_go"},"credentials":protocol})).await;
    assert_eq!(code, 200);
    assert_eq!(result["data"]["success"], 0);
    for delta in [
        protocol,
        json!({"api_base_urls":{"other":"https://example.invalid"}}),
        json!({"protocol_rules":[{"pattern":"*bad","protocol":"responses"}]}),
        json!({"account_mode":"zen","protocol_rules":[]}),
        json!({"protocol_rules":null}),
    ] {
        assert_eq!(
            bulk(json!({"account_ids":ids,"priority":17,"credentials":delta}))
                .await
                .0,
            404
        );
        assert!(snapshot().await == before);
    }
    let events: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM account_scheduler_events WHERE event_type='account_bulk_changed'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(events, 0);
}

#[tokio::test]
async fn bulk_model_rules_replace_together_but_headers_merge_independently() {
    let (_dir, app, db) = fixture().await;
    let session = login(&app, "a").await;
    let jwt = session["access_token"].as_str();
    let rows:Vec<_>=[("primary","openai"),("secondary","openai"),("archive","anthropic")].into_iter().map(|(name,platform)|json!({
        "platform":platform,"type":"apikey","name":name,"credentials":{"api_key":uuid::Uuid::now_v7()}
    })).collect();
    let receipt = api(
        &app,
        "POST",
        "admin/accounts/data",
        Some(json!({"data":{"accounts":rows,"proxies":[]}})),
        jwt,
    )
    .await;
    assert_eq!(receipt.1["data"]["account_created"], 3);
    let ids: Vec<String> =
        sqlx::query_scalar("SELECT id FROM upstream_accounts ORDER BY platform DESC, name")
            .fetch_all(&db)
            .await
            .unwrap();
    let bulk = |v| api(&app, "POST", PATH, Some(v), jwt);
    let read = async |id: &str| {
        api(&app, "GET", &format!("admin/accounts/{id}"), None, jwt)
            .await
            .1["data"]
            .clone()
    };
    let initial =
        json!({"model_mapping":{"public":"upstream"},"model_reasoning_efforts":{"public":"high"}});
    assert_eq!(
        bulk(json!({"account_ids":[ids[0]],"credentials":initial}))
            .await
            .0,
        200
    );
    let rules = json!({" client-* ":" target "});
    let (s, _) =
        bulk(json!({"account_ids":ids,"priority":42,"credentials":{"model_forwarding":rules}}))
            .await;
    assert_eq!(s, 404);
    assert_eq!(read(&ids[0]).await["priority"], 0);
    assert_eq!(
        bulk(json!({"account_ids":[ids[0]],"credentials":{"model_forwarding":rules}}))
            .await
            .0,
        200
    );
    let detail = read(&ids[0]).await;
    assert_eq!(
        detail["credentials"]["model_forwarding"],
        json!({"client-*":"target"})
    );
    assert_eq!(
        detail["credentials"]["model_mapping"],
        initial["model_mapping"]
    );
    let path = format!("admin/accounts/{}", ids[0]);
    let edit = |body| api(&app, "PUT", &path, Some(body), jwt);
    assert_eq!(
        edit(json!({"credentials":{"model_forwarding":{" x ":"a","x":"b"}}}))
            .await
            .0,
        500
    );
    let (s, e) = edit(json!({"credentials":{"model_forwarding":{"gpt-5.4":"ok"}}})).await;
    assert_eq!(s, 400);
    assert_eq!(e["reason"], "MODEL_RETIRED");
    assert_eq!(read(&ids[0]).await["credentials"], detail["credentials"]);
    assert_eq!(
        bulk(json!({"account_ids":[ids[0]],"credentials":{"model_forwarding":{}}}))
            .await
            .0,
        200
    );
    assert_eq!(
        read(&ids[0]).await["credentials"]["model_forwarding"],
        json!({})
    );
    let (code, _) = bulk(json!({"account_ids":ids,"priority":17,"credentials":initial})).await;
    assert_eq!(code, 404);
    let ids = &ids[..2];
    assert_eq!(read(&ids[0]).await["priority"], 0);
    let headers = json!({"header_override_enabled":true,"header_overrides":{"X-Fixture":" abc "}});
    assert_eq!(
        bulk(json!({"account_ids":ids,"credentials":headers}))
            .await
            .0,
        200
    );
    let saved = read(&ids[0]).await;
    assert_eq!(
        saved["credentials"]["model_reasoning_efforts"]["public"],
        "high"
    );
    assert_eq!(saved["credentials"]["header_overrides"]["x-fixture"], "abc");
    assert_eq!(
        read(&ids[1]).await["credentials"]["header_overrides"]["x-fixture"],
        "abc"
    );
    let (code,err)=bulk(json!({"account_ids":ids,"name":"discard","credentials":{"header_overrides":{"Connection":"close"}}})).await;
    assert_eq!(code, 400);
    assert_eq!(err["reason"], "INVALID_HEADER_OVERRIDE");
    assert_eq!(read(&ids[1]).await["name"], "secondary");
    assert_eq!(
        bulk(json!({"filters":{"platform":"openai"},"credentials":{"model_mapping":{}}}))
            .await
            .0,
        200
    );
    let saved = read(&ids[0]).await;
    assert_eq!(saved["credentials"]["model_mapping"], json!({}));
    assert!(
        saved["credentials"]
            .get("model_reasoning_efforts")
            .is_none()
    );
    assert_eq!(saved["credentials"]["header_override_enabled"], true);
}

#[tokio::test]
async fn bulk_metadata_handles_proxy_inheritance_and_probe_eligibility() {
    let (_dir, app, db) = fixture().await;
    let login = login(&app, "a").await;
    let jwt = login["access_token"].as_str();
    let rows = json!([
        {"name":"parent","platform":"openai","type":"oauth","credentials":{"access_token":uuid::Uuid::now_v7()}},
        {"name":"key","platform":"openai","type":"apikey","credentials":{"api_key":uuid::Uuid::now_v7()}}
    ]);
    let pack = json!({"data":{"accounts":rows,"proxies":[{"name":"local","protocol":"http","host":"local.invalid","port":80}]}});
    assert_eq!(
        api(&app, "POST", "admin/accounts/data", Some(pack), jwt)
            .await
            .1["data"]["account_created"],
        2
    );
    let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM upstream_accounts ORDER BY name")
        .fetch_all(&db)
        .await
        .unwrap();
    let proxy: String = sqlx::query_scalar("SELECT id FROM upstream_proxies")
        .fetch_one(&db)
        .await
        .unwrap();
    let key = &ids[0];
    let parent = &ids[1];
    let (code, shadow) = api(
        &app,
        "POST",
        &format!("admin/accounts/{parent}/shadow"),
        Some(json!({})),
        jwt,
    )
    .await;
    assert_eq!(code, 200);
    let child = shadow["data"]["id"].as_str().unwrap();
    let bulk = |v| api(&app, "POST", PATH, Some(v), jwt);
    let read = async |id: &str| {
        api(&app, "GET", &format!("admin/accounts/{id}"), None, jwt)
            .await
            .1["data"]
            .clone()
    };
    let base_url = "https://gateway.invalid/v1";
    let credentials = json!({"base_url":base_url});
    let (code, error) = bulk(json!({"account_ids":[parent,child],"credentials":credentials})).await;
    assert_eq!(code, 400);
    assert_eq!(error["reason"], "SPARK_SHADOW_NO_CREDENTIALS");
    assert!(read(parent).await["credentials"].get("base_url").is_none());
    let transport = json!({"openai_passthrough":true,"openai_responses_flatten_namespaces":true,
        "openai_oauth_responses_websockets_v2_mode":"ctx_pool",
        "openai_oauth_responses_websockets_v2_enabled":true});
    let (code, result) =
        bulk(json!({"account_ids":[parent],"credentials":credentials,"extra":transport})).await;
    assert_eq!(code, 200);
    assert_eq!(result["data"]["success"], 1);
    let saved = read(parent).await;
    assert_eq!(saved["credentials"]["base_url"], base_url);
    assert_eq!(saved["credentials_status"]["has_access_token"], true);
    for (key, value) in transport.as_object().unwrap() {
        assert_eq!(saved["extra"].get(key), Some(value));
    }
    assert_eq!(
        bulk(
            json!({"account_ids":[parent],"credentials":{"base_url":"https://discard.invalid"},
        "extra":{"openai_oauth_responses_websockets_v2_mode":"invalid"}})
        )
        .await
        .0,
        400
    );
    assert_eq!(read(parent).await["credentials"]["base_url"], base_url);
    assert_eq!(
        bulk(json!({"account_ids":ids,"proxy_id":proxy})).await.0,
        200
    );
    assert_eq!(read(child).await["proxy_id"], proxy);
    let (code, err) =
        bulk(json!({"account_ids":[key,child],"proxy_id":null,"name":"discard"})).await;
    assert_eq!(code, 400);
    assert_eq!(err["reason"], "SPARK_SHADOW_PROXY_INHERITED");
    assert_eq!(read(key).await["name"], "key");
    assert_eq!(read(key).await["proxy_id"], proxy);
    assert_eq!(
        bulk(json!({"account_ids":[parent],"proxy_id":null}))
            .await
            .0,
        200
    );
    assert!(read(child).await["proxy_id"].is_null());
    assert_eq!(bulk(json!({"filters":{"search":"key"},"name":"renamed","upstream_billing_probe_enabled":true})).await.0,200);
    let detail = read(key).await;
    assert_eq!(detail["name"], "renamed");
    assert_eq!(detail["proxy_id"], proxy);
    assert_eq!(detail["extra"]["upstream_billing_probe_enabled"], true);
    let (code, err) = bulk(json!({"account_ids":ids,"upstream_billing_probe_enabled":false})).await;
    assert_eq!(code, 400);
    assert_eq!(err["reason"], "UPSTREAM_BILLING_PROBE_ACCOUNT_INVALID");
    assert_eq!(
        read(key).await["extra"]["upstream_billing_probe_enabled"],
        true
    );
    assert_eq!(
        bulk(
            json!({"account_ids":[key,uuid::Uuid::now_v7()],"upstream_billing_probe_enabled":false})
        )
        .await
        .0,
        404
    );
    assert_eq!(
        bulk(json!({"account_ids":[key],"proxy_id":"  ","upstream_billing_probe_enabled":false}))
            .await
            .0,
        200
    );
    let detail = read(key).await;
    assert!(detail["proxy_id"].is_null());
    assert_eq!(detail["extra"]["upstream_billing_probe_enabled"], false);
    assert_eq!(detail["extra"]["upstream_billing_rate_sync_enabled"], false);
}

#[tokio::test]
async fn bulk_long_context_is_owned_by_parent_and_counts_selected_shadows() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let row = json!({"name":"parent","platform":"openai","type":"oauth","credentials":{"access_token":uuid::Uuid::now_v7().to_string()}});
    assert_eq!(
        api(
            &app,
            "POST",
            "admin/accounts/data",
            Some(json!({"data":{"proxies":[],"accounts":[row]}})),
            jwt
        )
        .await
        .1["data"]["account_created"],
        1
    );
    let parent: String = sqlx::query_scalar("SELECT id FROM upstream_accounts")
        .fetch_one(&db)
        .await
        .unwrap();
    let (code, created) = api(
        &app,
        "POST",
        &format!("admin/accounts/{parent}/shadow"),
        Some(json!({})),
        jwt,
    )
    .await;
    assert_eq!(code, 200);
    let child = created["data"]["id"].as_str().unwrap();
    let bulk = |v| api(&app, "POST", PATH, Some(v), jwt);
    let on = json!({"openai_long_context_billing_enabled":true});
    let off = json!({"openai_long_context_billing_enabled":false});
    assert_eq!(
        bulk(json!({"account_ids":[child],"extra":on})).await.1["reason"],
        "OPENAI_LONG_CONTEXT_PARENT_REQUIRED"
    );
    let (code, changed) = bulk(json!({"account_ids":[parent,child],"extra":on})).await;
    assert_eq!(code, 200);
    assert_eq!(changed["data"]["long_context_inherited_count"], 1);
    let path = format!("admin/accounts/{child}");
    let read = || api(&app, "GET", &path, None, jwt);
    assert_eq!(
        read().await.1["data"]["extra"]["openai_long_context_billing_enabled"],
        true
    );
    let (code, changed) = bulk(json!({"account_ids":[child],"priority":7,"extra":off})).await;
    assert_eq!(code, 200);
    assert_eq!(changed["data"]["long_context_inherited_count"], 1);
    let (_, detail) = read().await;
    assert_eq!(detail["data"]["priority"], 7);
    assert_eq!(
        detail["data"]["extra"]["openai_long_context_billing_enabled"],
        true
    );
    assert_eq!(
        bulk(json!({"account_ids":[parent],"extra":off})).await.0,
        200
    );
    assert_eq!(
        read().await.1["data"]["extra"]["openai_long_context_billing_enabled"],
        false
    );
    let parent_path = format!("admin/accounts/{parent}");
    let save_parent = |v| api(&app, "PUT", &parent_path, Some(v), jwt);
    assert_eq!(save_parent(json!({"extra":on})).await.0, 200);
    let rejected =
        save_parent(json!({"name":"discard","extra":{"openai_long_context_billing_enabled":null}}))
            .await;
    assert_eq!(rejected.0, 400);
    assert_eq!(rejected.1["reason"], "OPENAI_LONG_CONTEXT_BILLING_INVALID");
    let (_, saved) = save_parent(json!({"extra":{}})).await;
    assert_eq!(saved["data"]["name"], "parent");
    assert_eq!(
        saved["data"]["extra"]["openai_long_context_billing_enabled"],
        true
    );
    let (code, inherited) = api(&app, "PUT", &path, Some(json!({"extra":off})), jwt).await;
    assert_eq!(code, 200);
    assert_eq!(
        inherited["data"]["extra"]["openai_long_context_billing_enabled"],
        true
    );
    let missing = uuid::Uuid::now_v7();
    let (code, error) = bulk(json!({"account_ids":[parent,missing],"extra":off})).await;
    assert_eq!(code, 400);
    assert_eq!(error["metadata"]["account_id"], missing.to_string());
    assert_eq!(
        read().await.1["data"]["extra"]["openai_long_context_billing_enabled"],
        true
    );
}

#[tokio::test]
async fn openai_capabilities_and_responses_mode_validate_every_target() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let rows:Vec<_>=["openai","grok"].iter().map(|p|json!({"name":p,"platform":p,"type":"apikey","credentials":{"api_key":uuid::Uuid::now_v7().to_string()}})).collect();
    assert_eq!(
        api(
            &app,
            "POST",
            "admin/accounts/data",
            Some(json!({"data":{"proxies":[],"accounts":rows}})),
            jwt
        )
        .await
        .1["data"]["account_created"],
        2
    );
    let ids: Vec<String> =
        sqlx::query_scalar("SELECT id FROM upstream_accounts ORDER BY platform DESC")
            .fetch_all(&db)
            .await
            .unwrap();
    let bulk = |v| api(&app, "POST", PATH, Some(v), jwt);
    let path = format!("admin/accounts/{}", ids[0]);
    let detail = || api(&app, "GET", &path, None, jwt);
    let (code,error)=bulk(json!({"account_ids":ids,"priority":17,"credentials":{"openai_capabilities":["embeddings"]}})).await;
    assert_eq!(code, 400);
    assert_eq!(error["metadata"]["account_id"], ids[1]);
    assert_eq!(detail().await.1["data"]["priority"], 0);
    let one = json!([ids[0]]);
    assert_eq!(
        bulk(json!({"account_ids":one,"extra":{"openai_responses_mode":"force_responses"}}))
            .await
            .0,
        200
    );
    assert_eq!(
        detail().await.1["data"]["extra"]["openai_responses_mode"],
        "force_responses"
    );
    assert_eq!(bulk(json!({"account_ids":one,"credentials":{"openai_capabilities":["embeddings","embeddings"]}})).await.0,200);
    let (_, doc) = detail().await;
    assert_eq!(
        doc["data"]["credentials"]["openai_capabilities"],
        json!(["embeddings"])
    );
    assert!(doc["data"]["extra"]["openai_responses_mode"].is_null());
    assert_eq!(
        bulk(json!({"account_ids":one,"extra":{"openai_responses_mode":"force_chat_completions"}}))
            .await
            .0,
        400
    );
    assert_eq!(
        bulk(json!({"account_ids":one,"credentials":{"openai_capabilities":[]}}))
            .await
            .1["reason"],
        "OPENAI_ENDPOINT_CAPABILITIES_INVALID"
    );
    assert_eq!(bulk(json!({"account_ids":one,"credentials":{"openai_capabilities":["embeddings","chat_completions"]}})).await.0,200);
    assert!(detail().await.1["data"]["credentials"]["openai_capabilities"].is_null());
}

#[tokio::test]
async fn toolbar_updates_match_original_results_and_roll_back_together() {
    let (_dir, app, db) = fixture().await;
    let a = login_only(&app, "a").await;
    let token = a["access_token"].as_str();
    let member = login(&app, "b").await;
    let call = async |body: Value| api(&app, "POST", PATH, Some(body), token).await;
    for (jwt, expected) in [
        (None, 401),
        (member["access_token"].as_str(), 403),
        (token, 423),
    ] {
        assert_eq!(
            api(&app, "POST", PATH, Some(json!({})), jwt).await.0,
            expected
        );
    }
    admin_compliance::acknowledge_fixture(&app, token).await;
    let ids = account_batch_reset::seed(&app, token.unwrap(), &["A", "B", "C"]).await;
    let selected = json!([ids[1].to_uppercase(), uuid::Uuid::now_v7(), ids[0], ids[1]]);
    let body = json!({"account_ids":selected,"schedulable":false,"filters":{"search":"C"}});
    let enabled = || {
        sqlx::query_scalar::<_, i64>("SELECT sum(schedulable) FROM upstream_account_data")
            .fetch_one(&db)
    };
    let events = || {
        sqlx::query_scalar::<_, String>("SELECT payload FROM account_scheduler_events WHERE event_type='account_bulk_changed' ORDER BY id").fetch_all(&db)
    };
    for invalid in [
        json!({"account_ids":[ids[0],"illegal"],"schedulable":false}),
        json!({"account_ids":[ids[0]], "schedulable":false,"proxy_id":false}),
    ] {
        assert_ne!(call(invalid).await.0, 200);
    }
    sqlx::query("CREATE TRIGGER refuse_event BEFORE INSERT ON account_scheduler_events BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    assert_eq!(call(body.clone()).await.0, 500);
    assert_eq!(enabled().await.unwrap(), 3);
    assert!(events().await.unwrap().is_empty());
    sqlx::query("DROP TRIGGER refuse_event")
        .execute(&db)
        .await
        .unwrap();
    let (status, response) = call(body).await;
    assert_eq!(status, 200);
    let results: Vec<_> = selected
        .as_array()
        .unwrap()
        .iter()
        .map(|id| json!({"account_id":id,"success":true}))
        .collect();
    assert_eq!(
        response["data"],
        json!({"success":4,"failed":0,"success_ids":selected,"failed_ids":[],"results":results})
    );
    assert_eq!(enabled().await.unwrap(), 1);
    assert_eq!(
        serde_json::from_str::<Value>(&events().await.unwrap()[0]).unwrap(),
        json!({"account_ids":selected})
    );
    let result =
        call(json!({"filters":{"status":"unschedulable","platform":"openai"},"schedulable":true}))
            .await;
    assert_eq!(result.1["data"]["success_ids"], json!([ids[0], ids[1]]));
    assert_eq!(enabled().await.unwrap(), 3);
    let empty = call(json!({"filters":{"search":"Never"},"schedulable":false})).await;
    assert_eq!(
        empty.1["data"],
        json!({"success":0,"failed":0,"success_ids":[],"failed_ids":[],"results":[]})
    );
    assert_eq!(events().await.unwrap().len(), 2);
    let missing = call(json!({"account_ids":[uuid::Uuid::now_v7()],"schedulable":false})).await;
    assert_eq!(missing.1["data"]["success"], 1);
    assert_eq!(events().await.unwrap().len(), 2);
    for (body, msg) in [
        (
            json!({"schedulable":false}),
            "account_ids or filters is required",
        ),
        (
            json!({"account_ids":[ids[0]],"schedulable":null}),
            "No updates provided",
        ),
    ] {
        let (code, data) = call(body).await;
        assert_eq!(code, 400);
        assert_eq!(data["message"], msg);
    }
}

#[tokio::test]
async fn archived_accounts_keep_their_flags_and_temporary_blocks_survive_enabling() {
    let (_dir, app, db) = fixture().await;
    let auth = login(&app, "a").await;
    let token = auth["access_token"].as_str();
    let ids = account_batch_reset::seed(&app, token.unwrap(), &["A", "B"]).await;
    sqlx::query("UPDATE upstream_accounts SET deleted_at='2025-01-01' WHERE id=?")
        .bind(&ids[0])
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE upstream_account_data SET schedulable=0,temp_unschedulable_until=unixepoch()+86400 WHERE account_id=?")
        .bind(&ids[1]).execute(&db).await.unwrap();
    let post = async |body| api(&app, "POST", PATH, Some(body), token).await;
    assert_eq!(
        post(json!({"account_ids":[ids[0]], "schedulable":false}))
            .await
            .1["data"]["success_ids"],
        json!([ids[0]])
    );
    assert!(
        sqlx::query_scalar::<_, bool>(
            "SELECT schedulable FROM upstream_account_data WHERE account_id=?"
        )
        .bind(&ids[0])
        .fetch_one(&db)
        .await
        .unwrap()
    );
    assert_eq!(
        post(json!({"filters":{"search":" B "},"schedulable":true}))
            .await
            .1["data"]["success"],
        0
    );
    assert_eq!(
        post(json!({"filters":{"status":"temp_unschedulable"},"schedulable":true}))
            .await
            .1["data"]["success_ids"],
        json!([ids[1]])
    );
    for (state, count) in [("active", 0), ("temp_unschedulable", 1)] {
        let (_, page) = api(
            &app,
            "GET",
            &format!("admin/accounts?status={state}"),
            None,
            token,
        )
        .await;
        assert_eq!(page["data"]["total"], count);
    }
    let (status, data) =
        post(json!({"filters":{"expiry_status":"wrong"},"schedulable":false})).await;
    assert_eq!(status, 400);
    assert_eq!(data["reason"], "INVALID_EXPIRY_STATUS_FILTER");
    assert_eq!(
        post(json!({"filters":{"group":"bad-group"},"schedulable":false}))
            .await
            .0,
        500
    );
    let (status, result) = post(json!({"filters":{"privacy_mode":" "},"schedulable":false})).await;
    assert_eq!(status, 200);
    assert_eq!(result["data"]["success_ids"], json!([]));
    for tier in [" ", " __unrecognized__ "] {
        let (status, result) =
            post(json!({"filters":{"subscription_tier":tier},"schedulable":false})).await;
        assert_eq!(status, 200);
        assert_eq!(result["data"]["success_ids"], json!([]));
    }
    let (enabled,blocked): (bool,bool) = sqlx::query_as("SELECT schedulable,temp_unschedulable_until>unixepoch() FROM upstream_account_data WHERE account_id=?")
        .bind(&ids[1]).fetch_one(&db).await.unwrap();
    assert!(enabled && blocked);
}

#[tokio::test]
async fn bulk_group_edit_checks_all_groups_before_writes_and_reports_each_binding() {
    let (_dir, app, db) = fixture().await;
    let auth = login(&app, "a").await;
    let token = auth["access_token"].as_str();
    let ids =
        account_batch_reset::seed(&app, token.unwrap(), &["Batch group A", "Batch group B"]).await;
    let absent = uuid::Uuid::now_v7().to_string();
    let g1 = uuid::Uuid::now_v7().to_string();
    let g2 = uuid::Uuid::now_v7().to_string();
    for (id, name) in [(&g1, "first"), (&g2, "second")] {
        sqlx::query("INSERT INTO groups(id,name,platform) VALUES(?,?,'openai')")
            .bind(id)
            .bind(name)
            .execute(&db)
            .await
            .unwrap();
    }
    let post = async |data| api(&app, "POST", PATH, Some(data), token).await;
    let bindings = || {
        sqlx::query_as::<_,(String,String,i64)>("SELECT account_id,group_id,priority FROM upstream_account_groups ORDER BY account_id,priority").fetch_all(&db)
    };
    let empty = post(json!({"filters":{"search":"not present"},"group_ids":[absent]})).await;
    assert_eq!(empty.0, 200);
    assert_eq!(empty.1["data"]["success_ids"], json!([]));
    let initial = post(json!({"filters":{"search":"Batch group "},"group_ids":[g2,g1]})).await;
    assert_eq!(initial.0, 200);
    assert_eq!(initial.1["data"]["success_ids"], json!(ids));
    let before = bindings().await.unwrap();
    assert_eq!(before.len(), 4);
    let detail = api(
        &app,
        "GET",
        &format!("admin/accounts/{}", ids[0]),
        None,
        token,
    )
    .await;
    assert_eq!(detail.1["data"]["group_ids"], json!([g2, g1]));
    for (group, priority) in [(&g2, 1), (&g1, 2)] {
        assert_eq!(
            before
                .iter()
                .filter(|(_, g, p)| g == group && *p == priority)
                .count(),
            2
        );
    }
    let bad = post(json!({"account_ids":ids,"group_ids":[absent],"schedulable":false})).await;
    assert_eq!(
        (bad.0, bad.1["reason"].as_str()),
        (404, Some("GROUP_NOT_FOUND"))
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT sum(schedulable) FROM upstream_account_data")
            .fetch_one(&db)
            .await
            .unwrap(),
        2
    );
    let duplicate = post(json!({"account_ids":ids,"group_ids":[g1,g1]})).await;
    assert_eq!(duplicate.0, 200);
    assert_eq!(duplicate.1["data"]["failed_ids"], json!(ids));
    assert_eq!(bindings().await.unwrap(), before);
    let selected = json!([ids[0], absent, ids[0]]);
    let mixed = post(json!({"account_ids":selected,"group_ids":[g1],"schedulable":false})).await;
    assert_eq!(mixed.0, 200);
    assert_eq!(mixed.1["data"]["success_ids"], json!([ids[0], ids[0]]));
    assert_eq!(mixed.1["data"]["failed_ids"], json!([absent]));
    assert_eq!(mixed.1["data"]["results"][1]["success"], false);
    assert_eq!(bindings().await.unwrap().len(), 3);
    let cleared = post(json!({"account_ids":[ids[0],absent],"group_ids":[]})).await;
    assert_eq!(cleared.1["data"]["success_ids"], json!([ids[0], absent]));
    assert!(
        bindings()
            .await
            .unwrap()
            .iter()
            .all(|(id, _, _)| id == &ids[1])
    );
    // Authorization can change between per-account commits.
    sqlx::query("CREATE TRIGGER withdraw_bulk_role AFTER INSERT ON account_scheduler_events
                 WHEN NEW.event_type='account_groups_changed' BEGIN DELETE FROM admin_compliance_receipts; END")
        .execute(&db).await.unwrap();
    let denied = post(json!({"account_ids":ids,"group_ids":[g1]})).await;
    assert_eq!(denied.0, 423);
    let remaining = bindings().await.unwrap();
    assert!(remaining.contains(&(ids[0].clone(), g1.clone(), 1)));
    assert!(remaining.contains(&(ids[1].clone(), g2.clone(), 1)));
    assert!(remaining.contains(&(ids[1].clone(), g1.clone(), 2)));
}

#[tokio::test]
async fn bulk_scalar_updates_keep_protected_concurrency_and_match_file_boundaries() {
    let (_dir, app, db) = fixture().await;
    let auth = login(&app, "a").await;
    let token = auth["access_token"].as_str();
    let rows: Vec<_> = [Value::Null, json!(true), json!("true"), json!("TRUE")]
        .into_iter()
        .enumerate()
        .map(|(i, flag)| {
            json!({"name":format!("numeric {i}"),"platform":"openai","type":"apikey",
        "credentials":{"api_key":uuid::Uuid::now_v7()},"extra":{"anti_degrade":{"enabled":flag}}})
        })
        .collect();
    let import = async |rows: Vec<Value>| {
        api(
            &app,
            "POST",
            "admin/accounts/data",
            Some(json!({"data":{"proxies":[],"accounts":rows}})),
            token,
        )
        .await
    };
    assert_eq!(import(rows.clone()).await.1["data"]["account_created"], 4);
    let post = async |body| api(&app, "POST", PATH, Some(body), token).await;
    let list = async || {
        api(
            &app,
            "GET",
            "admin/accounts?sort_by=name&sort_order=asc",
            None,
            token,
        )
        .await
        .1["data"]["items"]
            .as_array()
            .unwrap()
            .clone()
    };
    let initial = list().await;
    assert!(initial.iter().all(|r| r.get("load_factor").is_none()));
    let ids: Vec<_> = initial.iter().map(|r| r["id"].clone()).collect();
    for row in &initial {
        assert_eq!(row["protection_mode"], "generic");
        assert_eq!(row["concurrency"], 16);
    }
    // Exercise both protected and explicitly disabled accounts after normal file import.
    for index in [0, 3] {
        let id = ids[index].as_str().unwrap();
        let toggle = format!("admin/accounts/{id}/anti-degrade");
        assert_eq!(
            api(
                &app,
                "PUT",
                &toggle,
                Some(json!({"enabled":false,"confirm_disable":true})),
                token
            )
            .await
            .0,
            200
        );
    }
    let body = json!({"filters":{"search":"numeric "},"priority":-2,"concurrency":-3,"load_factor":12,"status":"inactive"});
    assert_eq!(post(body.clone()).await.0, 200);
    let changed = list().await;
    for (i, row) in changed.iter().enumerate() {
        assert_eq!(row["priority"], -2);
        assert_eq!(row["concurrency"], if matches!(i, 1 | 2) { 16 } else { -3 });
        assert_eq!(row["load_factor"], 12);
        assert_eq!(row["status"], "inactive");
        assert_eq!(row["schedulable"], true);
    }
    let events = || {
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM account_scheduler_events WHERE event_type='account_bulk_changed'",
        )
        .fetch_one(&db)
    };
    assert_eq!(events().await.unwrap(), 1);
    for limit in [0, -10] {
        assert_eq!(
            post(json!({"account_ids":ids,"load_factor":limit})).await.0,
            200
        );
    }
    assert_eq!(list().await, changed);
    assert_eq!(events().await.unwrap(), 1);
    for (field, value, code) in [
        ("load_factor", json!(10001), 500),
        ("priority", json!(2147483648_i64), 500),
        ("concurrency", json!(1.5), 400),
        ("status", json!("unknown"), 400),
    ] {
        let mut request = json!({"account_ids":ids,"schedulable":false});
        request[field] = value;
        assert_eq!(post(request).await.0, code);
    }
    assert_eq!(list().await, changed);
    assert_eq!(
        post(json!({"filters":{"search":"absent"},"load_factor":10001}))
            .await
            .1["data"]["success"],
        0
    );
    sqlx::query("CREATE TRIGGER reject_bulk BEFORE INSERT ON account_scheduler_events BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    assert_eq!(post(json!({"account_ids":ids,"status":"active","load_factor":10,"concurrency":3,"priority":8,"schedulable":false})).await.0,500);
    assert_eq!(list().await, changed);
    let mut invalid = rows[0].clone();
    invalid["priority"] = json!(-2);
    assert_eq!(import(vec![invalid]).await.1["data"]["account_failed"], 1);
}
