use crate::{FrontendUrl, McpResource, Store};
use axum::{
    Extension, Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode, header::*},
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::json;

pub(crate) fn router(store: Store) -> Router {
    let metadata = get(resource_metadata)
        .head(|| async { StatusCode::NOT_FOUND })
        .options(preflight);
    Router::new()
        .route("/.well-known/oauth-protected-resource", metadata.clone())
        .route("/.well-known/oauth-protected-resource/api/v1/mcp", metadata)
        .route(
            "/.well-known/oauth-authorization-server",
            get(authorization_metadata)
                .head(|| async { StatusCode::NOT_FOUND })
                .options(preflight),
        )
        .with_state(store)
}

fn public_response(response: impl IntoResponse) -> Response {
    (
        [
            (ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
            (ACCESS_CONTROL_ALLOW_HEADERS, "Content-Type"),
            (ACCESS_CONTROL_ALLOW_METHODS, "GET, OPTIONS"),
            (ACCESS_CONTROL_EXPOSE_HEADERS, "WWW-Authenticate"),
            (ACCESS_CONTROL_MAX_AGE, "86400"),
        ],
        response,
    )
        .into_response()
}

async fn preflight(headers: HeaderMap) -> Response {
    if headers
        .get(ACCESS_CONTROL_REQUEST_METHOD)
        .is_some_and(|m| !m.is_empty() && m != "GET")
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    public_response(StatusCode::NO_CONTENT)
}

fn unavailable(description: &str) -> Response {
    public_response((
        StatusCode::SERVICE_UNAVAILABLE,
        [(CACHE_CONTROL, "no-store"), (PRAGMA, "no-cache")],
        Json(json!({"error":"server_error", "error_description":description})),
    ))
}

async fn authorization_metadata(
    State(store): State<Store>,
    resource: Option<Extension<McpResource>>,
    frontend: Option<Extension<FrontendUrl>>,
) -> Response {
    let Some(Extension(resource)) = resource else {
        return unavailable(crate::mcp_config::DISABLED);
    };
    let issuer = resource.issuer();
    let stored = store.stored_frontend_url().await.unwrap_or_default();
    let mut base = stored.trim();
    if base.is_empty() {
        base = frontend.as_ref().map_or("", |url| url.as_str());
    }
    base = base.trim_end_matches('/');
    let Some(authorization) =
        crate::mcp_config::consent_endpoint(if base.is_empty() { issuer } else { base })
    else {
        return unavailable("MCP authorization page is not configured correctly");
    };
    public_response(Json(json!({
        "issuer":issuer, "authorization_endpoint":authorization,
        "token_endpoint":format!("{issuer}/api/v1/mcp/oauth/token"),
        "registration_endpoint":format!("{issuer}/api/v1/mcp/oauth/register"),
        "revocation_endpoint":format!("{issuer}/api/v1/mcp/oauth/revoke"),
        "response_types_supported":["code"], "grant_types_supported":["authorization_code","refresh_token"],
        "code_challenge_methods_supported":["S256"], "token_endpoint_auth_methods_supported":["none"],
        "revocation_endpoint_auth_methods_supported":["none"], "scopes_supported":["mcp"],
    })))
}

async fn resource_metadata(resource: Option<Extension<McpResource>>) -> Response {
    let Some(Extension(resource)) = resource else {
        return unavailable(crate::mcp_config::DISABLED);
    };
    public_response(Json(json!({
        "resource":resource.url(),
        "authorization_servers":[resource.issuer()],
        "scopes_supported":["mcp"],
        "bearer_methods_supported":["header"],
        "resource_name":"Sub2API management",
    })))
}
