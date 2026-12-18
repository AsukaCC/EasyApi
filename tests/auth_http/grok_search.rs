use serde_json::json;

#[tokio::test]
async fn archived_x_search() {
    crate::archived_gateway::removed("POST", &["/x_search", "/v1/x_search"]).await;
}

#[tokio::test]
async fn archived_web_search() {
    crate::archived_gateway::denied("grok", "/v1/web_search", json!({"query": "test"})).await;
}
