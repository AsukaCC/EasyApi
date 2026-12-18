use super::*;
use serde_json::json;

#[test]
fn pinned_merge_preserves_first_envelope_and_filters_after_deduplication() {
    let manifests = vec![
        json!({"origin":"one","models":[{"slug":"shared","x":1},{"slug":"hidden"},0]}),
        json!({"origin":"two","models":[{"slug":"shared","x":2},0,{"slug":"codex-auto-a","visibility":"hide"},{"slug":"two"}]}),
    ];
    let forwarding = [("hidden".into(), "internal".into())].into();
    let mut result = merge(manifests);
    filter(&mut result, &[], &forwarding);
    assert_eq!(
        result,
        json!({"origin":"one","models":[{"slug":"shared","x":1},0,{"slug":"two"}]})
    );
    let mut filtered =
        json!({"models":[{"slug":"codex-auto-a","visibility":"hide"}, {}, {"slug":"a"}]});
    filter(&mut filtered, &["codex-auto-a".into()], &forwarding);
    assert_eq!(
        filtered,
        json!({"models":[{"slug":"codex-auto-a","visibility":"list"}]})
    );
}

#[test]
fn shared_cache_ages_from_last_success_and_evicts_oldest() {
    use super::cache::{Entries, Representation};
    use std::{
        sync::Arc,
        time::{Duration, Instant},
    };
    let mut entries = Entries::default();
    let at = Instant::now();
    let doc = Arc::new(Representation {
        body: b"{\"models\":[]}".to_vec(),
        etag: None,
    });
    for key in 0..64 {
        entries.put(
            [key; 32],
            doc.clone(),
            at + Duration::from_millis(key as u64),
        );
    }
    entries.put([64; 32], doc.clone(), at + Duration::from_millis(65));
    assert!(entries.get(&[0; 32], at + Duration::from_secs(1)).is_none());
    assert!(
        entries
            .get(&[1; 32], at + Duration::from_secs(5))
            .unwrap()
            .1
    );
    assert!(
        !entries
            .get(&[1; 32], at + Duration::from_secs(31))
            .unwrap()
            .1
    );
    assert!(
        entries
            .get(&[1; 32], at + Duration::from_secs(301))
            .is_none()
    );
}

#[test]
fn retired_ids_are_removed_from_both_remote_arrays() {
    let mut doc = json!({
        "models":[{"slug":"keep"},null,{"slug":"gpt-5.4"}],
        "data":[{"id":"gpt-5.5"}, {"slug":"ok","extension":true}]
    });
    drop_retired(&mut doc);
    assert_eq!(
        doc,
        json!({"models":[{"slug":"keep"},null],"data":[{"slug":"ok","extension":true}]})
    );
}

#[test]
fn native_oauth_catalog_preserves_response_bytes_until_group_filter_changes_it() {
    let raw = br#"{ "extension": 9, "models": [ { "slug":"public", "opaque":true }, {"slug":"other"} ] }"#;
    let original = Fetched::oauth(raw.to_vec())
        .unwrap()
        .bytes(&[], &BTreeMap::new())
        .unwrap();
    assert_eq!(original, raw);
    let changed = Fetched::oauth(raw.to_vec())
        .unwrap()
        .bytes(&["public".into()], &BTreeMap::new())
        .unwrap();
    let doc: Value = serde_json::from_slice(&changed).unwrap();
    assert_eq!(
        doc,
        json!({"extension":9,"models":[{"slug":"public","opaque":true}]})
    );
    let retired =
        Fetched::oauth(br#"{"models":[{"slug":"gpt-5.4"}],"data":[{"id":"gpt-5.5"}]}"#.to_vec())
            .unwrap()
            .bytes(&[], &BTreeMap::new())
            .unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&retired).unwrap(),
        json!({"models":[],"data":[]})
    );
    assert!(Fetched::oauth(br#"{"data":[{"id":"custom"}]}"#.to_vec()).is_err());
}
