use super::*;

const PATH: &str = "admin/groups/00000000-0000-7000-8000-000000000001";

#[tokio::test]
async fn group_pricing_replaces_by_value_without_rounding_or_leaking_operator_fields() {
    let (_dir, app, _db) = fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let put = |v| api(&app, "PUT", PATH, Some(v), jwt);
    let exact: Value = serde_json::from_str("1.234567890123456789e-8").unwrap();
    let prices = json!([
        {"platform":"  ","id":"drop","channel_id":"drop","models":[" Claude-X.1 "],"input_price":exact,"cache_write_12h_price":0,"reasoning_effort_multipliers":{"high":1.125},"unknown":"drop","time_pricing":{"periods":[]},"intervals":[{"min_tokens":9,"input_price":0},{"min_tokens":0,"max_tokens":9,"cache_write_1h_price":exact}]},
        {"platform":"other","models":["claude-x-1"],"billing_mode":"image","intervals":[{"tier_label":"small","per_request_price":0},{"tier_label":"large","per_request_price":1}]},
        {"models":["clip"],"billing_mode":"video","per_request_price":0,"reasoning_effort_multipliers":{}},
        {"models":["single"],"billing_mode":"per_request","per_request_price":3}
    ]);
    let (s, v) = put(json!({"model_pricing":prices})).await;
    assert_eq!(s, 200, "{v}");
    let saved = &v["data"]["model_pricing"];
    assert_eq!(saved[0]["platform"], "openai");
    assert_eq!(saved[0]["billing_mode"], "");
    assert_eq!(saved[0]["models"], json!(["Claude-X.1"]));
    assert_eq!(saved[0]["input_price"], exact);
    assert_eq!(saved[0]["cache_write_12h_price"], 0);
    assert_eq!(
        saved[0]["reasoning_effort_multipliers"],
        json!({"high":1.125})
    );
    assert_eq!(saved[0]["intervals"][0]["min_tokens"], 9);
    assert_eq!(saved[0]["intervals"][1]["cache_write_1h_price"], exact);
    for key in ["time_pricing", "id", "channel_id", "unknown"] {
        assert!(saved[0].get(key).is_none());
    }
    assert_eq!(saved[1]["intervals"][1]["tier_label"], "large");
    assert_eq!(saved[2]["reasoning_effort_multipliers"], json!({}));
    assert!(saved[3]["reasoning_effort_multipliers"].is_null());
    for patch in [json!({"description":"edit"}), json!({"model_pricing":null})] {
        assert_eq!(put(patch).await.1["data"]["model_pricing"], *saved);
    }
    assert_eq!(
        api(&app, "GET", PATH, None, jwt).await.1["data"]["model_pricing"],
        *saved
    );
    let normal = api(
        &app,
        "GET",
        "groups/available",
        None,
        user["access_token"].as_str(),
    )
    .await;
    assert_eq!(normal.0, 200);
    assert!(
        normal.1["data"][0]
            .as_object()
            .unwrap()
            .get("model_pricing")
            .is_none()
    );
    assert_eq!(
        put(json!({"model_pricing":[]})).await.1["data"]["model_pricing"],
        json!([])
    );
}

#[tokio::test]
async fn group_pricing_rejects_invalid_entries_atomically_with_upstream_reasons() {
    let (_dir, app, _db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let get = || api(&app, "GET", PATH, None, jwt);
    let before = get().await.1;
    for (entry, reason) in [
        (json!({"models":[]}), "GROUP_MODEL_PRICING_MODELS_REQUIRED"),
        (json!({"models":[" x ","X"]}), "MODEL_PATTERN_CONFLICT"),
        (
            json!({"models":["CLAUDE-opus-4.1*","claude-opus-4-1-more"]}),
            "MODEL_PATTERN_CONFLICT",
        ),
        (json!({"models":["a*","ab*"]}), "MODEL_PATTERN_CONFLICT"),
        (
            json!({"billing_mode":"per_request"}),
            "BILLING_MODE_MISSING_PRICE",
        ),
        (
            json!({"image_output_price":-0.0000000001}),
            "NEGATIVE_PRICE",
        ),
        (
            json!({"intervals":[{"min_tokens":0,"max_tokens":3,"input_price":1},{"min_tokens":2,"input_price":0}]}),
            "INVALID_PRICING_INTERVALS",
        ),
        (
            json!({"billing_mode":"image","intervals":[{"min_tokens":3,"max_tokens":3,"per_request_price":1}]}),
            "INVALID_PRICING_INTERVALS",
        ),
        (
            json!({"intervals":[{"cache_write_12h_price":-1}]}),
            "INVALID_PRICING_INTERVALS",
        ),
        (json!({"intervals":[{}]}), "INTERVAL_MISSING_PRICE"),
        (
            json!({"time_pricing":{"periods":[{}]}}),
            "GROUP_MODEL_TIME_PRICING_UNSUPPORTED",
        ),
    ] {
        let mut entry = entry;
        if entry.get("models").is_none() {
            entry["models"] = json!(["test"]);
        }
        let (s, v) = api(
            &app,
            "PUT",
            PATH,
            Some(json!({"name":"should-not-persist","model_pricing":[{"models":["first"]},entry]})),
            jwt,
        )
        .await;
        assert_eq!(s, 400, "{reason}: {v}");
        assert_eq!(v["reason"], reason);
        assert_eq!(get().await.1, before);
    }
}

#[tokio::test]
async fn group_pricing_wire_rejects_retired_or_invalid_efforts_before_service_validation() {
    let (_dir, app, _db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let before = api(&app, "GET", PATH, None, jwt).await.1;
    for entry in [
        json!({"max_reasoning_effort_multiplier":null}),
        json!({"max_reasoning_effort_multiplier":3}),
        json!({"reasoning_effort_multipliers":{"other":1}}),
        json!({"reasoning_effort_multipliers":{"max":0}}),
    ] {
        let (s, v) = api(
            &app,
            "PUT",
            PATH,
            Some(json!({"name":"not committed","model_pricing":[{"models":[]},entry]})),
            jwt,
        )
        .await;
        assert_eq!(s, 400);
        assert!(v.get("reason").is_none(), "{v}");
        assert!(
            v["message"]
                .as_str()
                .unwrap()
                .contains("reasoning_effort_multipliers")
        );
        assert_eq!(api(&app, "GET", PATH, None, jwt).await.1, before);
    }
}

#[cfg(feature = "legacy-postgres")]
#[tokio::test]
async fn migrated_pricing_must_not_silently_drop_retired_effort_prices() {
    let (_dir, _app, db) = fixture().await;
    let raw: String = sqlx::query_scalar("SELECT admin_config FROM groups LIMIT 1")
        .fetch_one(&db)
        .await
        .unwrap();
    let mut cfg: Value = serde_json::from_str(&raw).unwrap();
    cfg["model_pricing"] = json!([{"models":["fixture"],"max_reasoning_effort_multiplier":null}]);
    assert!(easyapi::legacy_group_admin_config(&cfg).is_err());
    cfg["model_pricing"] = json!([{"models":["fixture"],"reasoning_effort_multipliers":{}}]);
    let projected: Value =
        serde_json::from_str(&easyapi::legacy_group_admin_config(&cfg).unwrap()).unwrap();
    assert_eq!(
        projected["model_pricing"][0]["reasoning_effort_multipliers"],
        json!({})
    );
}
