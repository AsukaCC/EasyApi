#[tokio::test]
async fn archived_realtime() {
    crate::archived_gateway::removed("GET", &["/v1/realtime", "/realtime"]).await;
}
