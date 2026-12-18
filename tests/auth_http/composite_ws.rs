#[tokio::test]
async fn archived_composite_rejects_the_ws_handshake_before_any_turn() {
    crate::archived_gateway::socket("composite", "/v1/responses").await;
}
