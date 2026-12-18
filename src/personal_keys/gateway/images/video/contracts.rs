use super::content::*;
use serde_json::json;

#[test]
fn relay_path_is_matched_by_decoded_task_and_rebuilt_locally() {
    let id = "job/a b";
    let relay = "https://relay.invalid/prefix/v1/videos/job%2Fa%20b/content?unused=1";
    let mut doc = json!({"video":{"url":relay}, "nested":[relay, "/v1/videos/other/content"]});
    assert!(signed_url(&doc, id).ok().unwrap().is_none());
    rewrite(&mut doc, id, "/videos/job%2Fa%20b/content");
    assert_eq!(doc["video"]["url"], "/videos/job%2Fa%20b/content");
    assert_eq!(doc["nested"][0], doc["video"]["url"]);
    assert_eq!(doc["nested"][1], "/v1/videos/other/content");
}

#[test]
fn only_official_signed_origin_or_bound_relay_can_supply_bytes() {
    for url in [
        "http://vidgen.x.ai/f",
        "https://vidgen.x.ai:444/f",
        "https://vidgen.x.ai.invalid/f",
        "https://user@vidgen.x.ai/f",
        "https://@vidgen.x.ai/f",
        "/videos/another/content",
        "https://untrusted.invalid/f",
    ] {
        assert!(signed_url(&json!({"video":{"url":url}}), "task").is_err());
    }
    let doc = json!({"video":{"url":"https://vidgen.x.ai:443/f?sig=fixture"}});
    assert_eq!(
        signed_url(&doc, "task").ok().flatten().unwrap().query(),
        Some("sig=fixture")
    );
}

#[test]
fn only_done_with_downloadable_video_is_a_completion_observation() {
    for doc in [
        json!({"status":"pending","video":{"url":"x"}}),
        json!({"status":"done","video":{"url":" "}}),
    ] {
        assert!(!billable(&doc));
    }
    assert!(billable(&json!({"status":" DONE ","video":{"url":"x"}})));
}
