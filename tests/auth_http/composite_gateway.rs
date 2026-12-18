use super::*;
#[tokio::test]
async fn archived_composite_blocks_both_messages_and_count() {
    for path in ["/v1/messages", "/v1/messages/count_tokens"] {
        archived_gateway::denied(
            "composite",
            path,
            json!({"model":"alias","messages":[{"role":"user","content":"test"}],"max_tokens":3}),
        )
        .await;
    }
}
