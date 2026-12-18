use super::super::error_events::Attempt;
use super::{
    Error, Gateway, Ingress, Result, Selection, invalid, openai_ws, paid, pool::Slot, unavailable,
};
use crate::gemini_config::WsMode;
use axum::extract::ws::{Message, WebSocket};
use futures_util::{
    SinkExt, StreamExt,
    stream::{Peekable, SplitSink, SplitStream},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{future::Future, net::IpAddr, time::Duration};
use tokio::time::timeout;
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{
        Message as Frame,
        protocol::{Role, WebSocketConfig},
    },
};

pub(super) const LIMIT: usize = 64 * 1024;
pub(super) type Remote = WebSocketStream<reqwest::Upgraded>;
pub(super) type In = Peekable<SplitStream<WebSocket>>;
type Out = SplitSink<WebSocket, Message>;
pub(super) fn upstream() -> Error {
    Error::new(502, "upstream_error", "Upstream response unavailable")
}
// A ping or pong is transport housekeeping, not the next Responses event.
pub(super) async fn read_event(
    remote: &mut Remote,
) -> Result<(tokio_tungstenite::tungstenite::Utf8Bytes, bool)> {
    loop {
        match remote.next().await {
            Some(Ok(frame @ (Frame::Text(_) | Frame::Binary(_)))) => {
                let binary = frame.is_binary();
                return frame
                    .into_text()
                    .map(|s| (s, binary))
                    .map_err(|_| upstream());
            }
            Some(Ok(Frame::Ping(_) | Frame::Pong(_))) => (),
            _ => return Err(upstream()),
        }
    }
}
pub(super) async fn disconnected(
    output: &mut Out,
    id: Option<&str>,
    created_at: Option<i64>,
    write: Duration,
) -> Error {
    let failed = json!({
        "type": "response.failed",
        "response": {
            "id": id.map(str::to_owned).unwrap_or_else(|| format!("resp_{}", uuid::Uuid::new_v4().simple())),
            "object": "response",
            "created_at": created_at.unwrap_or_else(super::timestamp),
            "status": "failed",
            "output": [],
            "error": {
                "type": "server_error", "code": "upstream_disconnected",
                "message": "Upstream WebSocket disconnected before completing the response. Please retry."
            }
        }
    });
    let _ = timeout(write, output.send(Message::text(failed.to_string()))).await;
    Error::new(
        502,
        "ws_upstream_disconnected",
        "upstream websocket proxy failed",
    )
}

fn payload_error(first: bool, empty: bool) -> Error {
    let reason = if first {
        "invalid JSON payload"
    } else if empty {
        "empty websocket request payload"
    } else {
        "invalid websocket request payload"
    };
    Error::new(400, "ws_invalid_payload", reason)
}
// Return whether the wire request needs its default response.create type written.
fn normalize_create_type(value: Option<&Value>) -> Result<bool> {
    let kind = match value {
        None | Some(Value::Null) => return Ok(true),
        Some(Value::String(s)) if s == "response.create" => return Ok(false),
        Some(Value::String(s)) => std::borrow::Cow::Borrowed(s.trim()),
        Some(other) => std::borrow::Cow::Owned(other.to_string()),
    };
    let reason = match kind.as_ref() {
        "" | "response.create" => return Ok(true),
        "response.append" => "response.append is not supported in ws v2; use response.create with previous_response_id".to_owned(),
        other => format!("unsupported websocket request type: {other}"),
    };
    Err(Error::new(
        400,
        "ws_invalid_payload",
        &reason[..reason.floor_char_boundary(123)],
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Warmup {
    r#type: String,
    generate: bool,
    #[serde(default, deserialize_with = "present_value")]
    service_tier: Option<Value>,
    model: String,
    #[serde(default, deserialize_with = "present_value")]
    input: Option<Value>,
    #[serde(default, deserialize_with = "present_value")]
    store: Option<Value>,
}
pub(super) fn present_value<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Value>, D::Error> {
    Value::deserialize(d).map(Some)
}

fn warmup(text: &str) -> Result<paid::Turn> {
    let v: Warmup = serde_json::from_str(text).map_err(|_| invalid())?;
    if v.r#type != "response.create"
        || v.generate
        || v.input
            .as_ref()
            .is_some_and(|input| !input.as_array().is_some_and(Vec::is_empty))
        || v.store.as_ref().is_some_and(|store| store != false)
        || !openai_ws::model_name(&v.model)
    {
        return Err(invalid());
    }
    Ok(paid::Turn::warmup(
        v.model,
        v.service_tier,
        v.input,
        v.store,
    ))
}
fn parse_frame(g: &Gateway, frame: &str, session_input: bool) -> Result<paid::Turn> {
    if g.ws.config.enabled
        && let Ok(w) = warmup(frame)
    {
        return Ok(w);
    }
    if g.ws.config.paid {
        let turn = paid::Turn::parse(frame, session_input)?;
        if turn.is_warmup() && !g.ws.config.enabled {
            return Err(invalid());
        }
        return Ok(turn);
    }
    Err(invalid())
}

pub(super) struct Native {
    pub(super) remote: Remote,
    pub(super) slot: Option<Slot>,
}

pub(super) struct Live {
    pub(super) native: Option<Native>,
    pub(super) route: std::sync::Arc<Selection>,
    pub(super) first: bool,
    pub(super) semantic_ttft: bool,
    pub(super) tip: Option<paid::Anchor>,
    pub(super) replay: paid::Replay,
    grok_seed: Option<super::http::grok::Seed>,
    pub(super) encrypted_session: Option<super::http::encrypted::Session>,
    pub(super) turn_state: super::turn_state::Session,
}
impl Live {
    fn replenish(&self, g: &Gateway) {
        if self.first
            && let Some(slot) = self.native.as_ref().and_then(|n| n.slot.as_ref())
        {
            slot.replenish(g, &self.route);
        }
    }
    fn park(self) {
        if let Some(Native {
            slot: Some(slot),
            remote,
        }) = self.native
        {
            slot.park(remote);
        }
    }

    fn same_connection(&self, next: &Selection, limits: &crate::gemini_config::OpenAiWs) -> bool {
        let account = &self.route.account;
        let same_credential = match (&account.grok_grant_tag, &next.account.grok_grant_tag) {
            (Some(current), Some(next)) => self.native.is_none() && current == next,
            (None, None) => {
                ((self.native.is_some() && account.oauth.is_none() && next.account.oauth.is_none())
                    || account.credential_tag == next.account.credential_tag)
                    && account.token == next.account.token
            }
            _ => false,
        };
        account.id == next.account.id
            && self.route.billing_group == next.billing_group
            && account.ws_mode == next.account.ws_mode
            && same_credential
            && account.parent_credential == next.account.parent_credential
            && account.overrides == next.account.overrides
            && account.destination.url == next.account.destination.url
            && account.proxy.as_ref().map(|p| (&p.id, &p.tag))
                == next.account.proxy.as_ref().map(|p| (&p.id, &p.tag))
            && self
                .native
                .as_ref()
                .and_then(|n| n.slot.as_ref())
                .is_none_or(|slot| {
                    slot.within(
                        limits.account_capacity(
                            next.account.concurrency,
                            next.account.oauth.is_some(),
                        ),
                    )
                })
    }
    fn same_models(&self, next: &Selection) -> bool {
        self.route.channel_model == next.channel_model
            && self.route.forwarded_model == next.forwarded_model
            && self.route.account.model == next.account.model
    }
}
#[derive(Clone, Copy, Default)]
pub(super) struct FirstResponse<'a> {
    pub(super) id: Option<&'a str>,
    head: Option<&'a std::sync::Arc<super::pool::Continuation>>,
    movable: bool,
}

impl FirstResponse<'_> {
    pub(super) fn preferred(&self, group: Option<&str>) -> Option<&str> {
        self.head
            .filter(|head| self.movable && head.billing_group() == group)
            .map(|head| head.account.as_str())
    }

    fn required(&self) -> Option<&super::pool::Continuation> {
        self.head
            .filter(|_| !self.movable)
            .map(|head| head.as_ref())
    }

    fn connection(
        &self,
        route: &Selection,
    ) -> Result<Option<&std::sync::Arc<super::pool::Continuation>>> {
        let head = self
            .head
            .filter(|head| route.account.ws_mode == WsMode::Pool && head.accepts(route));
        if self.id.is_some()
            && head.is_none()
            && !self.movable
            && !(route.account.platform == "grok" && route.account.ws_mode == WsMode::HttpBridge)
        {
            return Err(missing_connection());
        }
        Ok(head)
    }
}

async fn connect(
    g: &Gateway,
    route: Selection,
    ingress: &Ingress,
    previous: FirstResponse<'_>,
    http_bridge: bool,
) -> Result<Live> {
    let semantic_ttft = if g.ws.config.paid {
        crate::settings::read_semantic_ttft(&g.store).await?
    } else {
        false
    };
    let account = &route.account;
    let limits = &g.store.8.openai_ws;
    let dial_new = || async {
        timeout(
            Duration::from_secs(limits.dial_timeout_seconds),
            dial(g, account, true),
        )
        .await
        .map_err(|_| super::passthrough::dial_timeout(account))?
    };
    let continuation = previous.connection(&route)?;
    let mut tip = None;
    let native = if http_bridge || account.ws_mode == WsMode::Passthrough {
        if continuation.is_some() {
            return Err(missing_connection());
        }
        if http_bridge {
            None
        } else {
            Some(Native {
                remote: dial_new().await?,
                slot: None,
            })
        }
    } else {
        let acquire = async {
            let acquire = |head| {
                g.ws.connections
                    .acquire(&route, ingress, head, limits, g.ws.capacity)
            };
            let (mut slot, remote) = match acquire(continuation).await {
                Err(e)
                    if previous.movable
                        && continuation.is_some()
                        && e.1 == "ws_missing_connection" =>
                {
                    acquire(None).await?
                }
                Ok(result) => {
                    tip = continuation.map(|head| head.anchor.clone());
                    result
                }
                Err(e) => return Err(e),
            };
            let remote = match remote {
                Some(remote) => remote,
                None => {
                    let remote = dial_new().await?;
                    slot.connected();
                    remote
                }
            };
            Ok::<_, Error>((slot, remote))
        };
        let (slot, remote) = timeout(
            Duration::from_secs(limits.dial_timeout_seconds.saturating_add(2)),
            acquire,
        )
        .await
        .map_err(|_| pool_busy())??;
        Some(Native {
            slot: Some(slot),
            remote,
        })
    };
    Ok(Live {
        native,
        route: route.into(),
        first: true,
        semantic_ttft,
        tip,
        replay: Default::default(),
        turn_state: Default::default(),
        grok_seed: None,
        encrypted_session: None,
    })
}

pub(super) async fn dial(
    g: &Gateway,
    account: &openai_ws::Account,
    observe_failure: bool,
) -> Result<Remote> {
    use crate::accounts::ws_handshake;
    use axum::http::{HeaderMap, HeaderValue, StatusCode, header};

    let destination = &account.destination;
    let url = &destination.url;
    let addresses = destination.addresses().await.map_err(|_| upstream())?;
    let mut headers = HeaderMap::new();
    headers.insert(
        header::AUTHORIZATION,
        account.token.clone().ok_or_else(upstream)?,
    );
    headers.insert(
        "openai-beta",
        HeaderValue::from_static("responses_websockets=2026-02-06"),
    );
    headers.extend(account.overrides.clone());
    let expected = ws_handshake::offer(&mut headers).map_err(|_| upstream())?;
    let mut response = if let (Some(proxy), Some(address)) = (&account.proxy, addresses.first()) {
        // The proxy connects to the checked address. Host and TLS still identify the origin.
        proxy
            .pinned_get(url, *address, headers)
            .await
            .ok_or_else(upstream)?
    } else {
        let transport =
            g.dispatch
                .account_client(&account.id, account.proxy.as_ref(), url, addresses, None)?;
        transport
            .send(&g.store, transport.client.get(url.clone()).headers(headers))
            .await
            .map_err(|e| {
                if e.is_timeout() {
                    super::passthrough::dial_timeout(account)
                } else {
                    upstream()
                }
            })?
    };
    let status = response.status();
    if status != StatusCode::SWITCHING_PROTOCOLS {
        let (bytes, _) = super::super::error_events::Provider::read_body(
            &mut response,
            LIMIT,
            Duration::from_secs(2),
        )
        .await;
        let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        let signal = super::signals::Signals::new(&bytes, &json);
        let relay = account.ws_mode == WsMode::Passthrough;
        if observe_failure
            && !(relay && super::passthrough::policy_rejection(&json))
            && (signal.should_observe(account, status.as_u16())
                || relay && status == StatusCode::TOO_MANY_REQUESTS)
        {
            signal
                .observe(g, account, status.as_u16(), response.headers())
                .await?;
        }
        return Err(if relay {
            super::passthrough::handshake_error(status.as_u16())
        } else {
            upstream()
        });
    }
    if !ws_handshake::accepted(response.headers(), &expected) {
        return Err(upstream());
    }
    let stream = response.upgrade().await.map_err(|_| upstream())?;
    let bound = if g.ws.config.paid {
        16 * 1024 * 1024
    } else {
        LIMIT
    };
    let config = WebSocketConfig::default()
        .max_frame_size(Some(bound))
        .max_message_size(Some(bound));
    Ok(Remote::from_raw_socket(stream, Role::Client, Some(config)).await)
}

// Before the first model frame, an overpriced handshake may be replaced.
struct TurnAdmission<'a> {
    require_passthrough: bool,
    refreshed: std::collections::HashSet<String>,
    gateway: &'a Gateway,
    key: &'a str,
    peer: Option<IpAddr>,
    model: &'a str,
    ingress: &'a Ingress,
    first_response: FirstResponse<'a>,
    previous: Option<&'a super::messages::Claim>,
    failed_accounts: &'a [String],
    before_dial: Option<std::sync::Arc<Selection>>,
    explicit_image: bool,
    hosted_image: bool,
    paid: bool,
}

pub(super) fn missing_connection() -> Error {
    Error::new(
        400,
        "ws_missing_connection",
        "upstream continuation connection is unavailable; please restart the conversation",
    )
}

pub(super) fn bridge_exhausted() -> Error {
    Error::new(
        503,
        "ws_upstream_unavailable",
        "upstream service temporarily unavailable",
    )
}

pub(super) fn pool_busy() -> Error {
    Error::new(
        503,
        "ws_turn_capacity",
        "upstream websocket is busy, please retry later",
    )
}

fn account_busy() -> Error {
    Error::new(
        429,
        "ws_turn_capacity",
        "account is busy, please retry later",
    )
}

impl TurnAdmission<'_> {
    async fn route(
        &mut self,
        connected_route: Option<&Selection>,
        held_slot: Option<&str>,
        admission: &mut super::RequestAdmission,
        pricing: &super::super::profit::RequestPricing,
        meter_transport: bool,
    ) -> Result<(Selection, super::usage::Authorized)> {
        let paid = self.paid || meter_transport || self.previous.is_some();
        let mut excluded = self.failed_accounts.to_vec();
        excluded.extend_from_slice(&pricing.vetoes);
        loop {
            let mut auth = super::usage::authorize(
                self.gateway,
                self.key,
                self.peer,
                !self.gateway.store.8.simple_mode,
                true,
            )
            .await?;
            match super::select_turn(
                self.gateway,
                &mut auth,
                self.model,
                super::Turn::Socket {
                    require_passthrough: self.require_passthrough,
                    ingress: self.ingress,
                    before_dial: self.before_dial.as_deref(),
                    previous: self.previous,
                    excluded: &excluded,
                    connected: connected_route.map(|r| r.account.id.as_str()),
                    billing_group: connected_route
                        .and_then(|r| r.billing_group.as_deref())
                        .or_else(|| {
                            self.first_response
                                .required()
                                .and_then(|c| c.billing_group())
                        }),
                    first_response: self.first_response,
                    continuation: self.first_response.required().map(|c| c.account.as_str()),
                    held_slot,
                    explicit_image: self.explicit_image,
                    hosted_image: self.hosted_image,
                },
                admission,
                paid,
                pricing,
            )
            .await?
            {
                std::ops::ControlFlow::Break(mut selected) => {
                    let account = &mut selected.account;
                    if let Some(state) = account.oauth {
                        use openai_ws::TokenState;
                        if state != TokenState::Ready && self.refreshed.insert(account.id.clone()) {
                            // Resolve under the selected pool. The resolver commits its lease
                            // before doing network I/O. Reauthorize and reselect after rotation.
                            drop(account.scheduled_slot.take());
                            openai_ws::resolve_selected_token(
                                &self.gateway.store,
                                account,
                                auth.tx,
                                selected.account_pool,
                            )
                            .await
                            .map_err(|e| match e {
                                crate::proxies::Error::ProxyFailure(..) => unavailable(),
                                _ => Error::storage(),
                            })?;
                            continue;
                        }
                        if state == TokenState::Expired || account.token.is_none() {
                            return Err(unavailable());
                        }
                    }
                    self.ingress
                        .turn_headers
                        .apply_beta_features(&mut selected.account, self.key);
                    return Ok((selected, auth));
                }
                std::ops::ControlFlow::Continue(restart) => {
                    restart.apply(self.gateway, auth).await?
                }
            }
        }
    }

    async fn account_slot(&self, account: &mut openai_ws::Account) -> Result<crate::load::Lease> {
        let slot = account
            .scheduled_slot
            .take()
            .or_else(|| {
                self.gateway
                    .store
                    .2
                    .accounts
                    .try_enter_remaining(&account.id, account.remaining_slots)
            })
            .ok_or_else(account_busy)?;
        if account.platform == "openai" {
            let mut db = self.gateway.store.0.acquire().await?;
            Ok(slot.openai_owner(&mut db, &self.ingress.key).await?)
        } else {
            Ok(slot)
        }
    }

    async fn recheck(
        &mut self,
        live: &mut Option<Live>,
        mut account_slot: crate::load::Lease,
        admission: &mut super::RequestAdmission,
        pricing: &mut super::super::profit::RequestPricing,
        use_bridge: &impl Fn(&Selection) -> Result<bool>,
    ) -> Result<(super::usage::Authorized, crate::load::Lease)> {
        loop {
            let conn = live.as_mut().expect("upstream connected");
            self.before_dial = Some(conn.route.clone());
            let connected = (!conn.first).then_some(conn.route.as_ref());
            let (mut fresh, mut auth) = self
                .route(
                    connected,
                    Some(account_slot.id()),
                    admission,
                    pricing,
                    conn.native.is_none()
                        || self.gateway.ws.config.paid
                            && conn.route.account.ws_mode == WsMode::Passthrough,
                )
                .await?;
            if conn.same_connection(&fresh, &self.gateway.store.8.openai_ws)
                && conn.same_models(&fresh)
            {
                if fresh.account.concurrency > 0
                    && i64::from(self.gateway.store.2.accounts.get(account_slot.id()))
                        > fresh.account.remaining_slots
                {
                    return Err(account_busy());
                }
                if conn.first
                    && fresh.account.platform == "openai"
                    && !fresh.account.preserve_session_binding
                    && let (Some(session), Some(group)) =
                        (&admission.openai_session, fresh.billing_group.as_deref())
                {
                    session
                        .bind(
                            self.gateway,
                            &mut auth,
                            group,
                            &fresh.account.id,
                            fresh.profit_gate.as_ref(),
                        )
                        .await?;
                }
                live.as_mut().expect("upstream connected").route = fresh.into();
                return Ok((auth, account_slot));
            }
            if self.first_response.required().is_some() {
                return Err(missing_connection());
            }
            let Some(gate) = conn.route.profit_gate.as_ref() else {
                return Err(unavailable());
            };
            let id = &conn.route.account.id;
            if !conn.first
                || id == &fresh.account.id
                || super::super::profit::account_eligible(&mut auth.tx, id, gate).await?
            {
                return Err(unavailable());
            }
            super::super::profit::record_veto(&mut pricing.vetoes, id.clone())
                .map_err(|_| Error::new(503, "channel_no_account", "no available account"))?;
            auth.tx.rollback().await?;
            // Release the original account and global pool slots before redialing.
            drop(live.take());
            drop(account_slot);
            account_slot = self.account_slot(&mut fresh.account).await?;
            let bridge = use_bridge(&fresh)?;
            *live = Some(
                connect(
                    self.gateway,
                    fresh,
                    self.ingress,
                    self.first_response,
                    bridge,
                )
                .await?,
            );
        }
    }
}

// One deadline covers the whole wait, including intervening control frames.
async fn next_turn(
    input: &mut In,
    output: &mut Out,
    session: &mut SessionControl<'_>,
    live: &mut Option<Live>,
    limits: &crate::gemini_config::OpenAiWs,
) -> Result<Option<(String, bool)>> {
    let first = live.is_none();
    let seconds = if first {
        limits.client_first_message_timeout_seconds
    } else {
        limits.ingress_inter_turn_idle_timeout_seconds
    };
    let read = async {
        loop {
            tokio::select! {
                frame = input.next() => match frame {
                    Some(Ok(Message::Text(s))) => return Ok(Some((s.to_string(), false))),
                    Some(Ok(Message::Binary(bytes))) => return String::from_utf8(bytes.to_vec()).map(|s| Some((s,true))).map_err(|_| payload_error(first, false)),
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => (),
                    Some(Ok(Message::Close(reason))) => {
                        if reason.is_none_or(|r| matches!(r.code, 1000 | 1001)) && let Some(conn) = live.take() {
                            conn.park();
                        }
                        return Ok(None);
                    }
                    None | Some(Err(_)) => return Ok(None),
                },
                frame = async { live.as_mut().and_then(|conn| conn.native.as_mut()).expect("native upstream").remote.next().await }, if live.as_ref().is_some_and(|conn| conn.native.is_some()) => match frame {
                    Some(Ok(Frame::Ping(_) | Frame::Pong(_))) => (),
                    Some(Ok(frame @ (Frame::Text(_) | Frame::Binary(_)))) if live.as_ref().is_some_and(|conn| conn.route.account.ws_mode == WsMode::Passthrough) => {
                        let binary = frame.is_binary();
                        let text = frame.to_text().map_err(|_| upstream())?;
                        let event: Value = serde_json::from_str(text).map_err(|_| upstream())?;
                        if session.awaiting_control() && event["type"] == "error" && event["error"].is_object() {
                            return Err(super::super::error_events::Provider::ws_error(&event, &event["error"]));
                        }
                        if !event["type"].as_str().is_some_and(super::passthrough::notice) { return Err(upstream()); }
                        let account = &live.as_ref().expect("native upstream").route.account;
                        super::passthrough::check_public(account, session.key, &event)?;
                        if !session.acknowledge(&event) { continue; }
                        timeout(Duration::from_secs(limits.write_timeout_seconds), output.send(super::passthrough::client_frame(text.to_string(), binary)))
                            .await.map_err(|_| upstream())?.map_err(|_| upstream())?;
                    }
                    None | Some(Ok(Frame::Close(_))) => return Ok(None),
                    _ => return Err(upstream()),
                },
            }
        }
    };
    if seconds == 0 {
        return read.await;
    }
    timeout(Duration::from_secs(seconds), read)
        .await
        .map_err(|_| {
            if first {
                Error::new(
                    408,
                    "ws_missing_first_frame",
                    "missing first response.create message",
                )
            } else {
                if let Some(conn) = live.take() {
                    conn.park();
                }
                Error::new(408, "ws_idle_timeout", "websocket idle timeout")
            }
        })?
}

async fn while_connected<T>(
    input: &mut In,
    queue_client_frame: bool,
    f: impl Future<Output = Result<T>>,
) -> Result<Option<T>> {
    tokio::pin!(f);
    loop {
        tokio::select! {
            res=&mut f=>return res.map(Some),
            frame = std::pin::Pin::new(&mut *input).peek() => match frame {
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => { input.next().await; }
                Some(Ok(Message::Close(_)) | Err(_)) | None => return Ok(None),
                // Keep the first application frame in order while the private
                // upstream is dialing or admission is being rechecked.
                _ if queue_client_frame => return f.await.map(Some),
                _ => return Err(invalid()),
            }
        }
    }
}
pub(super) fn zero_usage(v: &Value) -> bool {
    v.is_null()
        || v.as_u64() == Some(0)
        || v.as_object().is_some_and(|o| o.values().all(zero_usage))
}
fn event(s: &str) -> Result<(Value, bool)> {
    let v: Value = serde_json::from_str(s).map_err(|_| upstream())?;
    let kind = v["type"].as_str().ok_or_else(upstream)?;
    let done = match kind {
        "response.created" | "response.in_progress" => false,
        "response.completed" | "response.done" => true,
        _ => return Err(upstream()),
    };
    let r = &v["response"];
    let id = r["id"]
        .as_str()
        .filter(|s| s.starts_with("resp_") && openai_ws::model_name(s))
        .ok_or_else(upstream)?;
    let status = r["status"]
        .as_str()
        .filter(|s| {
            if done {
                *s == "completed"
            } else {
                matches!(*s, "queued" | "in_progress")
            }
        })
        .ok_or_else(upstream)?;
    if !r["error"].is_null()
        || (!r["output"].is_null() && !r["output"].as_array().is_some_and(Vec::is_empty))
        || !zero_usage(&r["usage"])
    {
        return Err(upstream());
    }
    // Never echo provider error text, free-form metadata, instructions, or generated output.
    Ok((
        json!({"type":kind,"response":{"id":id,"status":status,"output":[]}}),
        done,
    ))
}
async fn exchange(
    live: &mut Live,
    output: &mut Out,
    model: &str,
    tier: Option<Value>,
    original: &serde_json::Map<String, Value>,
    limits: &crate::gemini_config::OpenAiWs,
) -> Result<()> {
    live.first = false;
    let mut req = json!({"type":"response.create","model":live.route.account.model,"generate":false,"store":false,"input":[]});
    if let Some(tier) = tier {
        req["service_tier"] = tier;
    }
    if let Some(mode) = live.route.account.request_integrity {
        super::integrity::fields(mode, original, req.as_object().expect("warmup object"))?;
    }
    let write = Duration::from_secs(limits.write_timeout_seconds);
    let read = Duration::from_secs(limits.read_timeout_seconds);
    let remote = &mut live.native.as_mut().ok_or_else(unavailable)?.remote;
    timeout(write, remote.send(Frame::text(req.to_string())))
        .await
        .map_err(|_| upstream())?
        .map_err(|_| upstream())?;
    let mut response_id = None;
    for _ in 0..32 {
        let text = match timeout(read, read_event(remote)).await {
            Ok(Ok((text, _))) => text,
            _ if response_id.is_some() => {
                return Err(disconnected(output, response_id.as_deref(), None, write).await);
            }
            _ => return Err(upstream()),
        };
        let (value, done) = event(&text)?;
        let id = value["response"]["id"].as_str().expect("validated id");
        if response_id.get_or_insert_with(|| id.to_string()) != id {
            return Err(upstream());
        }
        timeout(write, output.send(Message::text(value.to_string())))
            .await
            .map_err(|_| upstream())?
            .map_err(|_| upstream())?;
        if done {
            live.tip = response_id.map(|id| paid::Anchor::warmup(id, model));
            live.replay = paid::Replay::warmup(
                req.as_object().expect("warmup object"),
                original.contains_key("store"),
            )?;
            return Ok(());
        }
    }
    Err(upstream())
}
pub(super) struct SessionControl<'a> {
    pub(super) key: &'a str,
    peer: Option<IpAddr>,
    ingress: &'a Ingress,
    admission: super::RequestAdmission,
    model: Option<String>,
    pending_updates: usize,
    manual_audio: bool,
    pub(super) conversation: super::passthrough::Conversation,
}

impl SessionControl<'_> {
    pub(super) fn awaiting_control(&self) -> bool {
        self.pending_updates > 0 || self.conversation.pending()
    }

    pub(super) fn acknowledge(&mut self, event: &Value) -> bool {
        if event["type"] == "session.updated" {
            self.pending_updates = self.pending_updates.saturating_sub(1);
        }
        if matches!(
            event["type"].as_str(),
            Some("session.created" | "session.updated")
        ) {
            let session = &event["session"];
            let nested = session["audio"]["input"].get("turn_detection");
            let legacy = session.get("turn_detection");
            // A provider may start a billable generation automatically on speech.
            // Only an explicit manual mode in its acknowledgement enables appends.
            if nested.is_some() || legacy.is_some() {
                self.manual_audio = nested.into_iter().chain(legacy).all(Value::is_null);
            } else if event["type"] == "session.created" {
                self.manual_audio = false;
            }
        }
        self.conversation.acknowledge(event)
    }

    pub(super) async fn send_control(
        &mut self,
        g: &Gateway,
        live: &mut Live,
        body: serde_json::Map<String, Value>,
        binary: bool,
        held_slot: Option<&str>,
    ) -> Result<()> {
        let command = if body.get("type").and_then(Value::as_str) == Some("session.update") {
            None
        } else {
            if !g.ws.config.paid {
                return Err(invalid());
            }
            Some(self.conversation.command(&body)?)
        };
        let requested_model = if command.is_none() {
            super::passthrough::session_model(&body, g.ws.config.paid)?
        } else {
            None
        };
        let change_model = requested_model.is_some();
        let model = requested_model
            .or(self.model.as_deref())
            .ok_or_else(invalid)?
            .to_owned();
        if matches!(
            &command,
            Some(super::passthrough::ItemCommand::Buffer(
                super::passthrough::audio::BufferCommand::Append(_)
            ))
        ) && !self.manual_audio
        {
            return Err(Error::new(
                400,
                "invalid_request_error",
                "Audio append requires confirmed manual turn detection",
            ));
        }
        let staged = match &command {
            Some(super::passthrough::ItemCommand::Create(_)) => {
                Some(super::passthrough::audit_item(&body["item"]))
            }
            Some(super::passthrough::ItemCommand::Buffer(
                super::passthrough::audio::BufferCommand::Append(_),
            )) => Some(
                serde_json::json!({"type":"message","role":"user","content":[{"type":"input_audio","audio":body["audio"]}]}),
            ),
            _ => None,
        };
        if let Some(item) = staged {
            let auth =
                super::usage::authorize(g, self.key, self.peer, !g.store.8.simple_mode, false)
                    .await?;
            if !self.admission.principal.matches_binding(&auth.row) {
                return Err(super::limit());
            }
            let mut principal = super::super::ingress::ModerationPrincipal::from(&auth.row);
            principal.resolved_platform = Some(live.route.account.platform);
            auth.tx.rollback().await?;
            // A staged message is sent to the provider before the next generate.
            let input = serde_json::Map::from_iter([("input".into(), Value::Array(vec![item]))]);
            principal
                .check(
                    g,
                    "/v1/responses",
                    "subsequent_turn",
                    &model,
                    crate::settings::risk_control::Body::Responses(&input),
                )
                .await?;
        }
        let (fresh, auth) = TurnAdmission {
            require_passthrough: true,
            gateway: g,
            key: self.key,
            peer: self.peer,
            ingress: self.ingress,
            model: &model,
            previous: None,
            first_response: Default::default(),
            failed_accounts: &[],
            before_dial: None,
            refreshed: Default::default(),
            explicit_image: false,
            hosted_image: false,
            paid: true,
        }
        .route(
            Some(&live.route),
            held_slot,
            &mut self.admission,
            &super::super::profit::RequestPricing::now(),
            false,
        )
        .await?;
        if !live.same_connection(&fresh, &g.store.8.openai_ws) {
            return Err(unavailable());
        }
        auth.finish(g).await?;
        let mut update = Value::Object(body);
        if change_model {
            update["session"]["model"] = fresh.account.model.into();
        }
        let text = serde_json::to_string(&update)?;
        let bytes = text.len();
        if let Some(cmd) = &command
            && !self
                .conversation
                .command_fits(cmd, bytes, g.store.8.ws_client_read_limit())
        {
            return Err(invalid());
        }
        let remote = &mut live.native.as_mut().ok_or_else(unavailable)?.remote;
        timeout(
            Duration::from_secs(g.store.8.openai_ws.write_timeout_seconds),
            remote.send(super::passthrough::frame(text, binary)),
        )
        .await
        .map_err(|_| upstream())?
        .map_err(|_| upstream())?;
        if let Some(command) = command {
            self.conversation
                .sent(command, update["item"].take(), bytes);
        } else {
            self.pending_updates = self.pending_updates.saturating_add(1);
            self.model = Some(model);
        }
        Ok(())
    }
}

pub(super) async fn serve(
    ws: WebSocket,
    g: Gateway,
    key: String,
    peer: Option<IpAddr>,
    ingress: Ingress,
    policy: crate::settings::fast_policy::Policy,
    admission: super::RequestAdmission,
) {
    let (mut output, input) = ws.split();
    let mut input = input.peekable();
    let mut diagnostic: Option<Attempt> = None;
    // A rejected first turn keeps its reservation until the replacement is
    // admitted in one transaction or the request definitively ends.
    let mut rejected_claim = None;
    let result: Result<()> = async {
        let evaluate_tier = |selection: &Selection, user: &str, raw: Option<&Value>| {
            let model = &selection.account.model;
            crate::settings::ops::system_logs::access::selected(
                &selection.account.id,
                selection.account.platform,
                model,
                model,
                "/v1/responses",
            );
            policy
                .wire_tier(
                    user,
                    model,
                    raw,
                    selection.group_tiers.forced(model, true),
                    selection.account.oauth.is_some(),
                )
                .map_err(|reason| Error::new(403, "policy_violation", &reason))
        };
        let mut live: Option<Live> = None;
        let mut session = SessionControl {
            key: &key,
            peer,
            ingress: &ingress,
            admission,
            model: None,
            pending_updates: 0,
            manual_audio: false,
            conversation: Default::default(),
        };
        use super::super::recovery::{Action, Budget};
        let mut budget = Budget::default();
        let mut key_slot = None;
        let mut retry_frame = None;
        let mut failed_accounts = Vec::new();
        let mut last_status = None;
        loop {
            if retry_frame.is_none() {
                drop(key_slot.take());
            }
            let ((frame, binary), received, mut pricing) = if let Some(retry) = retry_frame.take() {
                retry
            } else {
                let Some(frame) = next_turn(
                    &mut input,
                    &mut output,
                    &mut session,
                    &mut live,
                    &g.store.8.openai_ws,
                )
                .await?
                else {
                    break;
                };
                budget = Budget::default();
                session.admission.frozen_groups = None;
                session.admission.retry_account = None;
                session.admission.wait_deadline = None;
                failed_accounts.clear();
                last_status = None;
                (
                    frame,
                    std::time::Instant::now(),
                    super::super::profit::RequestPricing::now(),
                )
            };
            let body: serde_json::Map<String, Value> = match serde_json::from_str::<Value>(&frame)
                .map_err(|_| {
                payload_error(live.is_none(), frame.trim().is_empty())
            })? {
                Value::Object(fields) => fields,
                _ if live.is_none() => {
                    return Err(Error::new(
                        400,
                        "ws_missing_model",
                        "model is required in first response.create payload",
                    ));
                }
                _ => return Err(payload_error(false, false)),
            };
            if super::passthrough::control(body.get("type").and_then(Value::as_str))
                && let Some(conn) = live
                    .as_mut()
                    .filter(|c| c.route.account.ws_mode == WsMode::Passthrough)
            {
                session.send_control(&g, conn, body, binary, None).await?;
                continue;
            }
            let mut inherited;
            let normalized = match (body.get("model"), session.model.as_deref()) {
                (None | Some(Value::Null), Some(model)) => Some(model),
                (Some(Value::String(s)), last) if s.trim().is_empty() => last,
                (Some(Value::String(s)), _) if s.trim() != s => Some(s.trim()),
                _ => None,
            };
            if live.is_none()
                && body
                    .get("model")
                    .is_none_or(|v| v.is_null() || v.as_str().is_some_and(|s| s.trim().is_empty()))
            {
                return Err(Error::new(
                    400,
                    "ws_missing_model",
                    "model is required in first response.create payload",
                ));
            }
            if body
                .get("previous_response_id")
                .is_some_and(super::http::message_id)
            {
                return Err(Error::new(
                    400,
                    "ws_invalid_previous_message",
                    "previous_response_id must be a response.id (resp_*), not a message id",
                ));
            }
            let mut auth =
                super::usage::authorize(&g, &key, peer, !g.store.8.simple_mode, false).await?;
            if auth.row.user_id != ingress.user
                || auth.row.id != ingress.key
                || auth.row.group_id != ingress.group
            {
                return Err(super::limit());
            }
            let mut principal = super::super::ingress::ModerationPrincipal::from(&auth.row);
            let remaining = auth.remaining_user_capacity().await?;
            let allows_images = auth.row.allows_images;
            let frame_model = normalized
                .or_else(|| body.get("model").and_then(Value::as_str))
                .map(str::trim)
                .filter(|m| !m.is_empty());
            if let Some(conn) = &live {
                principal.resolved_platform = Some(conn.route.account.platform);
            } else if rejected_claim.is_none()
                && let Some(model) = frame_model
            {
                let mut routed = model.to_owned();
                if let Some(route) =
                    super::super::count::routing::Route::for_key(&auth.row, "responses")?
                    && let Some(target) = route
                        .resolve(&g, &mut auth.tx, model, "responses", None)
                        .await?
                {
                    principal.resolved_platform = Some(target.platform);
                    routed = target.model;
                }
                session.admission.audited_model = Some(routed);
                session.admission.principal.resolved_platform = principal.resolved_platform;
            }
            auth.tx.rollback().await?;
            if let Some(model) = frame_model {
                let model = session
                    .admission
                    .audited_model
                    .as_deref()
                    .filter(|_| live.is_none())
                    .unwrap_or(model);
                if rejected_claim.is_none() {
                    let audit = session
                        .conversation
                        .with_input(&body, super::passthrough::audit_item);
                    principal
                        .check(
                            &g,
                            "/v1/responses",
                            if live.is_none() {
                                "first_turn"
                            } else {
                                "subsequent_turn"
                            },
                            model,
                            crate::settings::risk_control::Body::Responses(
                                audit.as_ref().unwrap_or(&body),
                            ),
                        )
                        .await?;
                }
                if !allows_images && super::image_intent::routed(&body, model) {
                    return Err(super::image_intent::denied());
                }
            }
            // Declarations may reduce to an ordinary text turn. Only the selected
            // account can authorize that reduction, including after the dial.
            let normalized_frame;
            let default_type = normalize_create_type(body.get("type"))?;
            let anchor = paid::inferred_tool_anchor(
                &body,
                live.as_ref()
                    .filter(|conn| conn.route.account.ws_mode != WsMode::Passthrough)
                    .and_then(|conn| conn.tip.as_ref()),
            );
            let inferred_anchor = anchor.is_some();
            let amended = normalized.is_some() || default_type || inferred_anchor;
            let source = if amended {
                inherited = body.clone();
                if let Some(model) = normalized {
                    inherited.insert("model".into(), model.into());
                }
                if let Some(id) = anchor {
                    inherited.insert("previous_response_id".into(), id.into());
                }
                if default_type {
                    inherited.insert("type".into(), "response.create".into());
                }
                &inherited
            } else {
                &body
            };
            let text = if amended {
                normalized_frame = serde_json::to_string(source)?;
                &normalized_frame
            } else {
                &frame
            };
            let lite_body = if super::lite::marked(source) {
                super::tool_schema::Repairs::read(frame.as_bytes(), source).apply(source, "openai")
            } else {
                None
            };
            let session_input = session.conversation.bytes > 0;
            let mut parsed = parse_frame(&g, text, session_input);
            let provisional_lite = parsed.is_err() && super::lite::marked(source);
            let mut normalized_lite;
            let provisional_source = if provisional_lite {
                normalized_lite = lite_body.as_ref().unwrap_or(source).clone();
                super::lite::normalize(&mut normalized_lite).map_err(super::lite::ws_error)?;
                parsed = parse_frame(&g, &serde_json::to_string(&normalized_lite)?, session_input);
                &normalized_lite
            } else {
                source
            };
            let filtered = if parsed.is_err() {
                super::image_intent::filtered_request(provisional_source, None)
                    .map(|b| serde_json::to_string(&b))
                    .transpose()?
            } else {
                None
            };
            let mut turn = match &filtered {
                Some(clean) => parse_frame(&g, clean, session_input)?,
                None => parsed?,
            };
            let model = turn.model.clone();
            let grok_only = turn.requires_grok();
            let permitted = |route: &Selection| {
                (!grok_only || route.account.platform == "grok")
                    && (!provisional_lite || route.account.platform == "openai")
                    && (filtered.is_none()
                        || super::image_intent::strip_for(
                            &route.account,
                            ingress.codex_client,
                            true,
                        ))
            };
            let connected = live.as_ref().map(|conn| conn.route.as_ref());
            if session.admission.openai_session.is_none() {
                session.admission.openai_session = ingress.turn_headers.scheduler_session(
                    &g,
                    &ingress,
                    &frame,
                    session.admission.audited_model.as_deref(),
                );
            }
            let _user_slot = g
                .store
                .2
                .users
                .try_enter_remaining(&ingress.user, remaining)
                .ok_or_else(|| {
                    Error::new(
                        429,
                        "ws_turn_capacity",
                        "too many concurrent requests, please retry later",
                    )
                })?;
            if key_slot.is_none() {
                key_slot = Some(super::super::slots::key(&g, &ingress.key)?);
            }
            let first_id = live
                .is_none()
                .then(|| turn.previous_response_id.clone())
                .flatten();
            let head = first_id
                .as_deref()
                .and_then(|id| g.ws.connections.continuation(&ingress, id));
            if first_id.is_some() && head.is_none() {
                return Err(missing_connection());
            }
            let previous = FirstResponse {
                id: first_id.as_deref(),
                head: head.as_ref(),
                // An input text alone is not proof of a complete prior transcript.
                movable: false,
            };
            let normalized_tools =
                |route: &Selection| -> Result<Option<serde_json::Map<String, Value>>> {
                    let source = if route.account.platform == "openai" {
                        lite_body.as_ref().unwrap_or(source)
                    } else {
                        source
                    };
                    let mut clean = if super::image_intent::strip_for(
                        &route.account,
                        ingress.codex_client,
                        true,
                    ) {
                        super::image_intent::filtered_request(source, None)
                    } else {
                        None
                    };
                    if route.account.platform == "openai" && super::lite::marked(source) {
                        let fields = clean.get_or_insert_with(|| source.clone());
                        super::lite::normalize(fields).map_err(super::lite::ws_error)?;
                    }
                    Ok(clean)
                };
            let use_bridge = |route: &Selection| -> Result<bool> {
                if previous.connection(route)?.is_some() {
                    return Ok(false);
                }
                if route.account.ws_mode == WsMode::HttpBridge {
                    return Ok(true);
                }
                if route.account.ws_mode == WsMode::Passthrough {
                    return Ok(false);
                }
                let Some(threshold) = g.store.8.openai_ws.auto_bridge_threshold() else {
                    return Ok(false);
                };
                if !g.ws.config.paid || route.account.platform != "openai" {
                    return Ok(false);
                }
                let clean = normalized_tools(route)?;
                let fields = clean.as_ref().unwrap_or(source);
                let raw_tier = fields.get("service_tier");
                let tier = policy
                    .wire_tier(
                        &ingress.user,
                        &route.account.model,
                        raw_tier,
                        route.group_tiers.forced(&route.account.model, true),
                        route.account.oauth.is_some(),
                    )
                    .map_err(|reason| Error::new(403, "policy_violation", &reason))?;
                let len = super::http_bridge::first_payload_bytes(
                    &frame,
                    &body,
                    fields,
                    clean.is_some(),
                    previous.movable,
                    route,
                    tier,
                )?;
                Ok(len >= threshold)
            };
            let mut turn_admission = TurnAdmission {
                require_passthrough: turn.requires_passthrough(),
                refreshed: Default::default(),
                gateway: &g,
                key: &key,
                peer,
                model: &model,
                ingress: &ingress,
                first_response: previous,
                previous: rejected_claim.as_deref(),
                failed_accounts: &failed_accounts,
                before_dial: None,
                explicit_image: super::image_intent::explicit(source),
                hosted_image: super::image_intent::hosted(source).is_some(),
                paid: !turn.empty_warmup,
            };
            let established_metered = live.as_ref().is_some_and(|conn| {
                conn.native.is_none()
                    || g.ws.config.paid && conn.route.account.ws_mode == WsMode::Passthrough
            });
            let (mut selection, mut auth) = turn_admission
                .route(
                    connected,
                    None,
                    &mut session.admission,
                    &pricing,
                    established_metered,
                )
                .await?;
            if live.is_none()
                && turn.empty_warmup
                && rejected_claim.is_none()
                && (use_bridge(&selection)?
                    || g.ws.config.paid && selection.account.ws_mode == WsMode::Passthrough)
            {
                // The bridge may generate output for a warmup, and the direct relay
                // observes actual terminal usage. Both need a price before dispatch.
                auth.tx.rollback().await?;
                drop(selection.account.scheduled_slot.take());
                (selection, auth) = turn_admission
                    .route(connected, None, &mut session.admission, &pricing, true)
                    .await?;
            }
            if !permitted(&selection) {
                return Err(invalid());
            }
            let bridge = match &live {
                Some(conn) => conn.native.is_none(),
                None => use_bridge(&selection)?,
            };
            let metered = !turn.empty_warmup
                || bridge
                || g.ws.config.paid && selection.account.ws_mode == WsMode::Passthrough;
            if metered && diagnostic.is_none() {
                diagnostic = Some(Attempt::responses(&auth.row, peer, &model));
            }
            let mut tier =
                evaluate_tier(&selection, &auth.row.user_id, turn.service_tier.as_ref())?;
            let recheck = live.is_none() || metered || selection.profit_gate.is_some();
            if recheck {
                auth.tx.rollback().await?;
            } else {
                auth.finish(&g).await?;
            }
            let account_slot = match turn_admission.account_slot(&mut selection.account).await {
                Ok(slot) => slot,
                Err(e) if e.1 == "ws_turn_capacity" && recheck => {
                    let id = &selection.account.id;
                    let config = g.store.8.account_wait.for_account(
                        selection
                            .account
                            .session_bound
                            .then(|| g.store.2.accounts.occupancy_for(id).waiting),
                    );
                    let at = tokio::time::Instant::now() + config.timeout;
                    let deadline = *session.admission.wait_deadline.get_or_insert(at);
                    let wait = async {
                        let slot = g
                            .store
                            .2
                            .accounts
                            .acquire_account(
                                &g.store.0,
                                id,
                                selection.account.concurrency,
                                config.max_waiting,
                                deadline,
                            )
                            .await
                            .map_err(|e| match e {
                                crate::load::WaitError::Storage(e) => Error::from(e),
                                _ => account_busy(),
                            })?;
                        let mut db = g.store.0.acquire().await?;
                        Ok(slot.openai_owner(&mut db, &ingress.key).await?)
                    };
                    let Some(slot) = while_connected(&mut input, false, wait).await? else {
                        break;
                    };
                    slot
                }
                Err(e) => return Err(e),
            };
            match &mut live {
                Some(conn)
                    if conn.same_connection(&selection, &g.store.8.openai_ws)
                        && (selection.account.platform == "grok"
                            || turn.previous_response_id.is_none()
                            || conn.same_models(&selection)) =>
                {
                    conn.route = selection.into();
                }
                Some(_) => return Err(unavailable()),
                None => {
                    let Some(conn) = while_connected(
                        &mut input,
                        g.ws.config.paid
                            && !bridge
                            && selection.account.ws_mode == WsMode::Passthrough,
                        connect(&g, selection, &ingress, previous, bridge),
                    )
                    .await?
                    else {
                        break;
                    };
                    live = Some(conn);
                }
            };
            let (admitted, _account_slot) = if recheck {
                let Some((auth, slot)) = while_connected(
                    &mut input,
                    g.ws.config.paid
                        && live.as_ref().is_some_and(|conn| {
                            conn.native.is_some()
                                && conn.route.account.ws_mode == WsMode::Passthrough
                        }),
                    turn_admission.recheck(
                        &mut live,
                        account_slot,
                        &mut session.admission,
                        &mut pricing,
                        &use_bridge,
                    ),
                )
                .await?
                else {
                    break;
                };
                (Some(auth), slot)
            } else {
                (None, account_slot)
            };
            let conn = live.as_mut().expect("upstream connected");
            let rebuilt =
                previous.movable && conn.tip.is_none() && conn.route.account.platform == "openai";
            if !permitted(&conn.route) {
                return Err(invalid());
            }
            if !turn.empty_warmup
                || conn.native.is_none()
                || g.ws.config.paid && conn.route.account.ws_mode == WsMode::Passthrough
            {
                let mut auth = admitted.expect("paid turn admitted");
                let fresh = &conn.route;
                diagnostic
                    .get_or_insert_with(|| Attempt::responses(&auth.row, peer, &model))
                    .http_platform = Some(fresh.account.platform.to_owned());
                let mut original = turn.payload(&turn.model);
                if turn.is_warmup() {
                    original.insert("generate".into(), false.into());
                }
                if inferred_anchor || rebuilt {
                    original.remove("previous_response_id");
                }
                if !turn.empty_warmup
                    && let Some(fields) = normalized_tools(fresh)?
                {
                    turn = paid::Turn::parse(&serde_json::to_string(&fields)?, session_input)?;
                }
                turn.service_tier =
                    evaluate_tier(fresh, &auth.row.user_id, turn.service_tier.as_ref())?;
                if let Err(reason) = turn.apply_reasoning(fresh) {
                    auth.tx.rollback().await?;
                    let frame = axum::extract::ws::CloseFrame {
                        code: axum::extract::ws::close_code::POLICY,
                        reason: reason.into(),
                    };
                    let _ = timeout(
                        Duration::from_secs(2),
                        output.send(Message::Close(Some(frame))),
                    )
                    .await;
                    break;
                }
                if conn.native.is_none() {
                    let session = conn.encrypted_session.get_or_insert_with(|| {
                        ingress.turn_headers.encrypted_session(
                            &ingress.key,
                            fresh.billing_group.as_deref(),
                            &model,
                            &body,
                            fresh.account.platform == "grok",
                        )
                    });
                    if let Some(known) = g.ws.history.known(session, g.store.8.session_ttl()) {
                        conn.replay.strip_encrypted(&mut turn, &known)?;
                    }
                }
                if let Some(mode) = fresh.account.request_integrity {
                    super::integrity::fields(mode, &body, &turn.payload(&fresh.account.model))?;
                }
                // Check the account's transformations against the client's fields
                // before detaching the history ID for this new conversation.
                if rebuilt {
                    turn.previous_response_id = None;
                }
                if conn.native.is_none() {
                    conn.replay
                        .prepare_bridge(&mut turn, g.store.8.ws_client_read_limit())?;
                } else if fresh.account.ws_mode != WsMode::Passthrough {
                    conn.replay.prepare(
                        &mut turn,
                        &fresh.account.model,
                        conn.tip.as_ref(),
                        conn.first,
                    )?;
                }
                let mut anchor = conn.tip.as_ref();
                let historical;
                if let Some(id) = turn.previous_response_id.as_deref()
                    && anchor.is_some_and(|latest| latest.id != id)
                {
                    historical =
                        g.ws.connections
                            .continuation(&ingress, id)
                            .ok_or_else(missing_connection)?;
                    if !conn
                        .native
                        .as_ref()
                        .and_then(|n| n.slot.as_ref())
                        .is_some_and(|slot| slot.owns(&historical))
                        || !historical.accepts(fresh)
                    {
                        return Err(missing_connection());
                    }
                    anchor = Some(&historical.anchor);
                }
                let dispatch = session.conversation.sequence;
                let prior_input = turn.context(anchor, &session.conversation)?;
                let receipt = session.conversation.with_input(&original, Value::clone);
                if fresh.account.platform == "grok" && conn.grok_seed.is_none() {
                    conn.grok_seed = Some(super::http::grok::ws_seed(
                        &body,
                        &ingress.turn_headers.grok_headers,
                    )?);
                }
                let seed = conn
                    .grok_seed
                    .as_ref()
                    .filter(|_| fresh.account.platform == "grok");
                let mut turn = turn.prepare(
                    &fresh.account,
                    conn.native.is_none(),
                    seed,
                    &ingress.turn_headers.grok_headers,
                    &ingress.key,
                )?;
                if fresh.account.ws_mode == WsMode::Passthrough {
                    turn.keep_client_fields(&body, binary && !conn.first);
                }
                let claim = turn
                    .claim(
                        &g,
                        &mut auth,
                        fresh,
                        prior_input,
                        (
                            receipt.as_ref().unwrap_or(&original),
                            rejected_claim.as_deref(),
                        ),
                        &pricing,
                    )
                    .await?;
                auth.finish(&g).await?;
                conn.replenish(&g);
                // The replacement now owns this receipt. A later transport
                // failure may have reached the provider and must retain it.
                rejected_claim = None;
                if conn.first && conn.native.is_none() && conn.route.account.platform == "openai" {
                    conn.turn_state = g.ws.turn_states.begin(
                        &ingress,
                        &conn.route,
                        &body,
                        &key,
                        g.store.8.session_ttl(),
                        failed_accounts.is_empty(),
                    );
                }
                let attempt = diagnostic.as_ref().expect("identified paid turn");
                if conn.route.account.ws_mode == WsMode::Passthrough && session.model.is_none() {
                    session.model = Some(model.clone());
                }
                let metric = g.realtime.begin();
                let forwarded = paid::forward(
                    &g,
                    conn,
                    (&mut input, &mut output),
                    turn,
                    received,
                    claim,
                    (attempt, &mut session),
                )
                .await?;
                metric.finish(matches!(&forwarded, paid::Forward::Next));
                match forwarded {
                    paid::Forward::End => break,
                    paid::Forward::Next => {
                        drop(key_slot.take());
                        session.conversation.last_dispatch = dispatch;
                        if let Some(status) = last_status {
                            attempt.recovered(&g.store, 200, status).await;
                        }
                    }
                    paid::Forward::Retry(claim, status, advice) => {
                        rejected_claim = Some(claim);
                        if previous.id.is_some() || !conn.first && conn.tip.is_some() {
                            return Err(missing_connection());
                        }
                        let id = conn.route.account.id.clone();
                        let action = budget.next(&g.store.8.openai_gateway, &id, advice, 0);
                        drop(live.take());
                        drop(_account_slot);
                        drop(_user_slot);
                        last_status = Some(status);
                        match action {
                            Action::Return => {
                                return Err(Error::new(
                                    status,
                                    "upstream_error",
                                    "Upstream request rejected",
                                )
                                .with_upstream_status(status));
                            }
                            Action::Rotate => {
                                session.admission.retry_account = None;
                                failed_accounts.push(id);
                                attempt.observe_switch();
                            }
                            Action::Wait(delay) => {
                                session.admission.retry_account = Some(id);
                                if while_connected(&mut input, false, async {
                                    tokio::time::sleep(delay).await;
                                    Ok(())
                                })
                                .await?
                                .is_none()
                                {
                                    break;
                                }
                            }
                        }
                        retry_frame = Some(((frame, binary), received, pricing));
                        continue;
                    }
                }
                if session.model.is_none() || conn.route.account.ws_mode != WsMode::Passthrough {
                    session.model = Some(model);
                }
                diagnostic = None;
                continue;
            }
            if let Some(auth) = admitted {
                tier = evaluate_tier(&conn.route, &auth.row.user_id, turn.service_tier.as_ref())?;
                auth.finish(&g).await?;
            }
            if let Some(claim) = rejected_claim.take() {
                // A rejected bridge warmup can retry on a native, non-generating socket.
                claim.discard_rejected(&g.store).await?;
            }
            conn.replenish(&g);
            conn.tip = None;
            conn.replay = Default::default();
            let result = while_connected(
                &mut input,
                false,
                exchange(conn, &mut output, &model, tier, &body, &g.store.8.openai_ws),
            )
            .await?;
            if result.is_none() {
                break;
            }
            if let (Some(status), Some(attempt)) = (last_status, &diagnostic) {
                attempt.recovered(&g.store, 200, status).await;
            }
            diagnostic = None;
            session.model = Some(model);
        }
        Ok(())
    }
    .await;
    let result = if let Some(claim) = rejected_claim {
        claim.discard_rejected(&g.store).await.and(result)
    } else {
        result
    };
    drop(ingress);
    if let (Some(a), Err(e)) = (diagnostic, &result) {
        a.failed(&g.store, e).await;
    }
    finish_socket(&mut output, result).await;
}

pub(super) async fn finish_socket(output: &mut Out, result: Result<()>) {
    let _ = timeout(Duration::from_secs(2), async {
        if let Err(e) = result {
            if e.1=="ws_missing_connection"{
                output.send(Message::text(json!({"type":"error","status":400,"error":{"type":"invalid_request_error","code":"previous_response_not_found","message":"Resend the full conversation without previous_response_id."}}).to_string())).await?;
            }
            if matches!(e.1,"ws_billing_window"|"ws_handshake_rejected"|"ws_missing_first_frame"|"ws_missing_connection"|"ws_invalid_payload"|"ws_missing_model"|"ws_invalid_lite"|"ws_reasoning_policy"|"ws_invalid_previous_message"|"MODE1_LOSSY_TRANSFORM")
                || e.1 == "permission_error" && e.2 == super::image_intent::DENIED
            {
                return output
                    .send(Message::Close(Some(axum::extract::ws::CloseFrame {
                        code: axum::extract::ws::close_code::POLICY,
                        reason: e.2.into(),
                    })))
                    .await;
            }
            if e.1 == "ws_upstream_disconnected" {
                return output.send(Message::Close(Some(axum::extract::ws::CloseFrame {
                    code: axum::extract::ws::close_code::ERROR, reason: e.2.into(),
                }))).await;
            }
            if e.1 == "ws_relay_timeout" {
                return output.send(Message::Close(Some(axum::extract::ws::CloseFrame {
                    code: axum::extract::ws::close_code::AWAY, reason: e.2.into(),
                }))).await;
            }
            if e.1 == "ws_idle_timeout" {
                return output.send(Message::Close(Some(axum::extract::ws::CloseFrame {
                    code: axum::extract::ws::close_code::NORMAL, reason:e.2.into(),
                }))).await;
            }
            if matches!(e.1, "ws_turn_capacity" | "ws_upstream_unavailable" | "ws_dial_timeout") {
                return output.send(Message::Close(Some(axum::extract::ws::CloseFrame {
                    code: axum::extract::ws::close_code::AGAIN, reason: e.2.into(),
                }))).await;
            }
            if e.1 == "channel_no_account" {
                return output
                    .send(Message::Close(Some(axum::extract::ws::CloseFrame {
                        code: axum::extract::ws::close_code::AGAIN,
                        reason: "no available account".into(),
                    })))
                    .await;
            }
            if matches!(e.1,"prompt_guard_blocked"|"prompt_guard_unavailable"|"prompt_guard_invalid_response"){
                let frame=json!({"event_id":"evt_prompt_guard_rejected","type":"error","error":{"type":"invalid_request_error","code":e.1,"message":e.2}});
                output.send(Message::text(frame.to_string())).await?;
                return output.send(Message::Close(Some(axum::extract::ws::CloseFrame{
                    code: if e.0==403 {4403} else {axum::extract::ws::close_code::AGAIN},
                    reason:e.1.into(),
                }))).await;
            }
            if matches!(e.1, "policy_violation" | "content_policy_violation") {
                let id = if e.1 == "content_policy_violation" {
                    "evt_content_moderation_blocked".to_owned()
                } else {
                    format!("evt_{}", uuid::Uuid::new_v4().simple())
                };
                let msg = json!({
                    "type": "error",
                    "event_id": id,
                    "error": {"type": "invalid_request_error", "code": e.1, "message": e.2}
                });
                output.send(Message::text(msg.to_string())).await?;
                let end = e.2.floor_char_boundary(123);
                let close = axum::extract::ws::CloseFrame {
                    code: axum::extract::ws::close_code::POLICY,
                    reason: e.2[..end].to_owned().into(),
                };
                return output.send(Message::Close(Some(close))).await;
            }
            let msg = json!({"type":"error","status":e.0,"error":e.websocket_error()});
            output.send(Message::text(msg.to_string())).await?;
        }
        output.send(Message::Close(None)).await
    })
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_empty_non_generating_requests_and_safe_events() {
        let base = json!({"type":"response.create","model":"test","generate":false});
        assert!(warmup(&base.to_string()).is_ok());
        for (k, v) in [
            ("input", json!(["hi"])),
            ("store", json!(true)),
            ("generate", json!(true)),
            ("tools", json!([])),
            ("previous_response_id", json!("id")),
        ] {
            let mut b = base.clone();
            b[k] = v;
            assert!(warmup(&b.to_string()).is_err());
        }
        assert!(event(r#"{"type":"error","error":{"message":"secret"}}"#).is_err());
        let mut e = json!({"type":"response.completed","response":{"id":"resp_test","status":"completed","output":[],"usage":{"input_tokens":1},"metadata":"secret"}});
        assert!(event(&e.to_string()).is_err());
        e["response"]["usage"] = Value::Null;
        assert!(
            !event(&e.to_string())
                .ok()
                .unwrap()
                .0
                .to_string()
                .contains("secret")
        );
    }
}
