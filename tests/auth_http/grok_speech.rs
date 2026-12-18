#[tokio::test]
async fn archived_tts() {
    crate::archived_gateway::removed("POST", &["/tts", "/v1/tts"]).await;
}

#[tokio::test]
async fn archived_stt() {
    crate::archived_gateway::removed("POST", &["/stt", "/v1/stt"]).await;
}
