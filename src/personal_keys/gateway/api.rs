//! Public HTTP/WS contract. Gateway assembly owns the service lifetime.
use super::*;
use axum::routing::{get, post};

pub(super) fn routes(paid: bool, websocket: bool) -> Router<Gateway> {
    let mut routes = Router::new();
    for path in [
        "/v1/responses",
        "/responses",
        "/backend-api/codex/responses",
    ] {
        let mut method = post(responses_ws::http::ingress);
        if websocket {
            method = method.get(responses_ws::ingress);
        }
        routes = routes
            .route(path, method)
            .route(&format!("{path}/"), post(responses_ws::http::ingress))
            .route(
                &format!("{path}/{{*suffix}}"),
                post(responses_ws::http::ingress),
            );
    }
    for path in [
        "/v1/images/generations",
        "/v1/images/edits",
        "/images/generations",
        "/images/edits",
    ] {
        routes = routes.route(path, post(images::ingress));
    }
    if paid {
        routes = routes.route("/v1/messages", post(count::messages));
    }
    let routes = images::tasks::routes(routes);
    routes
        .route(
            "/api/v1/admin/ops/auth-cache-invalidation/health",
            get(auth_health::read),
        )
        .route(key_billing::PATH, get(key_billing::read))
        .route(key_billing::LEGACY, get(key_billing::read))
        .route("/web_search", post(responses_ws::http::ingress))
        .route("/v1/web_search", post(responses_ws::http::ingress))
        .route("/alpha/search", post(responses_ws::http::ingress))
        .route("/v1/alpha/search", post(responses_ws::http::ingress))
        .route(
            "/backend-api/codex/alpha/search",
            post(responses_ws::http::ingress),
        )
        .route(live::CREATE, post(live::create))
        .route(live::DIRECT_CREATE, post(live::create))
        .route(live::control::CONTROL, get(live::control::handle))
        .route(live::control::DIRECT_CONTROL, get(live::control::handle))
        .route("/v1/embeddings", post(responses_ws::http::ingress))
        .route("/embeddings", post(responses_ws::http::ingress))
        .route("/v1/chat/completions", post(responses_ws::http::ingress))
        .route("/chat/completions", post(responses_ws::http::ingress))
        .route("/models", get(model_list::handle))
        .route("/v1/models", get(model_list::handle))
        .route("/backend-api/codex/models", get(model_list::handle))
        .route(
            "/api/v1/admin/dashboard/realtime",
            get(responses_ws::dashboard),
        )
        .route("/v1/messages/count_tokens", post(count::handle))
        .route("/messages/count_tokens", post(count::handle))
        .route("/v1/usage", get(read))
}
