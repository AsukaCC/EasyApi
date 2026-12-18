//! A session owns its upstream socket; warming and metered text turns have separate gates.
mod astra;
mod effort;
pub(super) mod http;
pub(super) mod http_bridge;
pub(super) mod image_intent;
pub(super) mod input_tokens;
mod integrity;
mod lite;
mod paid;
mod passthrough;
mod pool;
mod progress;
mod raw_fields;
mod schedule;
mod signals;
pub(in crate::personal_keys::gateway) mod tool_schema;
mod turn_state;
pub(super) use signals::capacity_message;
mod text_usage;
pub(super) use text_usage::image_usage;
mod wire;
use super::{Error, Gateway, Result, Tariff, eligibility, messages, usage};
use crate::{
    accounts::{
        dispatch,
        openai_ws::{self, Account},
        scheduling_pool::Pool as AccountPool,
        scheduling_threshold,
    },
    auth::scoped::{AdminCredential, ScopedPermission},
};
use axum::{
    Json,
    extract::{FromRequestParts, Request, State, ws::WebSocketUpgrade},
    http::{HeaderMap, header},
    response::{IntoResponse, Response},
};
use pool::Ingress;
pub(super) use pool::Pool;
use serde_json::{Value, json};
use std::net::IpAddr;
use std::ops::ControlFlow;

fn timestamp() -> i64 {
    chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp()
}

// Both HTTP SSE and WS-to-HTTP bridge clients expect a timestamp on Response
// objects. Learn the first positive upstream time, or fix the fallback on first use.
fn missing_created_at(stream_time: &mut Option<i64>, kind: &str, response: &Value) -> Option<i64> {
    if !kind.starts_with("response.") || !response.is_object() {
        return None;
    }
    let value = &response["created_at"];
    if value.is_null() {
        return Some(*stream_time.get_or_insert_with(timestamp));
    }
    if stream_time.is_none() {
        *stream_time = value.as_i64().filter(|t| *t > 0);
    }
    None
}

#[derive(Clone)]
pub struct OpenAiWsConfig {
    enabled: bool,
    paid: bool,
    max: Option<usize>,
    origin: String,
    explicit_origin: bool,
}
impl OpenAiWsConfig {
    pub fn new(enabled: bool, max: usize, origin: Option<&str>) -> anyhow::Result<Self> {
        anyhow::ensure!((1..=65536).contains(&max), "invalid WS pool capacity");
        let mut config = Self::from_deployment(enabled, origin)?;
        config.max = Some(max);
        Ok(config)
    }
    pub fn from_deployment(enabled: bool, origin: Option<&str>) -> anyhow::Result<Self> {
        let explicit_origin = origin.is_some();
        let raw = origin.unwrap_or("https://api.openai.com");
        let url = reqwest::Url::parse(raw).map_err(|_| anyhow::anyhow!("invalid WS origin"))?;
        let origin = url.origin().ascii_serialization();
        let local = url
            .host_str()
            .and_then(|s| s.trim_matches(['[', ']']).parse::<IpAddr>().ok())
            .is_some_and(|ip| ip.is_loopback());
        anyhow::ensure!(
            (raw == origin || raw.strip_suffix('/') == Some(&origin))
                && (url.scheme() == "https" || url.scheme() == "http" && local),
            "expected exact HTTPS origin or literal loopback HTTP origin"
        );
        Ok(Self {
            enabled,
            paid: false,
            max: None,
            origin,
            explicit_origin,
        })
    }
    pub(super) fn http_origin(&self) -> Option<&str> {
        self.explicit_origin.then_some(self.origin.as_str())
    }
    pub(super) fn enabled(&self) -> bool {
        self.enabled || self.paid
    }
    pub fn with_paid_text(mut self, enabled: bool) -> Self {
        self.paid = enabled;
        self
    }
}
impl Default for OpenAiWsConfig {
    fn default() -> Self {
        Self::from_deployment(false, None).expect("constant WS settings")
    }
}

pub(super) async fn dashboard(
    State(g): State<Gateway>,
    actor: AdminCredential,
) -> std::result::Result<Response, crate::auth::Error> {
    actor
        .actor_on(
            &mut *g.store.0.acquire().await?,
            ScopedPermission::DashboardRead,
        )
        .await?;
    let (open, max) = g.ws.metrics();
    let (active, rpm, ms, errors) = g.realtime.snapshot();
    Ok(([(header::CACHE_CONTROL,"private, no-store")],Json(json!({"code":0,"message":"success","data":{"active_requests":active,"requests_per_minute":rpm,"average_response_time":ms,"error_rate":errors,"ws_pool_connections":open,"ws_pool_max_connections":max}}))).into_response())
}
fn unavailable() -> Error {
    Error::new(503, "api_error", "WebSocket route unavailable")
}
fn invalid() -> Error {
    Error::new(
        400,
        "invalid_request_error",
        "Unsupported Responses WebSocket request",
    )
}
fn limit() -> Error {
    Error::new(
        429,
        "rate_limit_exceeded",
        "WebSocket concurrency limit reached",
    )
}
fn origin_ok(h: &HeaderMap) -> bool {
    let mut all = h.get_all(header::ORIGIN).iter();
    let Some(raw) = all.next() else { return true };
    let Some(host) = h.get(header::HOST).and_then(|v| v.to_str().ok()) else {
        return false;
    };
    all.next().is_none()
        && raw
            .to_str()
            .ok()
            .and_then(|s| {
                s.strip_prefix("https://")
                    .or_else(|| s.strip_prefix("http://"))
            })
            .is_some_and(|v| v.eq_ignore_ascii_case(host))
}
pub(super) async fn ingress(State(g): State<Gateway>, req: Request) -> Result<Response> {
    let (mut p, _) = req.into_parts();
    let (key, peer, mut auth) = g.authenticate(&p, !g.store.8.simple_mode, None).await?;
    let key = key.to_owned();
    let user = auth.row.user_id.clone();
    let id = auth.row.id.clone();
    let group = auth.row.group_id.clone();
    let principal = super::ingress::ModerationPrincipal::from(&auth.row);
    if !eligibility::dispatch_ready(&mut auth).await? {
        return Err(unavailable());
    }
    let policy = crate::settings::fast_policy::Policy::load(&mut auth.tx).await?;
    auth.finish(&g).await?;
    if !origin_ok(&p.headers) {
        return Err(Error::new(
            403,
            "permission_error",
            "Cross-origin WebSocket denied",
        ));
    }
    let ws = WebSocketUpgrade::from_request_parts(&mut p, &g)
        .await
        .map_err(|_| Error::new(426, "invalid_request_error", "WebSocket upgrade required"))?;
    let codex_client = g.store.8.force_codex_cli || http::codex_dialect(&p.headers);
    let lease =
        g.ws.admit(
            user,
            id,
            group,
            g.store
                .8
                .openai_ws
                .max_ingress_connections_per_api_key
                .unwrap_or(64),
            codex_client,
            turn_state::Handshake::read(&p.headers),
        )
        .ok_or_else(|| {
            let mut error = Error::new(
                429,
                "rate_limit_error",
                "Too many open WebSocket connections, please retry later",
            );
            error.3 = Some(Box::new(axum::http::HeaderValue::from_static("5")));
            error
        })?;
    use crate::settings::ops::system_logs::access::{Context, UpgradeLifetime};
    let access = Context::current();
    let log_lifetime = p.extensions.get::<UpgradeLifetime>().cloned();
    let read_limit = g.store.8.ws_client_read_limit();
    Ok(ws
        .max_frame_size(read_limit)
        .max_message_size(read_limit)
        .on_upgrade(move |socket| async move {
            let _log = log_lifetime;
            access
                .run(wire::serve(
                    socket,
                    g,
                    key,
                    peer,
                    lease,
                    policy,
                    principal.into(),
                ))
                .await
        }))
}
struct Selection {
    billing_group: Option<String>,
    ranked_price: Option<super::profit::UserPrice>,
    profit_gate: Option<crate::accounts::profit_control::Gate>,
    account_pool: AccountPool,
    price_catalog: std::sync::Arc<crate::model_channels::Catalog>,
    first_ws_turn: bool,
    channel: Option<std::sync::Arc<crate::model_channels::BillingChannel>>,
    quote_model: Option<String>,
    missing_price: bool,
    group_long_context: bool,
    group_tiers: usage::GroupTiers,
    messages_selection_model: Option<String>,
    reasoning: crate::groups::ReasoningPolicy,
    account: Account,
    channel_model: Option<String>,
    forwarded_model: Option<String>,
}
impl Selection {
    fn account_long_context(&self) -> bool {
        let subscription_exempt = self.account.oauth.is_some()
            && crate::accounts::model_names::gpt61_profile(&self.account.model).is_some();
        self.account.long_context_billing && !subscription_exempt
    }
    fn billing_tariff(&self) -> Option<Tariff> {
        if crate::accounts::is_cn_or_opencode(self.account.platform)
            && Tariff::responses(&self.account.model).is_none()
        {
            return Some(Tariff::ProviderText);
        }
        Tariff::responses(
            self.account
                .billing_model
                .as_deref()
                .unwrap_or(&self.account.model),
        )
        .map(|t| t.with_long_context(self.group_long_context && self.account_long_context()))
    }
}

use super::openai_session::Session;

// A client HTTP request or WebSocket connection owns one RPM admission.
struct RequestAdmission {
    credits: scheduling_threshold::CreditPass,
    openai_session: Option<Session>,
    retry_account: Option<String>,
    wait_deadline: Option<tokio::time::Instant>,
    frozen_groups: Option<(String, Option<String>, Option<String>)>,
    audited_model: Option<String>,
    messages_platform: Option<String>,
    principal: super::ingress::ModerationPrincipal,
    checked: bool,
}

impl From<super::ingress::ModerationPrincipal> for RequestAdmission {
    fn from(principal: super::ingress::ModerationPrincipal) -> Self {
        Self {
            principal,
            openai_session: None,
            retry_account: None,
            wait_deadline: None,
            frozen_groups: None,
            messages_platform: None,
            audited_model: None,
            checked: false,
            credits: Default::default(),
        }
    }
}

impl RequestAdmission {
    async fn check(
        &mut self,
        g: &Gateway,
        auth: &mut usage::Authorized,
        platform: &str,
        simple: bool,
        socket: bool,
    ) -> Result<Option<Restart>> {
        if !self.principal.matches_binding(&auth.row) {
            return Err(Error::new(
                409,
                "request_conflict",
                "API key routing changed during admission",
            ));
        }
        if simple {
            eligibility::simple_windows(g, auth).map_err(|error| {
                if socket && error.0 == 429 {
                    Error::new(429, "ws_billing_window", "billing check failed")
                } else {
                    error
                }
            })?;
            return Ok(None);
        }
        let result =
            eligibility::evaluate(auth, g.dispatch.reserve, platform, g.zone, !self.checked)
                .await?;
        self.checked = true;
        Ok(result.pending_commit().map(Restart::Rpm))
    }
}

enum Restart {
    Credits(scheduling_threshold::CreditBatch),
    Rpm(Result<()>),
    Threshold(&'static str, AccountPool),
}

impl Restart {
    async fn apply(self, g: &Gateway, auth: usage::Authorized) -> Result<()> {
        match self {
            Self::Credits(batch) => {
                auth.tx.rollback().await?;
                batch.refresh(&g.store).await;
                Ok(())
            }
            Self::Rpm(result) => {
                auth.tx.commit().await?;
                result
            }
            Self::Threshold(platform, pool) => {
                auth.tx.rollback().await?;
                scheduling_threshold::write(&g.store, &pool, platform)
                    .await
                    .map_err(|_| Error::storage())?
                    .commit()
                    .await?;
                Ok(())
            }
        }
    }
}

enum Turn<'a> {
    Socket {
        require_passthrough: bool,
        ingress: &'a Ingress,
        previous: Option<&'a messages::Claim>,
        excluded: &'a [String],
        connected: Option<&'a str>,
        billing_group: Option<&'a str>,
        before_dial: Option<&'a Selection>,
        continuation: Option<&'a str>,
        first_response: wire::FirstResponse<'a>,
        held_slot: Option<&'a str>,
        explicit_image: bool,
        hosted_image: bool,
    },
    Http {
        held_slot: Option<&'a str>,
        previous: Option<&'a messages::Claim>,
        excluded: &'a [String],
        compact: bool,
        responses_bridge: bool,
        explicit_image: bool,
        hosted_size: Option<&'a str>,
        inbound: http::Inbound,
        last: &'a mut Option<Error>,
    },
}

async fn channel_selection_error(
    g: &Gateway,
    auth: &mut usage::Authorized,
    turn: Turn<'_>,
    pool: &AccountPool,
    model: &str,
    display_model: &str,
    platform: &str,
) -> Error {
    let Turn::Http { last, .. } = turn else {
        return Error::new(503, "channel_no_account", "no available account");
    };
    if let Some(error) = last.take() {
        return error;
    }
    let fallback = Error::new(503, "api_error", "Service temporarily unavailable");
    if auth.row.group_id.is_none() && !g.store.8.simple_mode {
        return fallback;
    }
    let diagnosis = crate::accounts::availability::diagnose(
        &mut auth.tx,
        &g.store.1,
        pool,
        platform,
        model,
        None,
    )
    .await;
    if diagnosis.unsupported {
        Error::model_not_found(display_model)
    } else {
        fallback.with_cooldown(&diagnosis, g)
    }
}

async fn select_turn(
    g: &Gateway,
    auth: &mut usage::Authorized,
    model: &str,
    turn: Turn<'_>,
    admission: &mut RequestAdmission,
    paid: bool,
    pricing: &super::profit::RequestPricing,
) -> Result<ControlFlow<Selection, Restart>> {
    let socket = matches!(turn, Turn::Socket { .. });
    let scope = (
        auth.row.id.clone(),
        auth.row.group_id.clone(),
        auth.row.ordered_groups.clone(),
    );
    if admission.frozen_groups.get_or_insert_with(|| scope.clone()) != &scope {
        return Err(Error::new(
            409,
            "request_conflict",
            "Key routing scope changed during the request",
        ));
    }
    let explicit_image = matches!(
        turn,
        Turn::Http {
            explicit_image: true,
            ..
        } | Turn::Socket {
            explicit_image: true,
            ..
        }
    ) || socket && image_intent::image_model(model);
    if explicit_image && !auth.row.allows_images {
        return Err(image_intent::denied());
    }
    let chat = matches!(
        turn,
        Turn::Http {
            inbound: http::Inbound::Chat,
            ..
        }
    );
    let systemone = matches!(
        turn,
        Turn::Http {
            inbound: http::Inbound::SystemOne,
            ..
        }
    );
    let embeddings = matches!(
        turn,
        Turn::Http {
            inbound: http::Inbound::Embeddings,
            ..
        }
    );
    let search = matches!(
        turn,
        Turn::Http {
            inbound: http::Inbound::AlphaSearch,
            ..
        }
    );
    let messages_ingress = matches!(
        turn,
        Turn::Http {
            inbound: http::Inbound::Messages,
            ..
        }
    );
    let responses_http = matches!(
        turn,
        Turn::Http {
            inbound: http::Inbound::Responses,
            ..
        }
    );
    let group_scheduled =
        socket || matches!(turn, Turn::Http { inbound, .. } if inbound.uses_group_scheduler());
    let simple = g.store.8.simple_mode
        && (socket
            || matches!(turn, Turn::Http { inbound, .. } if inbound.supports_simple_billing()));
    let first_ws_turn = matches!(
        turn,
        Turn::Socket {
            connected: None,
            ..
        }
    );
    let unavailable = if socket {
        unavailable
    } else {
        http::unavailable
    };
    let invalid = if socket { invalid } else { http::unavailable };
    if let Turn::Socket { ingress, .. } = turn
        && (auth.row.id != ingress.key
            || auth.row.group_id != ingress.group
            || auth.row.user_id != ingress.user
            || i64::from(g.store.2.users.get(&ingress.user))
                > auth.remaining_user_capacity().await?)
    {
        return Err(limit());
    }
    let platform = auth.row.group_platform.clone().unwrap_or_default();
    let grok_search = if let Turn::Http {
        inbound: http::Inbound::GrokSearch(kind),
        ..
    } = &turn
    {
        kind.require_group(&platform)?;
        true
    } else {
        false
    };
    let voices = matches!(
        turn,
        Turn::Http {
            inbound: http::Inbound::VoiceHttp,
            ..
        }
    );
    if voices && platform != "grok" {
        return Err(Error::new(
            404,
            "not_found_error",
            "Voice API is not supported for this platform",
        ));
    }
    let standalone = if systemone {
        Some(openai_ws::Standalone::SystemOne)
    } else if voices {
        Some(openai_ws::Standalone::VoiceHttp)
    } else if search {
        Some(openai_ws::Standalone::AlphaSearch)
    } else if embeddings {
        Some(openai_ws::Standalone::Embeddings)
    } else {
        grok_search.then_some(openai_ws::Standalone::GrokSearch)
    };
    if search {
        http::alpha_search::require_openai(&platform)?;
    }
    if systemone && !matches!(platform.as_str(), "typesafe") {
        return Err(http::systemone::platform_error());
    }
    let responses_bridge = matches!(
        turn,
        Turn::Http {
            responses_bridge: true,
            ..
        }
    );
    let provider_http = matches!(turn, Turn::Http { compact: false, .. });
    let transport_platform = |name: &str| match name {
        "typesafe" if systemone => Some("typesafe"),
        "openai" => Some("openai"),
        "kimi" if provider_http => Some("kimi"),
        "zhipu" if messages_ingress || chat || responses_bridge => Some("zhipu"),
        "minimax" if provider_http => Some("minimax"),
        "grok" if matches!(turn, Turn::Http { .. }) || socket && g.ws.config.paid => Some("grok"),
        "deepseek" if provider_http => Some("deepseek"),
        "opencode_go" if provider_http => Some("opencode_go"),
        _ => None,
    };
    if messages_ingress && auth.row.group_id.is_none() {
        return Err(unavailable());
    }
    let mut selected_platform = "openai";
    let forwarded_model = if voices {
        None
    } else {
        auth.row.forwarded_model(model)?
    };
    let effective = forwarded_model.as_deref().unwrap_or(model);
    let bindings = if group_scheduled {
        auth.row.bound_groups()?
    } else {
        Vec::new()
    };
    let bound_count = bindings.len();
    // Responses, Chat, OpenAI search, embeddings and OpenAI Messages rank even a single binding, which can differ from
    // the primary group on an imported key. Platform detection is multi-group only.
    let ranked = if socket
        || responses_http
        || chat
        || embeddings
        || search
        || admission.messages_platform.as_deref() == Some("openai")
    {
        bound_count > 0
    } else {
        bound_count > 1
    };
    let inbound_platform = platform.as_str();
    if search && admission.principal.resolved_platform != Some(inbound_platform) {
        return Err(Error::new(
            409,
            "request_conflict",
            "Search quota platform changed during admission",
        ));
    }
    if embeddings && !matches!(inbound_platform, "openai") {
        return Err(http::embeddings::platform_error());
    }
    if let Some(restart) = admission
        .check(g, auth, inbound_platform, simple, socket)
        .await?
    {
        return Ok(ControlFlow::Continue(restart));
    }
    if messages_ingress && (dispatch::retired(effective) || dispatch::retired(model)) {
        return Err(Error::new(
            400,
            "invalid_request_error",
            "GPT-5.4 and GPT-5.5 model families have been retired",
        ));
    }
    if dispatch::retired(effective) {
        return Err(unavailable());
    }
    let mut reasoning = crate::groups::ReasoningPolicy::default();
    let mut group_long_context = true;
    let mut group_tiers = usage::GroupTiers::default();
    let mut oauth_only = false;
    let mut require_privacy = false;
    let profit = pricing.resolve(&g.store, auth, model).await?;
    if auth.row.group_id.is_some() {
        let mut config: serde_json::Map<String, Value> =
            serde_json::from_str(auth.row.group_config.as_deref().ok_or_else(unavailable)?)?;
        if messages_ingress {
            http::provider_messages::permission(&platform, &config)?;
        }
        if group_scheduled {
            oauth_only = config
                .remove("require_oauth_only")
                .is_some_and(|v| v == true);
            require_privacy = config
                .remove("require_privacy_set")
                .is_some_and(|v| v == true);
        }
        if messages_ingress
            || (socket || chat || responses_http || platform == "openai")
                && config
                    .get("allow_messages_dispatch")
                    .is_some_and(Value::is_boolean)
        {
            config.remove("allow_messages_dispatch");
        }
        reasoning = crate::groups::ReasoningPolicy::take(&mut config).ok_or_else(unavailable)?;
        // Only settings understood by this narrow path may select a direct upstream.
        group_tiers = auth
            .row
            .dispatch_tiers(false, ranked || profit.is_some())?
            .ok_or_else(unavailable)?;
        if let Some(value) = config.remove("long_context_pricing_enabled") {
            group_long_context = value.as_bool().ok_or_else(unavailable)?;
        }
        if matches!(platform.as_str(), "grok") {
            // Standalone media prices do not change the tariff of a text or search request.
            for key in [
                "search_price_per_1k",
                "audio_tts_price_per_million_chars",
                "audio_stt_price_per_hour",
                "audio_realtime_price_per_min",
            ] {
                config.remove(key);
            }
        }
        let image_config = matches!(
            turn,
            Turn::Http {
                inbound: http::Inbound::Responses,
                compact: false,
                ..
            } | Turn::Socket { .. }
        ) && matches!(platform.as_str(), "openai");
        // Chat can carry image input even when generation is disabled. Standalone
        // generation prices do not change its token tariff or grant permission.
        if image_config || (chat && platform == "openai" && !explicit_image) {
            for field in [
                "image_price_1k",
                "image_price_2k",
                "image_price_4k",
                "image_count_billing",
                "image_rate_independent",
                "image_rate_multiplier",
            ] {
                config.remove(field);
            }
        }
        if (!explicit_image || image_config)
            && config
                .get("allow_image_generation")
                .is_some_and(Value::is_boolean)
        {
            config.remove("allow_image_generation");
        }
        if voices {
            for key in [
                "image_price_1k",
                "image_price_2k",
                "image_price_4k",
                "video_price_480p",
                "video_price_720p",
                "video_price_1080p",
                "video_model_prices",
                "image_rate_independent",
                "video_rate_independent",
                "peak_rate_enabled",
                "peak_rate_multiplier",
                "peak_start",
                "peak_end",
                "image_rate_multiplier",
                "video_rate_multiplier",
            ] {
                config.remove(key);
            }
        }
        if !crate::groups::basic_text_config(&config) {
            return Err(unavailable());
        }
        selected_platform = transport_platform(inbound_platform).ok_or_else(unavailable)?;
    }
    if admission
        .messages_platform
        .as_deref()
        .is_some_and(|expected| expected != selected_platform)
    {
        return Err(Error::new(
            409,
            "request_conflict",
            "Messages routing changed during admission",
        ));
    }
    if (chat || responses_http || first_ws_turn)
        && auth.row.group_id.is_some()
        && admission
            .principal
            .resolved_platform
            .unwrap_or(&admission.principal.provider)
            != selected_platform
    {
        return Err(Error::new(
            409,
            "request_conflict",
            if chat {
                "Chat routing changed during admission"
            } else {
                "Responses routing changed during admission"
            },
        ));
    }
    let routed = if search { effective.trim() } else { effective };
    if (!socket || first_ws_turn)
        && admission
            .audited_model
            .as_deref()
            .is_some_and(|audited| audited != routed)
    {
        return Err(Error::new(
            409,
            "request_conflict",
            "Model routing changed during admission",
        ));
    }
    if systemone && routed != http::systemone::MODEL {
        return Err(Error::new(
            400,
            "invalid_request_error",
            "model must be jev-latest",
        ));
    }
    if standalone.is_none()
        && !auth.row.allows_images
        && (socket || (!messages_ingress && !chat))
        && image_intent::image_model(routed)
    {
        return Err(image_intent::denied());
    }
    let connected_group = match &turn {
        Turn::Socket { billing_group, .. } => *billing_group,
        Turn::Http { .. } => None,
    };
    let mapping_group = if socket && !first_ws_turn {
        connected_group.or(auth.row.group_id.as_deref())
    } else {
        auth.row.group_id.as_deref()
    };
    let policy = crate::model_channels::routing(&mut auth.tx, mapping_group).await?;
    let mapping_input = routed;
    let openai_messages = messages_ingress && selected_platform == "openai";
    let dispatch_model = if openai_messages {
        auth.row.messages_dispatch_model(routed)?
    } else {
        None
    };
    let current_mapping = if selected_platform == "grok" && standalone.is_some() {
        None
    } else {
        policy.mapped(selected_platform, mapping_input)
    };
    let previous = match &turn {
        Turn::Http { previous, .. } | Turn::Socket { previous, .. } => *previous,
    };
    let channel_model = match previous {
        Some(claim) => claim.channel_model.as_deref(),
        None => current_mapping,
    };
    let forward = channel_model
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .unwrap_or(routed);
    let forward = if systemone { routed } else { forward };
    let normalized =
        openai_messages.then(|| crate::accounts::model_names::compat_requested_model(forward));
    let forward = normalized.as_deref().unwrap_or(forward);
    let normalized_routing =
        openai_messages.then(|| crate::accounts::model_names::compat_requested_model(routed));
    let provider = crate::accounts::is_cn_or_opencode(selected_platform);
    let selection_model = if embeddings || chat {
        forward
    } else {
        dispatch_model
            .as_deref()
            .or(normalized_routing.as_deref())
            .unwrap_or(routed)
    };
    if openai_messages && dispatch::retired(selection_model) {
        return Err(Error::new(
            400,
            "invalid_request_error",
            "GPT-5.4 and GPT-5.5 model families have been retired",
        ));
    }
    if channel_model.is_some()
        && (!openai_ws::model_name(crate::accounts::model_names::outbound_model(
            selected_platform,
            forward,
        )) || dispatch::retired(forward))
    {
        return Err(invalid());
    }
    // WS first selects using the forward model. Its scheduler resolves the
    // channel restriction on that input; later turns reuse the connected account.
    let restriction_model = if socket { forward } else { selection_model };
    let account_pool = AccountPool::for_mode(auth.row.group_id.as_deref(), simple);
    // Simple mode skips subscription debits. A subscription group must still qualify for scheduling.
    let subscription_unavailable = simple
        && !ranked
        && auth.row.group_type.as_deref() == Some("subscription")
        && super::ranked_groups::candidates(auth, selected_platform)
            .await?
            .is_empty();
    let reuse_native_account = selected_platform != "grok"
        && matches!(
            turn,
            Turn::Socket {
                connected: Some(_),
                ..
            }
        );
    let only_primary = bindings.len() == 1 && bindings.first() == auth.row.group_id.as_ref();
    let check_entry_restriction = !reuse_native_account
        && (socket && only_primary
            || !((socket || responses_http || chat || embeddings || search || openai_messages)
                && ranked));
    if check_entry_restriction && policy.restricted(selected_platform, restriction_model)
        || subscription_unavailable
    {
        return Err(channel_selection_error(
            g,
            auth,
            turn,
            &account_pool,
            if embeddings || chat {
                routed
            } else {
                selection_model
            },
            if openai_messages { model } else { routed },
            selected_platform,
        )
        .await);
    }
    let hosted_size = match &turn {
        Turn::Http { hosted_size, .. } => *hosted_size,
        _ => None,
    };
    let require_forwarding = paid
        && standalone.is_none()
        && dispatch_model.is_none()
        && Tariff::responses(crate::accounts::model_names::outbound_model(
            selected_platform,
            forward,
        ))
        .is_none();
    let prefer_channel_price = (provider || embeddings || selected_platform == "grok")
        && channel_model.is_some_and(|m| m != model);
    let schedule = schedule::Request {
        requested_model: model,
        credits: &mut admission.credits,
        connected_group,
        before_dial: match &turn {
            Turn::Socket { before_dial, .. } => *before_dial,
            _ => None,
        },
        reuse_native_account,
        first_response: match &turn {
            Turn::Socket { first_response, .. } => *first_response,
            Turn::Http { .. } => Default::default(),
        },
        openai_session: admission.openai_session.as_ref(),
        paid,
        ranked,
        previous,
        pricing_at: pricing.at,
        target: openai_ws::Target {
            oauth_only,
            require_privacy,
            image: if matches!(
                turn,
                Turn::Socket {
                    hosted_image: true,
                    ..
                }
            ) {
                Some(openai_ws::MediaTarget::ResponsesImage { size: None })
            } else {
                hosted_size.map(|size| openai_ws::MediaTarget::ResponsesImage { size: Some(size) })
            },
            count_tokens: false,
            standalone,
            profit_gate: profit.map(|plan| &plan.gate),
            platform: selected_platform,
            scheduling: None,
            held_slot: match &turn {
                Turn::Http { held_slot, .. } | Turn::Socket { held_slot, .. } => *held_slot,
            },
            session_preference: None,
            connected_account: match turn {
                Turn::Socket { connected, .. } => connected.or(admission.retry_account.as_deref()),
                Turn::Http { .. } => admission.retry_account.as_deref(),
            },
            model: forward,
            owner_alias: None,
            http_selection_model: (!socket && (channel_model.is_some() || openai_messages))
                .then_some(selection_model),
            messages_default_model: dispatch_model.as_deref(),
            channel_billing_model: channel_model.filter(|m| !systemone && *m != model),
            require_forwarding,
            use_result_price: prefer_channel_price,
            channel: &policy,
            priced_model: (paid && standalone.is_none())
                .then_some(|m| Tariff::responses(m).is_some()),
            group_forwarded: forwarded_model.is_some(),
            chat,
            messages_ingress,
            responses_bridge,
            compact: matches!(turn, Turn::Http { compact: true, .. }),
        },
        platform_wide_pool: simple,
        transport: match &turn {
            Turn::Socket {
                require_passthrough,
                held_slot,
                excluded,
                continuation,
                ..
            } => openai_ws::Transport::WebSocket {
                require_passthrough: *require_passthrough,
                allow_http_bridge: g.ws.config.paid,
                origin: g.ws.config.http_origin(),
                excluded,
                held_slot: *held_slot,
                continuation: *continuation,
            },
            Turn::Http { excluded, .. } => openai_ws::Transport::Http(
                g.ws.config
                    .explicit_origin
                    .then_some(g.ws.config.origin.as_str()),
                excluded,
            ),
        },
    };
    let schedule::Scheduled {
        account,
        compact_blocked,
        pool: account_pool,
        channel,
        group,
    } = match schedule.select(g, auth, account_pool).await? {
        ControlFlow::Break(result) => result,
        ControlFlow::Continue(restart) => return Ok(ControlFlow::Continue(restart)),
    };
    use crate::model_channels::BillingSource;
    let source = channel.as_ref().map(|c| c.source).unwrap_or_default();
    let use_result_price = prefer_channel_price
        || matches!(
            source,
            BillingSource::Requested | BillingSource::Upstream | BillingSource::ResponseModel
        );
    if account.is_none()
        && matches!(
            turn,
            Turn::Socket {
                previous: Some(_),
                ..
            }
        )
    {
        return Err(wire::bridge_exhausted());
    }
    if account.is_none()
        && selected_platform == "openai"
        && let Some(size) = hosted_size
        && matches!(&turn, Turn::Http { excluded, last, .. } if excluded.is_empty() && last.is_none())
        && let Some(tier) = crate::accounts::availability::unsupported_image_tier(
            &mut auth.tx,
            &g.store.1,
            &account_pool,
            forward,
            size,
            None,
        )
        .await
    {
        return Err(Error::new(
            400,
            "invalid_request_error",
            &format!(
                "Image size {size:?} ({tier} tier) is not supported by any account in this group"
            ),
        ));
    }
    if account.is_none()
        && (standalone.is_some() && !grok_search && !voices
            || messages_ingress
            || chat
            || responses_http
            || channel_model.is_some()
            || policy.restricts_upstream())
        && !compact_blocked
        && !matches!(
            turn,
            Turn::Socket {
                connected: Some(_),
                ..
            }
        )
    {
        return Err(channel_selection_error(
            g,
            auth,
            turn,
            &account_pool,
            if embeddings || chat {
                routed
            } else {
                selection_model
            },
            if openai_messages { model } else { routed },
            selected_platform,
        )
        .await);
    }
    let mut account = account.ok_or_else(|| {
        if let Turn::Http { last, .. } = turn
            && let Some(error) = last.take()
        {
            return error;
        }
        if compact_blocked {
            Error::new(
                503,
                "compact_not_supported",
                "No available accounts support /responses/compact",
            )
        } else if voices {
            Error::new(503, "api_error", "No available Grok accounts")
        } else if grok_search {
            Error::new(503, "scheduling_error", "No available accounts")
        } else if require_forwarding {
            invalid()
        } else {
            unavailable()
        }
    })?;
    let (ranked_price, profit_gate) = if let Some(group) = group {
        auth.select_billing_group(
            g,
            if search {
                inbound_platform
            } else {
                selected_platform
            },
            group.id,
            group
                .subscription
                .filter(|_| !simple || socket || responses_http || chat || embeddings || search),
        )
        .await?;
        let mut config: serde_json::Map<String, Value> =
            serde_json::from_str(auth.row.group_config.as_deref().ok_or_else(unavailable)?)?;
        reasoning = crate::groups::ReasoningPolicy::take(&mut config).ok_or_else(unavailable)?;
        group_long_context = config
            .get("long_context_pricing_enabled")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        group_tiers = auth
            .row
            .dispatch_tiers(false, true)?
            .ok_or_else(unavailable)?;
        (Some(group.price), group.gate)
    } else {
        (None, profit.map(|plan| plan.gate.clone()))
    };
    let price_catalog = messages::Claim::catalog(&g.store, previous);
    let mut quote_model = None;
    let mut missing_price = false;
    let provider_text = provider && !socket && standalone.is_none();
    if !systemone
        && !search
        && !grok_search
        && !voices
        && (provider_text
            || embeddings
            || use_result_price
                && account.forward_billing != openai_ws::ForwardBilling::OutboundOnly)
    {
        let rules = previous
            .filter(|p| p.billing_group == auth.row.group_id)
            .map_or_else(
                || group_tiers.model_pricing.as_deref().unwrap_or_default(),
                messages::Claim::group_rules,
            );
        // Ordinary HTTP reports the account-mapped model before compact rewriting.
        // Passthrough and native WS text results omit this billing field.
        let result_price = (account.forward_billing == openai_ws::ForwardBilling::AccountMapped)
            .then_some(account.billing_model.as_deref().unwrap_or(&account.model));
        let requested = if first_ws_turn && forwarded_model.is_none() {
            routed
        } else {
            model
        };
        let result_model = if socket { requested } else { forward };
        let primary = match source {
            BillingSource::Requested => requested,
            BillingSource::ChannelMapped if prefer_channel_price => forward,
            _ => result_price.unwrap_or(result_model),
        };
        let outbound_only = account.forward_billing == openai_ws::ForwardBilling::OutboundOnly;
        let primary = if outbound_only {
            account.model.as_str()
        } else {
            primary
        };
        let candidates = [
            Some(primary),
            result_price,
            channel_model,
            Some(requested),
            Some(account.model.as_str()),
            Some(result_model),
        ];
        let name = candidates
            .into_iter()
            .take(if outbound_only { 1 } else { candidates.len() })
            .flatten()
            .find(|m| {
                let name = m.trim().to_lowercase();
                let configured = || {
                    super::tariff::group::matched(rules, m).is_some()
                        || channel
                            .as_ref()
                            .is_some_and(|c| c.price(selected_platform, m).is_some())
                };
                if !outbound_only && account.requires_configured_price(&name) {
                    return configured();
                }
                if provider_text || embeddings {
                    return configured() || price_catalog.lookup(&name).is_some();
                }
                Tariff::responses_price_id(m).is_some()
                    || name.starts_with("deepseek-")
                    || super::tariff::group::fable_51(&name)
                    || (crate::model_channels::Catalog::pinned().has_no_base(m)
                        && price_catalog.lookup(&name).is_some())
                    || configured()
            });
        let name = match name {
            Some(name) => name,
            None if provider_text || embeddings => {
                missing_price = true;
                primary
            }
            None => return Err(invalid()),
        };
        // Receipts bind the tariff version to a catalog entry. A custom alias
        // takes its price from the separate, immutable quote snapshot.
        quote_model = Some(name.to_owned());
        account.billing_model =
            if embeddings || provider_text && Tariff::responses(&account.model).is_none() {
                (name != account.model && openai_ws::model_name(name)).then(|| name.to_owned())
            } else {
                Tariff::responses_price_id(name)
                    .filter(|id| *id != account.model)
                    .map(str::to_owned)
            };
    }
    if paid
        && standalone.is_none()
        && !provider_text
        && (Tariff::responses(&account.model).is_none()
            || account
                .billing_model
                .as_deref()
                .is_some_and(|m| Tariff::responses(m).is_none()))
    {
        return Err(invalid());
    }
    let messages_selection_model = openai_messages.then(|| selection_model.to_owned());
    Ok(ControlFlow::Break(Selection {
        billing_group: auth.row.group_id.clone(),
        ranked_price,
        profit_gate,
        account_pool,
        messages_selection_model,
        price_catalog,
        first_ws_turn,
        channel,
        quote_model,
        missing_price,
        group_long_context,
        group_tiers,
        reasoning,
        account,
        channel_model: channel_model.map(str::to_owned),
        forwarded_model,
    }))
}
