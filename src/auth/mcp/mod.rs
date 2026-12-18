mod client;
mod consent;
mod token;
pub(crate) mod transport;

use super::rate;
use crate::Store;
use axum::{
    Json, Router,
    body::{Body, to_bytes},
    extract::Request,
    http::{HeaderMap, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub(crate) fn router(store: Store) -> Router {
    let limited =
        middleware::from_fn_with_state((store.clone(), rate::Limiter::default()), rate::check);
    Router::new()
        .route("/api/v1/mcp/oauth/register", post(client::register))
        .route("/api/v1/mcp/oauth/token", post(token::exchange))
        .route("/api/v1/mcp/oauth/revoke", post(token::revoke))
        .route_layer(limited)
        .route_layer(middleware::from_fn(public_response))
        .route(
            "/api/v1/user/mcp/authorize",
            get(consent::preview).post(consent::decide),
        )
        .layer(middleware::map_response(|mut r: Response| async move {
            r.headers_mut()
                .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
            r.headers_mut()
                .insert(header::PRAGMA, "no-cache".parse().unwrap());
            r
        }))
        .with_state(store)
}

async fn public_response(req: Request, next: Next) -> Response {
    let mut res = if req.method() == axum::http::Method::OPTIONS {
        if req
            .headers()
            .get(header::ACCESS_CONTROL_REQUEST_METHOD)
            .is_some_and(|m| !m.is_empty() && m != "POST")
        {
            return StatusCode::FORBIDDEN.into_response();
        }
        StatusCode::NO_CONTENT.into_response()
    } else if req.method() == axum::http::Method::POST {
        next.run(req).await
    } else {
        return next.run(req).await;
    };
    for (name, value) in [
        (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
        (header::ACCESS_CONTROL_ALLOW_METHODS, "POST, OPTIONS"),
        (header::ACCESS_CONTROL_ALLOW_HEADERS, "Content-Type"),
        (header::ACCESS_CONTROL_EXPOSE_HEADERS, "WWW-Authenticate"),
        (header::ACCESS_CONTROL_MAX_AGE, "86400"),
    ] {
        res.headers_mut().insert(name, value.parse().unwrap());
    }
    res
}

struct Failure(StatusCode, &'static str, &'static str);
impl Failure {
    fn bad(code: &'static str, message: &'static str) -> Self {
        Self(StatusCode::BAD_REQUEST, code, message)
    }
    fn internal() -> Self {
        Self(
            StatusCode::INTERNAL_SERVER_ERROR,
            "server_error",
            "OAuth request could not be completed",
        )
    }
    fn disabled() -> Self {
        Self(
            StatusCode::SERVICE_UNAVAILABLE,
            "server_error",
            crate::mcp_config::DISABLED,
        )
    }
    fn panel(self) -> Response {
        (
            self.0,
            Json(json!({"code":self.0.as_u16(),"message":self.2})),
        )
            .into_response()
    }
}
impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        (
            self.0,
            Json(json!({"error":self.1,"error_description":self.2})),
        )
            .into_response()
    }
}
impl From<sqlx::Error> for Failure {
    fn from(_: sqlx::Error) -> Self {
        Self::internal()
    }
}

fn media_type(h: &HeaderMap, expected: &str) -> bool {
    h.get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .is_some_and(|v| v.trim().eq_ignore_ascii_case(expected))
}
async fn read_json<T: serde::de::DeserializeOwned>(
    h: &HeaderMap,
    body: Body,
    limit: usize,
) -> Option<T> {
    if !media_type(h, "application/json") {
        return None;
    }
    serde_json::from_slice(&to_bytes(body, limit).await.ok()?).ok()
}
type Params = BTreeMap<String, String>;
fn params(raw: &[u8]) -> Result<Params, Failure> {
    let mut p = Params::new();
    for (key, value) in form_urlencoded::parse(raw) {
        if p.insert(key.into_owned(), value.into_owned()).is_some() {
            return Err(Failure::bad(
                "invalid_request",
                "Repeated OAuth parameters are not supported",
            ));
        }
    }
    Ok(p)
}
fn get_param<'a>(params: &'a Params, key: &str) -> &'a str {
    params.get(key).map_or("", String::as_str)
}
fn now_us() -> i64 {
    chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros()
}
fn random<const N: usize>() -> Result<String, Failure> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| Failure::internal())?;
    Ok(B64.encode(bytes))
}
fn valid_scope(scope: &str) -> bool {
    let mut words = scope.split_whitespace();
    matches!(words.next(), None | Some("mcp")) && words.next().is_none()
}
fn digest(raw: &str) -> String {
    B64.encode(Sha256::digest(raw))
}
pub(crate) fn fingerprint(email: &str, hash: &str, version: i64) -> i64 {
    let digest = Sha256::digest(format!(
        "{}\n{}",
        crate::user_directory::normalized(email),
        hash
    ));
    (i64::from_be_bytes(digest[..8].try_into().unwrap()) & i64::MAX) ^ version
}
