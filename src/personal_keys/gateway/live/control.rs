//! Resolve both sideband aliases against the caller's current key, owner and group.
use super::{identity::Access, *};
use axum::{
    extract::{
        FromRequestParts, Path,
        ws::{CloseFrame, Message, WebSocketUpgrade, close_code},
    },
    http::{HeaderValue, Method, StatusCode, Version, request::Parts},
    response::IntoResponse,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};

pub(in super::super) const CONTROL: &str = "/v1/live/{call_id}";
pub(in super::super) const DIRECT_CONTROL: &str = "/backend-api/codex/{call_id}";
const ORIGIN_DENIED: &str = "Cross-origin WebSocket denied";

fn handshake_error(parts: &Parts) -> Option<Response> {
    use crate::accounts::ws_handshake::contains_token;
    let headers = &parts.headers;
    if parts.version < Version::HTTP_11 {
        return Some(
            (
                StatusCode::UPGRADE_REQUIRED,
                "WebSocket handshake requires HTTP/1.1",
            )
                .into_response(),
        );
    }
    if !contains_token(headers, header::CONNECTION, "upgrade")
        || !contains_token(headers, header::UPGRADE, "websocket")
    {
        return Some(
            (
                StatusCode::UPGRADE_REQUIRED,
                [
                    (header::CONNECTION, "Upgrade"),
                    (header::UPGRADE, "websocket"),
                ],
                "WebSocket upgrade required",
            )
                .into_response(),
        );
    }
    if parts.method != Method::GET {
        return Some(
            (
                StatusCode::METHOD_NOT_ALLOWED,
                "WebSocket handshake requires GET",
            )
                .into_response(),
        );
    }
    if headers
        .get(header::SEC_WEBSOCKET_VERSION)
        .is_none_or(|v| v != "13")
    {
        return Some(
            (
                StatusCode::BAD_REQUEST,
                [(header::SEC_WEBSOCKET_VERSION, "13")],
                "Unsupported WebSocket protocol version",
            )
                .into_response(),
        );
    }
    let mut keys = headers.get_all(header::SEC_WEBSOCKET_KEY).iter();
    let valid = keys
        .next()
        .and_then(|v| v.to_str().ok())
        .is_some_and(|value| {
            let key = value.trim();
            key.len() == 24 && STANDARD.decode_slice(key, &mut [0_u8; 16]) == Ok(16)
        })
        && keys.next().is_none();
    (!valid).then(|| (StatusCode::BAD_REQUEST, "Invalid WebSocket key").into_response())
}

// The fixed client expects to upgrade before learning the sideband cannot attach.
// Current ownership records have no call-bound upstream transport.
async fn close_unavailable_sideband(parts: &mut Parts, g: &Gateway) -> Response {
    use crate::settings::ops::system_logs::access::UpgradeLifetime;
    let lifetime = parts.extensions.get::<UpgradeLifetime>().cloned();
    // The stricter check above has accepted token lists across repeated
    // headers. Present the selected protocol to Axum's single-value extractor.
    parts
        .headers
        .insert(header::CONNECTION, HeaderValue::from_static("upgrade"));
    parts
        .headers
        .insert(header::UPGRADE, HeaderValue::from_static("websocket"));
    let Ok(upgrade) = WebSocketUpgrade::from_request_parts(parts, g).await else {
        return (StatusCode::NOT_IMPLEMENTED, "Not Implemented\n").into_response();
    };
    upgrade.on_upgrade(move |mut socket| async move {
        let _lifetime = lifetime;
        let close = Message::Close(Some(CloseFrame {
            code: close_code::ERROR,
            reason: "live sideband closed".into(),
        }));
        let _ = tokio::time::timeout(std::time::Duration::from_secs(2), socket.send(close)).await;
    })
}

pub(in super::super) async fn handle(
    State(g): State<Gateway>,
    Path(call_id): Path<String>,
    req: Request,
) -> Response {
    let (mut parts, _) = req.into_parts();
    let route = if parts.uri.path().starts_with("/v1/live/") {
        CONTROL
    } else {
        DIRECT_CONTROL
    };
    let mut attempt = None;
    let result: Result<Response> = async {
        let (_, _, auth) = g
            .authenticate(
                &parts,
                !g.store.8.simple_mode,
                Some((&mut attempt, Endpoint::Media(route))),
            )
            .await?;
        let mut auth = admit_sideband(&g, auth).await?;
        let identity = super::identity::lookup(&mut auth, &call_id).await?;
        auth.finish(&g).await?;
        match identity {
            Access::Foreign => Err(Error::new(
                403,
                "permission_error",
                "Live call belongs to another identity",
            )),
            Access::Missing => Err(Error::new(404, "not_found_error", "Live call not found")),
            Access::Owned => {
                if let Some(response) = handshake_error(&parts) {
                    return Ok(response);
                }
                if !g.openai.live_origins.allows(&parts.headers) {
                    if let Some(observer) = &attempt {
                        observer
                            .failed(
                                &g.store,
                                &Error::new(403, "permission_error", ORIGIN_DENIED),
                            )
                            .await;
                    }
                    return Ok((
                        StatusCode::FORBIDDEN,
                        [(header::X_CONTENT_TYPE_OPTIONS, "nosniff")],
                        format!("{ORIGIN_DENIED}\n"),
                    )
                        .into_response());
                }
                Ok(close_unavailable_sideband(&mut parts, &g).await)
            }
        }
    }
    .await;
    match result {
        Ok(response) => response,
        Err(error) => {
            if let Some(observer) = attempt {
                observer.failed(&g.store, &error).await;
            }
            responses_ws::http::reply(error)
        }
    }
}
