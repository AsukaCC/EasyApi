use crate::{
    Store,
    auth::{Subject, scoped::AdminReader},
};
use axum::{
    Json, Router,
    body::Body,
    extract::{Path, Request, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::json;
use std::path::{Component, Path as FsPath, PathBuf};
use tokio::{fs, io::AsyncReadExt};
use tower_http::services::ServeFile;

const MAX_MARKDOWN: u64 = 1 << 20;

pub(crate) fn router(store: Store) -> Router {
    let _ = std::fs::create_dir_all(store.8.pricing.pages_dir());
    Router::new()
        .route("/api/v1/pages", get(list))
        .route("/api/v1/pages/{slug}", get(content))
        .route("/api/v1/pages/{slug}/images/{*filename}", get(image))
        .with_state(store)
}

fn valid_slug(slug: &str) -> bool {
    slug.len() <= 64
        && slug
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && slug
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

async fn list(_: AdminReader, State(store): State<Store>) -> Json<serde_json::Value> {
    let mut names = Vec::new();
    if let Ok(mut files) = fs::read_dir(store.8.pricing.pages_dir()).await {
        while let Ok(Some(entry)) = files.next_entry().await {
            if entry.file_type().await.is_ok_and(|kind| !kind.is_dir())
                && let Some(name) = entry.file_name().to_str().filter(|s| s.ends_with(".md"))
            {
                names.push(name.to_owned());
            }
        }
    }
    names.sort_unstable();
    for name in &mut names {
        name.truncate(name.len() - ".md".len());
    }
    Json(json!({"code":0,"message":"success","data":names}))
}

fn page_error(status: StatusCode, error: &str) -> Response {
    (status, Json(json!({"error":error}))).into_response()
}

async fn content(who: Subject, State(store): State<Store>, Path(slug): Path<String>) -> Response {
    if !valid_slug(&slug) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"code":400,"message":"Invalid page slug"})),
        )
            .into_response();
    }
    let missing = || page_error(StatusCode::NOT_FOUND, "page not found");
    if !store
        .page_visible(&slug, who.role == "admin")
        .await
        .unwrap_or(false)
    {
        return missing();
    }
    let dir = store.8.pricing.pages_dir();
    let Ok(root) = fs::canonicalize(dir).await else {
        return missing();
    };
    let Ok(path) = fs::canonicalize(root.join(format!("{slug}.md"))).await else {
        return missing();
    };
    if !path.starts_with(&root) {
        return missing();
    }
    let Ok(meta) = fs::metadata(&path).await else {
        return missing();
    };
    if !meta.is_file() {
        return missing();
    }
    let too_large = || page_error(StatusCode::PAYLOAD_TOO_LARGE, "page too large");
    if meta.len() > MAX_MARKDOWN {
        return too_large();
    }
    let read_error = || page_error(StatusCode::INTERNAL_SERVER_ERROR, "failed to read page");
    let Ok(file) = fs::File::open(path).await else {
        return read_error();
    };
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    if file
        .take(MAX_MARKDOWN + 1)
        .read_to_end(&mut bytes)
        .await
        .is_err()
    {
        return read_error();
    }
    if bytes.len() as u64 > MAX_MARKDOWN {
        return too_large();
    }
    (
        [(header::CONTENT_TYPE, "text/markdown; charset=utf-8")],
        bytes,
    )
        .into_response()
}

async fn image_path(dir: PathBuf, slug: &str, name: &str) -> Option<PathBuf> {
    // Axum has decoded the route parameter. The upstream image handler also unescapes the filename.
    for (i, byte) in name.as_bytes().iter().enumerate() {
        if *byte == b'%'
            && !name
                .as_bytes()
                .get(i + 1..i + 3)
                .is_some_and(|part| part.iter().all(u8::is_ascii_hexdigit))
        {
            return None;
        }
    }
    let name = percent_encoding::percent_decode_str(name)
        .decode_utf8()
        .ok()?;
    if name.is_empty() || name.contains(['\\', '\0']) {
        return None;
    }
    let rel = FsPath::new(name.as_ref());
    if !rel
        .components()
        .all(|part| matches!(part, Component::CurDir | Component::Normal(_)))
    {
        return None;
    }
    let root = fs::canonicalize(dir).await.ok()?;
    let images = fs::canonicalize(root.join(slug)).await.ok()?;
    if images == root || !images.starts_with(&root) {
        return None;
    }
    let path = fs::canonicalize(images.join(rel)).await.ok()?;
    if path.starts_with(images) && fs::metadata(&path).await.ok()?.is_file() {
        Some(path)
    } else {
        None
    }
}

async fn image(
    State(store): State<Store>,
    Path((slug, name)): Path<(String, String)>,
    request: Request,
) -> Response {
    let missing = || StatusCode::NOT_FOUND.into_response();
    if !valid_slug(&slug) || !store.page_visible(&slug, false).await.unwrap_or(false) {
        return missing();
    }
    let dir = store.8.pricing.pages_dir();
    let Some(path) = image_path(dir, &slug, &name).await else {
        return missing();
    };
    match ServeFile::new(path).try_call(request).await {
        Ok(res) => res.map(Body::new),
        Err(_) => missing(),
    }
}
