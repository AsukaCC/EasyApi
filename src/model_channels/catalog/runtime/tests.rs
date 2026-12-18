use super::{Config, Runtime};
use std::fs;

#[test]
fn cache_fallback_and_sparse_overrides_survive_rejected_reload() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("model_pricing.json");
    let fallback = dir.path().join("fallback.json");
    let patch = dir.path().join("patch.json");
    fs::write(cache, r#"{"shared":{"litellm_provider":"openai","input_cost_per_token":1,"output_cost_per_token":2},"deepseek-chat":{"litellm_provider":"deepseek","input_cost_per_token":1}}"#).unwrap();
    fs::write(&fallback, r#"{"shared":{"input_cost_per_token":99},"custom":{"litellm_provider":"openai","input_cost_per_token":3,"output_cost_per_token":4}}"#).unwrap();
    fs::write(&patch,r#"{"shared":{"input_cost_per_token":5,"output_cost_per_token":null},"custom":{"output_cost_per_token":6},"added":{"litellm_provider":"openai","input_cost_per_token":0},"deepseek-chat":{"input_cost_per_token":0}}"#).unwrap();
    let config = Config {
        data_dir: dir.path().into(),
        fallback_file: fallback,
        override_file: patch.clone(),
        ..Config::default()
    };
    let runtime = Runtime::default();
    runtime.load_local(&config).unwrap();
    let first = runtime.snapshot();
    assert_eq!(first.models("openai"), ["added", "custom", "shared"]);
    assert_eq!(first.default_prices("shared").unwrap()["input_price"], 5);
    assert_eq!(first.default_prices("shared").unwrap()["output_price"], 0);
    assert_eq!(first.default_prices("custom").unwrap()["input_price"], 3);
    assert_eq!(first.default_prices("custom").unwrap()["output_price"], 6);
    assert_eq!(
        first.default_prices("deepseek-chat").unwrap()["input_price"],
        0
    );
    fs::write(&patch, "{").unwrap();
    assert!(runtime.load_local(&config).is_err());
    assert!(std::sync::Arc::ptr_eq(&first, &runtime.snapshot()));
    fs::remove_file(patch).unwrap();
    runtime.load_local(&config).unwrap();
    let latest = runtime.snapshot();
    assert_eq!(latest.models("openai"), ["custom", "shared"]);
    assert_eq!(latest.default_prices("shared").unwrap()["input_price"], 1);
    assert_eq!(first.default_prices("shared").unwrap()["input_price"], 5);
}

#[tokio::test]
async fn mirror_uses_body_hash_and_preserves_cache_on_failed_download() {
    use crate::Store;
    use axum::{Router, routing::get};
    use sha2::{Digest, Sha256};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let body = r#"{"mirror":{"litellm_provider":"openai","input_cost_per_token":3}}"#;
    let digest = hex::encode(Sha256::digest(body));
    let hits = Arc::new(AtomicUsize::new(0));
    let count = hits.clone();
    let hash_text = format!("{digest}  model_pricing.json\n");
    let app = Router::new()
        .route(
            "/catalog",
            get(move || {
                count.fetch_add(1, Ordering::SeqCst);
                async move { body }
            }),
        )
        .route("/hash", get(move || async move { hash_text }))
        .route("/invalid", get(|| async { "{" }));
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", socket.local_addr().unwrap());
    let server = tokio::spawn(async move {
        axum::serve(socket, app).await.unwrap();
    });
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("easyapi.sqlite"))
        .await
        .unwrap();
    let deployment = Arc::get_mut(&mut store.8).unwrap();
    deployment.url_allowlist = serde_yaml_ng::from_str(
        "pricing_hosts: ['127.0.0.1']\nallow_insecure_http: true\nallow_private_hosts: true",
    )
    .unwrap();
    deployment.pricing = Config {
        remote_url: format!("{origin}/catalog"),
        hash_url: format!("{origin}/hash"),
        data_dir: dir.path().into(),
        fallback_file: Default::default(),
        ..Config::default()
    };
    store.initialize_model_prices().await;
    assert_eq!(
        store.8.price_catalog.snapshot().models("openai"),
        ["mirror"]
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("model_pricing.sha256"))
            .unwrap()
            .trim(),
        digest
    );
    store.sync_price_mirror(false).await.unwrap();
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    let good = store.8.price_catalog.snapshot();
    Arc::get_mut(&mut store.8).unwrap().pricing.remote_url = format!("{origin}/invalid");
    assert!(store.sync_price_mirror(true).await.is_err());
    assert!(Arc::ptr_eq(&good, &store.8.price_catalog.snapshot()));
    assert_eq!(
        fs::read_to_string(dir.path().join("model_pricing.json")).unwrap(),
        body
    );
    server.abort();
}

#[test]
fn unfamiliar_catalog_rows_follow_the_family_and_image_only_rules() {
    use super::super::{Catalog, Document};
    let rows: Document = serde_json::from_str(
        r#"{
        "vendor.claude-opus-4-7-20260101":{"input_cost_per_token":9,"litellm_provider":"anthropic"},
        "image-only":{"output_cost_per_image":1,"litellm_provider":"openai"},
        "invalid":{"input_cost_per_token":"5","litellm_provider":"openai"},
        "sample_spec":{"input_cost_per_token":1}
    }"#,
    )
    .unwrap();
    let catalog = Catalog::build(&rows, &Document::new(), &Document::new()).unwrap();
    assert_eq!(catalog.models("openai"), ["image-only"]);
    assert!(catalog.default_prices("image-only").is_none());
    assert_eq!(
        catalog.default_prices("team-opus-4.8-alias").unwrap()["input_price"],
        9
    );
}
