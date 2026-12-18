use super::*;
use serde_json::json;

#[test]
fn latest_turn_keeps_parallel_tool_pairs_and_intervening_items() {
    let input = json!([{"role":"user","type":"message"},{"type":"function_call","call_id":"a"},{"type":"reasoning"},{"type":"function_call","call_id":"b"},{"type":"function_call_output","call_id":"b"},{"type":"function_call_output","call_id":"a"},{"type":"message","role":"user"}]);
    assert_eq!(latest(input.as_array().unwrap()), 1);
}

#[test]
fn late_replies_and_rejections_do_not_replace_newer_bindings() {
    let cache = Cache::default();
    let get = |account, key| cache.begin(account, key, "synthetic", Duration::from_secs(60));
    let first = get("account", "key");
    let mut late = get("account", "key");
    first.bind("resp_one");
    late.bind("resp_late");
    let current = get("account", "key");
    assert_eq!(current.previous.as_deref(), Some("resp_one"));
    current.bind("resp_two");
    late.reject(true);
    assert_eq!(get("account", "key").previous.as_deref(), Some("resp_two"));
    assert!(get("other", "key").previous.is_none());
    assert!(get("account", "other").previous.is_none());
}

#[test]
fn seed_prefers_explicit_then_metadata_then_cache_control() {
    let mut body = json!({"metadata":{"user_id":r#"{"device_id":"fixture","session_id":"session"}"#},"messages":[{"role":"user","content":[{"type":"text","text":"first","cache_control":{"type":"ephemeral"}},{"type":"text","text":"later","cache_control":{"type":"ephemeral"}}]}]});
    let mut headers = HeaderMap::new();
    headers.insert("session-id", "explicit".parse().unwrap());
    let cache = Cache::default();
    let get = |b: &Value, h: &HeaderMap, m: &str| {
        let id = Identity::read(&serde_json::to_vec(b).unwrap(), b.as_object().unwrap(), h)?;
        cache
            .session(&id, "account", m, "key", Duration::from_secs(60))
            .map(|(s, _)| s)
    };
    assert_eq!(get(&body, &headers, "gpt-4.1").as_deref(), Some("explicit"));
    headers.clear();
    assert_eq!(
        get(&body, &headers, "gpt-5.6-sol"),
        Some(format!(
            "anthropic-metadata-{}",
            hex::encode(&Sha256::digest(b"anthropic-metadata|fixture||session")[..8])
        ))
    );
    body.as_object_mut().unwrap().remove("metadata");
    assert_eq!(
        get(&body, &headers, "gpt-5.6-sol"),
        Some(format!(
            "anthropic-cache-{}",
            hex::encode(&Sha256::digest(b"anthropic-cache:user_anchor:first")[..16])
        ))
    );
    assert!(get(&body, &headers, "gpt-4.1").is_none());
}

#[test]
fn expired_or_disabled_binding_does_not_send_an_old_id() {
    let cache = Cache::default();
    let get = |ttl| cache.begin("account", "key", "fixture", ttl);
    let ttl = Duration::from_secs(60);
    let first = get(ttl);
    first.bind("resp_first");
    let mut next = get(ttl);
    next.reject(true);
    next.bind("resp_second");
    assert!(get(ttl).previous.is_none());
    let fresh = get(Duration::ZERO);
    fresh.bind("resp_third");
    assert_eq!(get(ttl).previous.as_deref(), Some("resp_third"));
    first.bind("resp_late");
    assert_eq!(get(ttl).previous.as_deref(), Some("resp_third"));
}

#[test]
fn rejection_only_matches_explicit_400_or_404_signals() {
    let unsupported =
        br#"{"error":{"message":"previous_response_id is only supported on Responses WebSocket"}}"#;
    assert_eq!(rejected(StatusCode::BAD_REQUEST, unsupported), Some(true));
    assert_eq!(
        rejected(
            StatusCode::NOT_FOUND,
            br#"{"error":{"code":"previous_response_not_found"}}"#
        ),
        Some(false)
    );
    assert_eq!(rejected(StatusCode::BAD_GATEWAY, unsupported), None);
    assert_eq!(rejected(StatusCode::BAD_REQUEST, b"invalid model"), None);
}

#[test]
fn ambiguous_error_keeps_the_receipt_pending() {
    for raw in [
        r#"{"usage":{"input_tokens":2},"error":{"code":"previous_response_not_found"}}"#,
        r#"{"response":{"output":[{"type":"message"}]},"error":"previous_response_not_found"}"#,
        r#"{"error":"previous_response_not_found""#,
        "data: partial",
    ] {
        assert!(activity(raw.as_bytes()), "{raw}");
    }
    assert!(!activity(
        br#"{"error":{"code":"previous_response_not_found"}}"#
    ));
    assert_eq!(
        rejected(
            StatusCode::BAD_REQUEST,
            br#"{"input":"previous_response_not_found","error":{"message":"invalid model"}}"#
        ),
        None
    );
}

#[test]
fn digest_preserves_the_raw_json_and_promotes_only_successful_prefixes() {
    let index = Arc::new(digest::Index::default());
    let ttl = Duration::from_secs(60);
    let resolve = |raw: &[u8], key: &str| {
        let chain = digest::Chain::parse(raw).unwrap();
        index.resolve("account", key, &chain, ttl)
    };
    let short = br#"{"system":"S","messages":[{"role":"user","content":[ {"text":"a"} ]}]}"#;
    let compact = br#"{"system":"S","messages":[{"role":"user","content":[{"text":"a"}]}]}"#;
    let long=br#"{"system":"S","messages":[{"role":"user","content":[ {"text":"a"} ]},{"role":"assistant","content":"b"}]}"#;
    let longer=br#"{"system":"S","messages":[{"role":"user","content":[ {"text":"a"} ]},{"role":"assistant","content":"b"},{"role":"user","content":"c"}]}"#;
    let first = resolve(short, "one");
    assert_eq!(first.seed, "anthropic-digest-194df6721550e6ba");
    assert_ne!(first.seed, resolve(compact, "one").seed);
    assert_ne!(first.seed, resolve(long, "one").seed);
    first.commit();
    let next = resolve(long, "one");
    assert_eq!(first.seed, next.seed);
    assert_ne!(next.seed, resolve(long, "two").seed);
    next.commit();
    assert_eq!(resolve(longer, "one").seed, first.seed);
    let expired = index.resolve(
        "account",
        "one",
        &digest::Chain::parse(longer).unwrap(),
        Duration::ZERO,
    );
    assert_ne!(expired.seed, first.seed);
}

#[test]
fn window_extends_transitively_for_paired_tools() {
    let mut history = vec![json!({"role":"user","content":"earlier"}); 20];
    history[1]["content"] = json!([{"type":"tool_use","id":"first"}]);
    history[4]["content"] = json!([{"type":"tool_result","tool_use_id":"first"}]);
    history[6]["content"] = json!([{"type":"tool_use","id":"second"}]);
    assert_eq!(replay::start(&history), 8);
    history[12]["content"] = json!([{"type":"tool_result","tool_use_id":"second"}]);
    // Move the first result into the slice opened by the second pair.
    history.swap(4, 7);
    assert_eq!(replay::start(&history), 1);
    assert_eq!(replay::start(&history[..12]), 0);
}

#[test]
fn todo_instruction_follows_developer_items_and_survives_replay_once() {
    let mut items = vec![
        json!({"role":"developer","type":"message","content":"original system"}),
        json!({"role":"user","type":"message","content":"hello"}),
    ];
    replay::guard(&mut items);
    assert_eq!(items.len(), 3);
    assert_eq!(items[0]["content"], "original system");
    assert!(
        items[1]["content"][0]["text"]
            .as_str()
            .unwrap()
            .starts_with("<sub2api-claude-code-todo-guard>")
    );
    replay::guard(&mut items);
    assert_eq!(items.len(), 3);
}

#[test]
fn only_accepted_sessions_consume_the_lru_budget() {
    let cache = Cache::default();
    cache.entries.lock().unwrap().values.set_capacity(2);
    let get = |seed| cache.begin("account", "caller", seed, Duration::from_secs(60));
    get("first").bind("resp_first");
    get("second").bind("resp_second");
    drop(get("failed"));
    assert_eq!(get("first").previous.as_deref(), Some("resp_first"));
    get("third").bind("resp_third");
    assert!(get("second").previous.is_none());
    assert_eq!(get("first").previous.as_deref(), Some("resp_first"));
}
