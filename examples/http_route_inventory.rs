// Used by scripts/check-http-scope.py. Inspect routing metadata in process on an empty store.
use anyhow::{Context, Result, ensure};
use axum::{
    body::{Body, to_bytes},
    extract::MatchedPath,
    http::{Request, StatusCode, header::ALLOW},
};
use std::{collections::BTreeMap, io};
use tower::ServiceExt;

#[tokio::main]
async fn main() -> Result<()> {
    let routes: Vec<String> = serde_json::from_reader(io::stdin().lock())?;
    let temp = tempfile::tempdir()?;
    let store = easyapi::Store::open(&temp.path().join("inventory.sqlite")).await?;
    let default_router = easyapi::router(store.clone());
    let loopback = Some("http://127.0.0.1:9");
    let enabled = easyapi::router_with_transports(
        store,
        chrono_tz::Asia::Shanghai,
        loopback,
        "0.000001",
        true,
        easyapi::OpenAiWsConfig::new(true, 1, loopback)?.with_paid_text(true),
    )?;
    let mut modes = BTreeMap::new();
    for (mode, app) in [("default", default_router), ("opt_in", enabled)] {
        let router = app.method_not_allowed_fallback(|path: MatchedPath| async move {
            (StatusCode::METHOD_NOT_ALLOWED, path.as_str().to_owned())
        });
        let mut matched = BTreeMap::new();
        for path in &routes {
            let response = router
                .clone()
                .oneshot(
                    Request::builder()
                        .method("ROUTE-INVENTORY")
                        .uri(path.as_str())
                        .body(Body::empty())?,
                )
                .await?;
            if response.status() == StatusCode::NOT_FOUND {
                continue;
            }
            ensure!(
                response.status() == StatusCode::METHOD_NOT_ALLOWED,
                "unexpected response for {path}"
            );
            let methods = response
                .headers()
                .get(ALLOW)
                .context("missing Allow header")?
                .to_str()?
                .split(',')
                .map(|s| s.trim().to_owned())
                .collect::<Vec<_>>();
            let template = String::from_utf8(to_bytes(response.into_body(), 4096).await?.to_vec())?;
            matched.insert(path, (template, methods));
        }
        modes.insert(mode, matched);
    }
    // Access logs share stdout. Give inventory callers a separate result file.
    if let Some(output) = std::env::args_os().nth(1) {
        std::fs::write(output, serde_json::to_vec(&modes)?)?;
    } else {
        serde_json::to_writer(io::stdout().lock(), &modes)?;
    }
    Ok(())
}
