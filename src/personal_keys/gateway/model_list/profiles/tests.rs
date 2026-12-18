use super::*;

fn member(target: &str, metadata: Value) -> Member {
    Member {
        id: "synthetic".into(),
        platform: "openai".into(),
        openai_official: true,
        grok_official: None,
        visible: true,
        pin_eligible: true,
        api_key: false,
        raw_chat: false,
        oauth: false,
        passthrough: false,
        forwarding: Default::default(),
        synced_models: serde_json::from_value(metadata).unwrap(),
        mapping: [("public".to_owned(), target.to_owned())].into(),
    }
}

#[test]
fn conflicting_aliases_use_public_descriptor_and_each_accounts_snapshot() {
    let first = member(
        "one",
        json!({"one":{"reasoning":true,"supported_reasoning_levels":["medium","high"],"input_modalities":["text","image"],"context_window":42000,"display_name":"Internal one"}}),
    );
    let mut second = member("two", json!({}));
    second.api_key = true;
    let mut accounts = [first, second];
    let public = metadata_model("public", &accounts);
    assert_eq!(public, "public");
    let value = descriptor("public", public, &accounts);
    assert!(value.get("default_reasoning_level").is_none());
    assert_eq!(value["supported_reasoning_levels"], json!([]));
    assert_eq!(value["input_modalities"], json!(["text"]));
    assert_eq!(value["context_window"], 272000);
    accounts[1].synced_models=serde_json::from_value(json!({"two":{"reasoning":true,"supported_reasoning_levels":["high"],"input_modalities":["text"],"context_window":18000}})).unwrap();
    let value = descriptor("public", "public", &accounts);
    assert_eq!(value["default_reasoning_level"], "high");
    assert_eq!(value["display_name"], "public");
    assert_eq!(value["context_window"], 18000);
}

#[test]
fn retired_provider_names_use_the_custom_model_profile() {
    for id in [
        "anthropic/claude-opus-4-5",
        "models/anthropic.claude-haiku-5-5-20261001-thinking",
        "xai/grok-4.6-latest",
        "grok-build",
        "grok-build-latest",
    ] {
        let value = descriptor(id, id, &[]);
        assert_eq!(value["display_name"], id);
        assert_eq!(value["context_window"], 272000);
        assert_eq!(
            value["supported_reasoning_levels"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(value["supported_reasoning_levels"][0]["effort"], "none");
        assert_eq!(value["default_reasoning_level"], "none");
    }
}

#[test]
fn published_text_catalog_builds_without_account_metadata() {
    for row in crate::accounts::default_model_rows("openai") {
        let id = row["id"].as_str().unwrap();
        if id.starts_with("gpt-image-") {
            continue;
        }
        let model = descriptor(id, id, &[]);
        assert_eq!(model["slug"], id);
    }
    let sol = descriptor("gpt-6-sol", "gpt-6-sol", &[]);
    assert_eq!(sol["supported_reasoning_levels"][0]["effort"], "none");
    assert_eq!(sol["service_tiers"].as_array().unwrap().len(), 1);
    let astra = descriptor("gpt-6", "gpt-6", &[]);
    assert_eq!(astra["supported_reasoning_levels"][0]["effort"], "low");
    assert_eq!(astra["service_tiers"].as_array().unwrap().len(), 2);
}

#[test]
fn non_default_gpt_names_keep_public_ids_and_family_specific_capabilities() {
    for (id, default, context, max, tiers, verbosity) in [
        ("gpt-4o", "none", 272000, 272000, 0, false),
        ("gpt-5.1", "medium", 272000, 272000, 0, false),
        ("vendor/GPT5.3codexspark", "medium", 272000, 272000, 0, true),
        ("gpt-5.6-2026-11-20", "medium", 272000, 872000, 2, true),
        ("gpt-5.6-preview", "medium", 272000, 272000, 1, true),
        (
            "vendor/GPT6__LUNA-dated",
            "medium",
            1050000,
            1050000,
            1,
            true,
        ),
        ("gpt-6-preview", "none", 272000, 272000, 0, true),
    ] {
        let m = descriptor(id, id, &[]);
        assert_eq!(m["slug"], id);
        assert_eq!(m["default_reasoning_level"], default, "{id}");
        assert_eq!(m["context_window"], context, "{id}");
        assert_eq!(m["max_context_window"], max, "{id}");
        assert_eq!(m["service_tiers"].as_array().unwrap().len(), tiers, "{id}");
        assert_eq!(m["support_verbosity"], verbosity, "{id}");
    }
    let gpt51 = descriptor("gpt-5.1", "gpt-5.1", &[]);
    assert_eq!(
        gpt51["model_messages"]["instructions_template"],
        include_str!("instructions_gpt5_1.txt")
    );
    let spark = descriptor("vendor/GPT5.3codexspark", "vendor/GPT5.3codexspark", &[]);
    assert_eq!(spark["display_name"], "GPT-5.3 Codex Spark");
}

#[test]
fn gpt62_targets_keep_fixed_agent_capabilities_after_sync() {
    let target = "openai/GPT62_ASTRA_MAX";
    let stale = member(
        target,
        json!({(target):{"reasoning":false,"context_window":123,"input_modalities":["text"]}}),
    );
    let value = descriptor("public", target, &[stale]);
    assert_eq!(value["context_window"], 1050000);
    assert_eq!(value["max_context_window"], 1050000);
    assert_eq!(value["default_reasoning_level"], "medium");
    assert_eq!(value["input_modalities"], json!(["text", "image"]));
    assert_eq!(value["service_tiers"][1]["id"], "ultrafast");
}

#[test]
fn custom_routed_target_requires_explicit_capabilities() {
    let target = "deepseek-v4-pro";
    let value = descriptor("public", target, &[member(target, json!({}))]);
    assert_eq!(value["display_name"], "public");
    assert_eq!(value["context_window"], 272000);
    assert_eq!(value["default_reasoning_level"], "none");
    assert_eq!(value["supports_parallel_tool_calls"], false);
    assert_eq!(
        value["model_messages"]["instructions_template"],
        descriptor("public", "public", &[])["model_messages"]["instructions_template"]
    );
    let account = member(
        target,
        json!({(target): {"context_window":1000000,"reasoning":true,"supported_reasoning_levels":["high"]}}),
    );
    let synced = descriptor("public", target, &[account]);
    assert_eq!(synced["display_name"], "public");
    assert_eq!(synced["context_window"], 1000000);
    assert_eq!(synced["default_reasoning_level"], "high");
}

#[test]
fn wildcard_capabilities_include_only_accounts_serving_the_public_name() {
    let target = "gpt-6.1-terra";
    let public = "team-a";
    let mut claimant = member(target, json!({(target):{"context_window":200000}}));
    claimant.mapping = [("team-*".into(), target.into())].into();
    let mut unrelated = member(target, json!({}));
    unrelated.mapping = [("other".into(), target.into())].into();
    let mut unrestricted = member(target, json!({(public):{"context_window":90000}}));
    unrestricted.mapping.clear();
    let value = descriptor(public, target, &[claimant, unrelated, unrestricted]);
    assert_eq!(value["context_window"], 90000);
    assert_eq!(value["display_name"], public);
}

#[test]
fn capability_candidates_apply_forwarding_before_account_whitelist() {
    let mut account = member("gpt-6.1-terra", json!({}));
    account.oauth = true;
    assert!(!account.supports("third-party"));
    account
        .forwarding
        .insert("third-*".into(), "gpt-6.1-sol".into());
    assert!(account.supports("third-party"));
    account
        .forwarding
        .insert("third-*".into(), "gpt-5.4".into());
    account.passthrough = true;
    assert!(!account.supports("third-party"));
    assert!(account.supports("unlisted"));
    account.mapping.clear();
    account.passthrough = false;
    assert!(!account.supports("provider/kimi-k3"));
    assert!(!account.supports("k3-256k"));
    assert!(account.supports("team-a"));
}

#[test]
fn qualified_models_use_official_profiles_and_original_metadata_keys() {
    let target = "provider/GPT61-SOL-2024-02-29";
    let mut account = member(target, json!({(target):{"context_window":321000}}));
    account.api_key = true;
    let value = descriptor("public", target, &[account]);
    assert_eq!(value["slug"], "public");
    assert_eq!(value["display_name"], "public");
    assert_eq!(value["context_window"], 321000);
    assert_eq!(value["use_responses_lite"], false);
    let target = "vendor/GPT6.1_TERRA_HIGH";
    let mut account = member(target, json!({}));
    account.api_key = true;
    let value = descriptor("public", target, &[account]);
    assert_eq!(value["use_responses_lite"], TERRA["use_responses_lite"]);
    for invalid in [
        "gpt-6.1-sol-2023-02-29",
        "gpt-6.1-terra-ultra",
        "gpt-6.1-terra-2024-02-29",
    ] {
        let model = descriptor("public", invalid, &[member(invalid, json!({}))]);
        assert_eq!(model["context_window"], 272000);
        assert_eq!(model["default_reasoning_level"], "none");
    }
}

#[test]
fn combines_synced_capabilities_across_persistently_enabled_accounts() {
    let target = "gpt-6.1-terra";
    let first = member(
        target,
        json!({(target):{
            "display_name":"Internal provider", "context_window":150000, "max_context_window":200000,
            "reasoning":true,"supported_reasoning_levels":["minimal","extra-high","medium"],
            "default_reasoning_level":"medium","input_modalities":["image","text"],
            "codex_tool_capabilities":{"supports_search_tool":true,"tool_mode":"code"}
        }}),
    );
    let mut second = member(
        target,
        json!({(target):{
            "context_window":95000,"max_context_window":180000,"input_modalities":["text"],
            "reasoning":true,"supported_reasoning_levels":["medium","xhigh"],"default_reasoning_level":"xhigh",
            "codex_tool_capabilities":{"supports_search_tool":false,"tool_mode":"code"}
        }}),
    );
    second.visible = false;
    let value = descriptor("public", target, &[first, second]);
    assert_eq!(value["display_name"], "public");
    assert_eq!(value["context_window"], 95000);
    assert_eq!(value["max_context_window"], 180000);
    assert_eq!(value["default_reasoning_level"], "xhigh");
    assert_eq!(
        value["supported_reasoning_levels"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(value["input_modalities"], json!(["text"]));
    assert_eq!(value["supports_search_tool"], false);
    assert_eq!(value["tool_mode"], "code");
}

#[test]
fn missing_snapshot_preserves_baseline_and_intersects_declared_tools() {
    let target = "gpt-6.1-sol";
    let mut first = member(
        target,
        json!({(target):{"context_window":12000,"codex_tool_capabilities":{"supports_search_tool":true}}}),
    );
    first.api_key = true;
    let second = member(target, json!({}));
    let value = descriptor("public", target, &[first, second]);
    assert_eq!(value["context_window"], 500000);
    assert_eq!(value["supports_search_tool"], false);
    assert_eq!(value["use_responses_lite"], false);
}

#[test]
fn concrete_accounts_resolve_original_model_before_normalized_alias() {
    let public = "gemini-3.1-pro-preview-customtools";
    let canonical = "gemini-3.1-pro-preview";
    for platform in ["gemini", "antigravity"] {
        let mut account = member("unused", json!({"canonical":{"context_window":48000}}));
        account.platform = platform.into();
        account.mapping = [(canonical.into(), "canonical".into())].into();
        assert!(account.supports(public));
        assert_eq!(
            metadata_model(public, std::slice::from_ref(&account)),
            "canonical"
        );
        assert_eq!(
            descriptor(public, "canonical", std::slice::from_ref(&account))["context_window"],
            48000
        );
        account.mapping.insert(
            "gemini-3.1-pro-preview-*".into(),
            "original-wildcard".into(),
        );
        assert_eq!(account.resolve(public), Some("original-wildcard"));
        account.mapping.insert(public.into(), "original".into());
        assert_eq!(account.resolve(public), Some("original"));
    }
    let mut account = member("unused", json!({}));
    account.platform = "deepseek".into();
    account.mapping.clear();
    assert!(account.supports(" DEEPSEEK-flash[1m][1M] "));
    assert!(!account.supports("local-flash"));
    account
        .mapping
        .insert("local-flash".into(), "deepseek-flash".into());
    assert!(account.supports("local-flash"));
}

#[test]
fn astra63_alias_keeps_official_limits_and_only_advertises_routable_audio() {
    let target = "gpt-6.3-astra-2026-12-01";
    let mut account = member(
        target,
        json!({(target): {"context_window": 1, "input_modalities":["text"]}}),
    );
    let value = descriptor("public", target, std::slice::from_ref(&account));
    assert_eq!(value["slug"], "public");
    assert_eq!(value["default_reasoning_level"], "low");
    assert_eq!(value["context_window"], 272000);
    assert_eq!(value["input_modalities"], json!(["text", "image", "audio"]));
    assert_eq!(
        value["model_messages"]["instructions_template"],
        codex_instructions(target)
    );
    assert_ne!(
        codex_instructions(target),
        codex_instructions("gpt-6.2-astra")
    );
    account.openai_official = false;
    let value = descriptor("public", target, &[account]);
    assert_eq!(value["input_modalities"], json!(["text", "image"]));
}
