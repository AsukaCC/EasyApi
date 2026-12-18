use super::*;

#[test]
fn rejects_composite_defaults_and_preserves_custom_aliases() {
    let available = vec!["company-*".into()];
    let selected = [
        "company-sonnet",
        "claude-sonnet-4-6",
        "unknown",
        "company-sonnet",
    ]
    .map(String::from);
    assert!(defaults("composite").is_empty());
    assert_eq!(defaults(""), defaults("openai"));
    assert!(defaults("deepseek").is_empty());
    assert_eq!(select("openai", available, &selected), ["company-sonnet"]);
}

#[test]
fn custom_and_ordinary_openai_lists_keep_their_distinct_shapes() {
    let plain = item("openai", false, "gpt-5.6-sol");
    assert_eq!(plain["display_name"], "gpt-5.6-sol");
    assert_eq!(plain["created_at"], "2024-01-01T00:00:00Z");
    let selected = item("openai", true, "gpt-5.6-sol");
    assert_eq!(selected["created"], 1780876800);
    assert_eq!(selected["owned_by"], "openai");
}

#[test]
fn client_version_uses_first_decoded_query_value() {
    assert!(codex_request("/models", "client_version=%20"));
    assert!(!codex_request(
        "/v1/models",
        "client_version=&client_version=1"
    ));
    assert!(codex_request("/backend-api/codex/models", ""));
}

#[test]
fn manifest_validators_support_weak_lists_and_wildcard() {
    let tag = "\"abc\"";
    assert!(matches_validator(" \"old\", w/ \"abc\" ", tag));
    assert!(matches_validator("*", tag));
    assert!(!matches_validator("\"ab\"", tag));
}
