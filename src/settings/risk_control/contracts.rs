use super::config::Config;
use serde_json::json;

#[test]
fn profiles_keep_separate_keys_and_never_return_cleartext() {
    let mut c = Config::default();
    c.update(json!({"api_keys":[" artificial-demo-key "], "engine_configs":{"typesafe":{"api_key":"artificial-demo-key"}}})).unwrap_or_else(|_| panic!("valid profiles"));
    let view = c.view(&Default::default());
    assert!(!view.to_string().contains("artificial-demo-key"));
    let hash = &view["api_key_statuses"][0]["key_hash"];
    assert_ne!(
        *hash,
        view["engine_configs"]["typesafe"]["api_key_statuses"][0]["key_hash"]
    );
    c.update(json!({"delete_api_key_hashes":[hash]}))
        .unwrap_or_else(|_| panic!("valid deletion"));
    assert_eq!(c.view(&Default::default())["api_key_count"], 0);
    assert_eq!(
        c.view(&Default::default())["engine_configs"]["typesafe"]["api_key_count"],
        1
    );
}

#[test]
fn partial_changes_normalize_lists_and_preserve_proxy_until_cleared() {
    let mut c = Config::default();
    for patch in [
        json!({"proxy_id":" example ", "mode":"observe"}),
        json!({"blocked_keywords":[" Example ","example"], "worker_count":999}),
    ] {
        assert!(c.update(patch).is_ok());
    }
    let view = c.view(&Default::default());
    assert_eq!(view["blocked_keywords"], json!(["Example"]));
    assert_eq!(view["mode"], "observe");
    assert_eq!(view["worker_count"], 32);
    assert_eq!(view["proxy_id"], "example");
    assert!(c.update(json!({"proxy_id":null})).is_ok());
    assert!(c.view(&Default::default())["proxy_id"].is_null());
    assert!(
        c.update(json!({"model_filter":{"type":"include","models":[]}}))
            .is_err()
    );
}

#[test]
fn image_keyword_precheck_precedes_sampling_and_respects_group_and_model() {
    let mut c = Config::default();
    assert!(c.update(json!({"enabled":true,"sample_rate":0,"all_groups":false,"group_ids":["one"],
        "model_filter":{"type":"include","models":["Image"]},"blocked_keywords":["Red Flag","Flag"]})).is_ok());
    assert_eq!(
        c.keyword_hit(super::config::normalized_text("A RED\nFLAG"))
            .unwrap()
            .keyword,
        "Red Flag"
    );
    assert!(!c.keyword_in_scope(None, "image"));
    assert!(!c.keyword_in_scope(Some("one"), "other"));
    assert!(
        c.update(json!({"keyword_blocking_mode":"api_only"}))
            .is_ok()
    );
    assert!(!c.keyword_in_scope(Some("one"), "image"));
}

#[test]
fn text_protocols_select_only_their_last_eligible_turn() {
    use super::Body;
    let doc = json!({"messages":[{"role":"user","content":"history"},{"role":"User ","content":[{"text":"one\n two"},{"text":"ignore <system-reminder>"},{"text":"three"}]},{"role":"system","content":"metadata"}]});
    let map = doc.as_object().unwrap();
    assert_eq!(Body::Messages(map).keyword_text(), "one two three");
    assert!(Body::Chat(map).classifier().0.is_empty());
    for content in [
        json!("one  two"),
        json!([{"role":"assistant","content":"history"}, "one  two"]),
        json!({"type":"input_text","text":"one two"}),
        json!([{"role":"assistant","content":"old"},{"role":"user","content":"one two"}]),
    ] {
        let doc = json!({"input":content,"instructions":"ignored"});
        assert_eq!(
            Body::Responses(doc.as_object().unwrap()).classifier().0,
            "one two"
        );
    }
    let doc =
        json!({"input":[{"role":"user","content":"old"},{"role":"assistant","content":"reply"}]});
    assert!(
        Body::Responses(doc.as_object().unwrap())
            .keyword_text()
            .is_empty()
    );
}

#[test]
fn messages_classification_caps_unicode_and_hashes_unique_images_in_order() {
    use super::Body;
    use sha2::{Digest, Sha256};
    let long = "文".repeat(12000);
    let doc = json!({"messages":[{"role":"user","content":[{"text":long},{"text":"keyword beyond cap"},{"type":"input_image","image_url":"https://example.test/a"},{"type":"image","source":{"media_type":"image/png","data":"YmJi"}},{"type":"image_url","image_url":{"url":"https://example.test/a"}}]}]});
    let body = Body::Messages(doc.as_object().unwrap());
    assert!(body.keyword_text().ends_with(" keyword beyond cap"));
    let (text, hash, media) = body.classifier();
    assert_eq!(text, long);
    let urls = ["https://example.test/a", "data:image/png;base64,YmJi"];
    let mut expected = format!("text:{long}");
    for url in urls {
        expected.push_str(&format!("\nimage:{:x}", Sha256::digest(url)));
    }
    assert_eq!(hex::encode(hash), hex::encode(Sha256::digest(expected)));
    assert!(urls.contains(&media.unwrap().url().as_ref()));
}

#[test]
fn gemini_parts_in_fallback_protocols_hash_a_single_copy_of_each_image() {
    use super::Body;
    use sha2::{Digest, Sha256};
    let doc = json!({"contents":[{"role":"user","parts":[{"text":"old"}]},
        {"parts":[{"text":"now","inlineData":{"mimeType":"image/png","data":"YQ=="}},
        {"file_data":{"file_uri":"data:image/png;base64,YQ=="}},
        {"fileData":{"fileUri":"https://example.test/image"}}]}]});
    let map = doc.as_object().unwrap();
    let urls = ["data:image/png;base64,YQ==", "https://example.test/image"];
    let mut expected = String::from("text:now");
    for url in urls {
        expected.push_str(&format!("\nimage:{:x}", Sha256::digest(url)));
    }
    for body in [
        Body::Gemini(map),
        Body::AlphaSearch(map),
        Body::Embeddings(map),
    ] {
        let (text, hash, image) = body.classifier();
        assert_eq!(text, "now");
        assert_eq!(hash, <[u8; 32]>::from(Sha256::digest(expected.as_bytes())));
        assert!(urls.contains(&image.unwrap().url().as_ref()));
    }
}
