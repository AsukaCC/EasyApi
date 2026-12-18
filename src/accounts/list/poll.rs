use super::{Error, Filters, Result};
use axum::{
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub(super) fn response(filters: &Filters, data: Value, headers: &HeaderMap) -> Result<Response> {
    let lite = matches!(
        filters.lite.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    );
    let sort_by = if filters.sort_by.is_empty() {
        "name"
    } else {
        &filters.sort_by
    };
    let sort_order = if filters.sort_order.is_empty() {
        "asc"
    } else {
        &filters.sort_order
    };
    let mut hash = Sha256::new();
    serde_json::to_writer(
        &mut hash,
        &(
            &filters.platform,
            &filters.kind,
            &filters.status,
            &filters.search,
            &filters.group,
            &filters.privacy_mode,
            filters.expiry_status.trim(),
            &filters.subscription_tier,
            sort_by,
            sort_order,
            lite,
            &data,
        ),
    )
    .map_err(|_| Error::Storage)?;
    let tag = format!("\"{:x}\"", hash.finalize());
    let matched = headers
        .get_all(header::IF_NONE_MATCH)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .map(str::trim)
        .any(|v| v == "*" || v.strip_prefix("W/").unwrap_or(v) == tag);
    let mut response = if matched {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        crate::proxies::success(data)
    };
    response
        .headers_mut()
        .insert(header::ETAG, tag.parse().map_err(|_| Error::Storage)?);
    response
        .headers_mut()
        .append(header::VARY, HeaderValue::from_static("If-None-Match"));
    Ok(response)
}
