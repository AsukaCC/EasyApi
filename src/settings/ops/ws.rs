//! Realtime traffic for the original admin dashboard.
mod cache;
mod policy;
#[cfg(test)]
mod tests;

use super::system_logs::access::UpgradeLifetime;
use super::{
    AdminCredential, Error, Extension, Json, Response, Router, State, Store, get, json, monitoring,
    panel, read_raw,
};
use axum::{
    extract::{
        ConnectInfo, FromRequestParts, Request,
        ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderMap, StatusCode, header},
    response::IntoResponse,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::SinkExt;
use std::{net::SocketAddr, sync::Arc, time::Duration};
use tokio::time::{Instant, MissedTickBehavior, interval_at, timeout};

pub(crate) const PATH: &str = "/api/v1/admin/ops/ws/qps";
pub(crate) fn browser_jwt(h: &HeaderMap) -> Option<&str> {
    if !h
        .get(header::UPGRADE)?
        .to_str()
        .ok()?
        .trim()
        .eq_ignore_ascii_case("websocket")
        || !h
            .get(header::CONNECTION)?
            .to_str()
            .ok()?
            .split(',')
            .any(|s| s.trim().eq_ignore_ascii_case("upgrade"))
    {
        return None;
    }
    h.get_all(header::SEC_WEBSOCKET_PROTOCOL)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|s| s.split(','))
        .find_map(|s| {
            s.trim()
                .strip_prefix("jwt.")
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
}

pub(super) fn routes() -> Router<Store> {
    let policy = policy::Policy::from_values(|name| std::env::var(name).ok());
    Router::new().route(
        PATH,
        get(handle).layer(Extension(Arc::new(cache::Hub::new(policy)))),
    )
}

async fn handle(
    State(store): State<Store>,
    Extension(hub): Extension<Arc<cache::Hub>>,
    credential: AdminCredential,
    req: Request,
) -> Result<Response, Error> {
    let mut tx = store.0.begin().await?;
    credential
        .actor_on(&mut tx, crate::auth::scoped::ScopedPermission::FullAccess)
        .await?;
    let enabled = store.8.ops.enabled != Some(false)
        && monitoring(&mut tx).await?
        && panel::enabled(
            read_raw(&mut tx, panel::REALTIME)
                .await?
                .as_deref()
                .unwrap_or(""),
        );
    tx.commit().await?;
    let (mut parts, _) = req.into_parts();
    let peer = parts
        .extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map(|p| p.0.ip());
    let client = hub.policy.client(&parts.headers, peer);
    let slot = if enabled {
        let Some(slot) = hub.reserve(client) else {
            return Ok((
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({"error":"too many connections"})),
            )
                .into_response());
        };
        Some(slot)
    } else {
        None
    };
    let has_token = |name, token: &str| {
        parts
            .headers
            .get_all(name)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .flat_map(|v| v.split(','))
            .any(|v| v.trim().eq_ignore_ascii_case(token))
    };
    if !has_token(header::CONNECTION, "upgrade")
        || !has_token(header::UPGRADE, "websocket")
        || !has_token(header::SEC_WEBSOCKET_VERSION, "13")
    {
        return Ok(handshake_error(StatusCode::BAD_REQUEST, enabled));
    }
    if !hub.policy.origin_allowed(&parts.headers, peer) {
        return Ok(handshake_error(StatusCode::FORBIDDEN, enabled));
    }
    let valid_key = parts
        .headers
        .get(header::SEC_WEBSOCKET_KEY)
        .is_some_and(|key| {
            let mut decoded = [0; 16];
            key.as_bytes().len() == 24
                && STANDARD.decode_slice(key.as_bytes(), &mut decoded) == Ok(16)
        });
    if !valid_key {
        return Ok(handshake_error(StatusCode::BAD_REQUEST, enabled));
    }
    let upgrade = match WebSocketUpgrade::from_request_parts(&mut parts, &store).await {
        Ok(ws) => ws,
        Err(rejection) => return Ok(handshake_error(rejection.status(), enabled)),
    };
    let log = parts.extensions.get::<UpgradeLifetime>().cloned();
    Ok(upgrade
        .protocols(["easysub2api-admin", "sub2api-admin"])
        .max_frame_size(1024)
        .max_message_size(1024)
        .on_upgrade(move |mut socket| async move {
            let _log = log;
            if let Some(_slot) = slot {
                hub.start(store);
                serve(&mut socket, &hub).await;
            } else {
                let _ = timeout(
                    Duration::from_secs(10),
                    socket.send(Message::Close(Some(CloseFrame {
                        code: 4001,
                        reason: "realtime_disabled".into(),
                    }))),
                )
                .await;
            }
        }))
}

fn handshake_error(status: StatusCode, enabled: bool) -> Response {
    // Gorilla writes its status before the disabled handler appends its JSON error.
    let mut body = format!(
        "{}\n",
        status
            .canonical_reason()
            .unwrap_or("WebSocket handshake failed")
    );
    if !enabled {
        body.push_str(r#"{"error":"ops realtime monitoring is disabled"}"#);
    }
    (
        status,
        [
            (header::SEC_WEBSOCKET_VERSION, "13"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        body,
    )
        .into_response()
}

async fn serve(socket: &mut WebSocket, hub: &cache::Hub) {
    let now = Instant::now();
    let mut push = interval_at(now + Duration::from_secs(2), Duration::from_secs(2));
    let mut ping = interval_at(now + Duration::from_secs(30), Duration::from_secs(30));
    push.set_missed_tick_behavior(MissedTickBehavior::Skip);
    ping.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut deadline = now + Duration::from_secs(60);
    loop {
        let message = tokio::select! {
            _ = tokio::time::sleep_until(deadline) => return,
            _ = ping.tick() => Message::Ping(Default::default()),
            _ = push.tick() => match hub.latest() {
                Some(text) => Message::Text(text),
                None => continue,
            },
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Pong(_))) => {
                    deadline = Instant::now() + Duration::from_secs(60);
                    continue;
                }
                Some(Ok(Message::Close(_))) => {
                    // Tungstenite queues the close reply while reading the peer's frame.
                    let _ = timeout(Duration::from_secs(10), socket.flush()).await;
                    return;
                }
                None | Some(Err(_)) => return,
                Some(Ok(_)) => continue,
            },
        };
        if !matches!(
            timeout(Duration::from_secs(10), socket.send(message)).await,
            Ok(Ok(()))
        ) {
            return;
        }
    }
}
