use axum::{
    Router,
    body::Body,
    extract::Request,
    http::{Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use std::path::{Path, PathBuf};
use tower_http::services::{ServeDir, ServeFile};

/// Serve SPA navigation only for HTML requests. Unknown API endpoints and missing
/// assets must remain errors even when the service also hosts the Vue frontend.
pub fn with_web(app: Router, root: PathBuf) -> Router {
    let assets = ServeDir::new(root.join("assets"));
    let logo = ServeFile::new(root.join("logo.svg"));
    app.nest_service("/assets", assets)
        .route_service("/logo.svg", logo)
        .fallback(move |req: Request| serve_navigation(root.clone(), req))
}

async fn serve_navigation(root: PathBuf, req: Request) -> Response {
    let path = req.uri().path();
    let segment = path.trim_start_matches('/').split('/').next().unwrap_or("");
    let reserved = matches!(
        segment,
        "api"
            | "v1"
            | "v1beta"
            | "backend-api"
            | "antigravity"
            | "mcp"
            | "health"
            | "models"
            | "responses"
            | "custom-voices"
            | "videos"
    ) || matches!(
        path,
        "/chat/completions"
            | "/embeddings"
            | "/messages/count_tokens"
            | "/alpha/search"
            | "/web_search"
            | "/x_search"
            | "/tts"
            | "/stt"
            | "/realtime"
    ) || path.starts_with("/setup/")
        || path.starts_with("/images/")
        || [
            "/contents/generations/tasks",
            "/v3/contents/generations/tasks",
        ]
        .iter()
        .any(|root| {
            path.strip_prefix(root)
                .is_some_and(|suffix| suffix.is_empty() || suffix.starts_with('/'))
        });
    let accepts_html = req
        .headers()
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|s| {
            s.split(',')
                .any(|v| v.trim().split(';').next() == Some("text/html"))
        });
    if reserved
        || !accepts_html
        || Path::new(path).extension().is_some()
        || !matches!(*req.method(), Method::GET | Method::HEAD)
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    match ServeFile::new(root.join("index.html")).try_call(req).await {
        Ok(response) => response.map(Body::new),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}
