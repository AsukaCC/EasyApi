#[tokio::test]
async fn archived_grok_ws() {
    crate::archived_gateway::socket("grok", "/v1/responses").await;
}

#[tokio::test]
async fn archived_grok_ws_alias() {
    crate::archived_gateway::socket("grok", "/responses").await;
}
