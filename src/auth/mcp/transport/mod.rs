mod access;
mod catalog;
mod dispatch;
mod rpc;

use super::super::{Claims, rate};
use crate::{McpResource, Store};
pub(crate) use access::Principal;
use axum::{
    Extension, Json, Router,
    extract::{Request, State},
    http::{HeaderMap, Method, StatusCode, header},
    middleware,
    response::{IntoResponse, Response},
    routing::post,
};
use serde_json::json;

tokio::task_local! { static DISPATCH: (Principal,&'static catalog::Tool); }
pub(in crate::auth) fn private_principal() -> Option<Principal> {
    DISPATCH.try_with(|(p, _)| p.clone()).ok()
}
pub(in crate::auth) fn private_claims() -> Option<Claims> {
    DISPATCH.try_with(|(p, _)| p.claims()).ok()
}

#[derive(Clone)]
struct Transport {
    store: Store,
    management: Router,
}
pub(crate) fn router(store: Store, management: Router) -> Router {
    let limited =
        middleware::from_fn_with_state((store.clone(), rate::Limiter::default()), rate::check);
    let private = management.route_layer(middleware::from_fn(dispatch::guard));
    Router::new()
        .route("/api/v1/mcp", post(handle).get(handle).delete(handle))
        .route_layer(limited)
        .layer(middleware::map_response(|mut r: Response| async move {
            r.headers_mut()
                .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
            r
        }))
        .with_state(Transport {
            store,
            management: private,
        })
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(json!({"code":code,"message":message}))).into_response()
}
fn origin_allowed(headers: &HeaderMap, host: &str, origins: &[String], is_post: bool) -> bool {
    let require_trusted = is_post
        && headers
            .get("sec-fetch-site")
            .is_some_and(|v| !(v.is_empty() || v == "same-origin" || v == "none"));
    let mut origins_sent = headers.get_all(header::ORIGIN).iter();
    let Some(origin) = origins_sent.next() else {
        return !require_trusted;
    };
    let Ok(origin) = origin.to_str() else {
        return false;
    };
    if origins_sent.next().is_some() {
        return false;
    }
    let Some((scheme, authority)) = origin.split_once("://") else {
        return false;
    };
    matches!(scheme, "https" | "http")
        && !authority.contains(['@', '/', '?', '#', '\\'])
        && authority.parse::<axum::http::uri::Authority>().is_ok()
        && ((!require_trusted && host.eq_ignore_ascii_case(authority))
            || origins.iter().any(|v| v.trim() == origin))
}
async fn handle(
    State(t): State<Transport>,
    resource: Option<Extension<McpResource>>,
    req: Request,
) -> Response {
    let Some(Extension(resource)) = resource else {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "MCP_OAUTH_NOT_CONFIGURED",
            "Configure the public MCP URL to enable OAuth",
        );
    };
    let h = req.headers();
    let host = req
        .uri()
        .authority()
        .map(|a| a.as_str())
        .or_else(|| h.get(header::HOST)?.to_str().ok())
        .unwrap_or("");
    if !origin_allowed(
        h,
        host,
        &t.store.8.mcp_origins,
        req.method() == Method::POST,
    ) {
        return error(
            StatusCode::FORBIDDEN,
            "MCP_ORIGIN_DENIED",
            "Origin is not allowed for MCP",
        );
    }
    let unauthorized = |invalid| {
        let mut challenge = format!(
            "Bearer resource_metadata=\"{}/.well-known/oauth-protected-resource/api/v1/mcp\", scope=\"mcp\"",
            resource.issuer()
        );
        let message = if invalid {
            challenge.push_str(", error=\"invalid_token\"");
            "MCP OAuth access token is invalid or expired"
        } else {
            "An OAuth access token is required"
        };
        let mut res = error(StatusCode::UNAUTHORIZED, "INVALID_MCP_TOKEN", message);
        res.headers_mut().insert(
            header::WWW_AUTHENTICATE,
            challenge.parse().expect("validated resource URL"),
        );
        res
    };
    let mut auth = h
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .split_whitespace();
    let (Some(scheme), Some(raw), None) = (auth.next(), auth.next(), auth.next()) else {
        return unauthorized(false);
    };
    if !scheme.eq_ignore_ascii_case("bearer") {
        return unauthorized(false);
    }
    let unavailable = || {
        error(
            StatusCode::SERVICE_UNAVAILABLE,
            "MCP_AUTH_UNAVAILABLE",
            "MCP authentication is temporarily unavailable",
        )
    };
    let principal = match Principal::authenticate(&t.store, raw, resource.url()).await {
        Ok(Some(p)) => p,
        Ok(None) => return unauthorized(true),
        Err(_) => return unavailable(),
    };
    if let Some(r) = crate::settings::rate::mcp(&t.store, &principal.owner, &principal.role).await {
        return r;
    }
    let backend_guard = async {
        let mut db = t.store.0.acquire().await?;
        crate::auth::backend_restricts(&mut db, &principal.role).await
    };
    match backend_guard.await {
        Ok(false) => {}
        Ok(true) => return crate::auth::Error::BackendSelfService.into_response(),
        Err(_) => return unavailable(),
    }
    if req.method() != Method::POST {
        return (
            StatusCode::METHOD_NOT_ALLOWED,
            [(header::ALLOW, "POST")],
            "This stateless MCP endpoint only supports POST\n",
        )
            .into_response();
    }
    rpc::serve(&t, principal, req).await
}
