use super::{Error, Filter, ok};
use crate::user_directory::snapshot::Snapshots;
use axum::{
    body::Bytes,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::time::Instant;

pub(super) fn key(f: &Filter, mode: Option<&str>) -> [u8; 32] {
    let fields = json!([
        f.start.timestamp(),
        f.end.timestamp(),
        f.platform,
        f.group,
        mode,
        f.bucket().0
    ]);
    Sha256::digest(fields.to_string().as_bytes()).into()
}

pub(super) fn save(cache: &Snapshots, key: [u8; 32], value: Value) -> Result<Response, Error> {
    let bytes = Bytes::from(serde_json::to_vec(&value).map_err(|_| Error::Unavailable)?);
    cache.insert(key, bytes.clone(), Instant::now());
    respond(&bytes, Some(value), None)
}
pub(super) fn hit(
    cache: &Snapshots,
    key: [u8; 32],
    headers: &HeaderMap,
) -> Result<Option<Response>, Error> {
    cache
        .get(key, Instant::now())
        .map(|bytes| respond(&bytes, None, Some(headers)))
        .transpose()
}

fn respond(
    bytes: &Bytes,
    value: Option<Value>,
    headers: Option<&HeaderMap>,
) -> Result<Response, Error> {
    let tag = format!("\"{:x}\"", Sha256::digest(bytes));
    let matched = headers
        .and_then(|h| h.get(header::IF_NONE_MATCH))
        .and_then(|s| s.to_str().ok())
        .is_some_and(|tokens| {
            tokens
                .split(',')
                .map(str::trim)
                .any(|v| v == "*" || v.strip_prefix("W/").unwrap_or(v) == tag)
        });
    let mut response = if matched {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        let value = match value {
            Some(v) => v,
            None => serde_json::from_slice(bytes).map_err(|_| Error::Unavailable)?,
        };
        let mut response = ok(value).into_response();
        response.headers_mut().insert(
            "x-snapshot-cache",
            if headers.is_some() { "hit" } else { "miss" }
                .parse()
                .unwrap(),
        );
        response
    };
    response
        .headers_mut()
        .insert(header::ETAG, tag.parse().map_err(|_| Error::Unavailable)?);
    response
        .headers_mut()
        .insert(header::VARY, "If-None-Match".parse().unwrap());
    Ok(response)
}
