#[tokio::test]
async fn archived_video_generation() {
    crate::archived_gateway::removed(
        "POST",
        &[
            "/videos",
            "/v1/videos",
            "/videos/generations",
            "/v1/videos/generations",
        ],
    )
    .await;
}

#[tokio::test]
async fn archived_video_edits() {
    crate::archived_gateway::removed(
        "POST",
        &[
            "/v1/videos/edits",
            "/videos/edits",
            "/videos/extensions",
            "/v1/videos/extensions",
        ],
    )
    .await;
}

#[tokio::test]
async fn archived_video_job_content() {
    crate::archived_gateway::removed(
        "GET",
        &[
            "/v1/videos/job",
            "/videos/job",
            "/v1/videos/job/content",
            "/videos/job/content",
        ],
    )
    .await;
}
