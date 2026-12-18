//! Select accounts for native Responses transports.
#[cfg(test)]
mod advanced;
mod destination;
#[cfg(test)]
mod legacy;
mod scheduler;
#[cfg(test)]
mod shadow_tests;
pub(crate) use super::http_destination::Destination;
use super::openai_health::transient::{Key, Transient};
pub(crate) use super::opencode::Protocol;
pub(crate) use super::refresh::dispatch::{
    TokenState, resolve as resolve_token, resolve_bound_token, resolve_selected_token,
};
use super::{
    crypto,
    dispatch::{mapped, retired},
};
use crate::Store;
use axum::http::{HeaderMap, HeaderValue};
use futures_util::TryStreamExt;
use serde_json::{Map, Value};
use sqlx::SqliteConnection;
use std::collections::BTreeMap;

const QUOTA_THRESHOLDS: [&str; 2] = ["auto_pause_5h_threshold", "auto_pause_7d_threshold"];
const QUOTA_DISABLED: [&str; 2] = ["auto_pause_5h_disabled", "auto_pause_7d_disabled"];
const MODE: &str = "openai_apikey_responses_websockets_v2_mode";
const FLAGS: [&str; 3] = [
    "openai_apikey_responses_websockets_v2_enabled",
    "responses_websockets_v2_enabled",
    "openai_ws_enabled",
];

pub(super) const CODEX_CLIENT_FLAGS: [&str; 2] =
    ["codex_cli_only", "codex_cli_only_allow_app_server"];
const OAUTH_MODE: &str = "openai_oauth_responses_websockets_v2_mode";
const OAUTH_ENABLED: &str = "openai_oauth_responses_websockets_v2_enabled";
pub(super) const COMPACT_MODE: &str = "openai_compact_mode";
const COMPACT_CHECKED: &str = "openai_compact_checked_at";
const COMPACT_OBSERVATIONS: [&str; 4] = [
    COMPACT_SUPPORTED,
    COMPACT_CHECKED,
    "openai_compact_last_status",
    "openai_compact_last_error",
];
const PASSTHROUGH_FLAGS: [&str; 2] = ["openai_passthrough", "openai_oauth_passthrough"];
const CHAT_REASONING: &str = "openai_chat_reasoning_content";
const CHAT_SESSION_ID: &str = "openai_chat_session_id";
const FLATTEN_NAMESPACES: &str = "openai_responses_flatten_namespaces";
const IMAGE_BRIDGE: &str = "codex_image_generation_bridge";
const LEGACY_IMAGE_BRIDGE: &str = "codex_image_generation_bridge_enabled";
const IMAGE_POLICY: &str = "codex_image_generation_explicit_tool_policy";

fn strips_image_tools(extra: &Map<String, Value>) -> bool {
    extra
        .get(IMAGE_POLICY)
        .and_then(Value::as_str)
        .or_else(|| extra.get("openai")?.get(IMAGE_POLICY)?.as_str())
        .is_some_and(|policy| {
            matches!(
                policy.trim().to_ascii_lowercase().as_str(),
                "strip" | "remove" | "drop"
            )
        })
}

const IMAGES_URL_TO_BASE64: &str = "images_url_to_b64_json";
const COMPACT_SUPPORTED: &str = "openai_compact_supported";

fn editor_fields(kind: &str) -> impl Iterator<Item = &'static str> {
    let api_key = kind == "apikey";
    [
        if api_key { MODE } else { OAUTH_MODE },
        if api_key { FLAGS[0] } else { OAUTH_ENABLED },
        FLAGS[1],
        FLAGS[2],
        COMPACT_MODE,
        super::openai_image_sizes::KEY,
        IMAGE_BRIDGE,
        LEGACY_IMAGE_BRIDGE,
        IMAGE_POLICY,
    ]
    .into_iter()
    .chain(api_key.then_some(IMAGES_URL_TO_BASE64))
    .chain(api_key.then_some(CHAT_SESSION_ID))
    .chain(api_key.then_some(CHAT_REASONING))
    .chain(api_key.then_some(super::bulk_openai::IGNORE_DEFAULT_TIER))
    .chain(api_key.then_some(super::bulk_openai::MODE))
    .chain(PASSTHROUGH_FLAGS)
    .chain((kind == "oauth").then_some(FLATTEN_NAMESPACES))
    .chain(
        CODEX_CLIENT_FLAGS
            .into_iter()
            .filter(move |_| matches!(kind, "oauth" | "setup-token")),
    )
    .chain(QUOTA_THRESHOLDS)
    .chain(QUOTA_DISABLED)
}

fn valid_setting(key: &str, value: &Value) -> bool {
    match key {
        IMAGE_POLICY => value.as_str().is_some_and(|s| {
            matches!(
                s.trim().to_ascii_lowercase().as_str(),
                "strip" | "remove" | "drop" | "allow"
            )
        }),
        MODE | OAUTH_MODE => matches!(
            value.as_str(),
            Some("off" | "ctx_pool" | "shared" | "dedicated" | "passthrough" | "http_bridge")
        ),
        super::bulk_openai::MODE => matches!(
            value.as_str(),
            Some("auto" | "force_responses" | "force_chat_completions")
        ),
        key if QUOTA_THRESHOLDS.contains(&key) => value
            .as_f64()
            .or_else(|| value.as_str()?.trim().parse().ok())
            .is_some_and(f64::is_finite),
        key if QUOTA_DISABLED.contains(&key) => {
            value.is_boolean()
                || value.is_number()
                || value.as_str().is_some_and(|s| {
                    matches!(
                        s.trim(),
                        "true"
                            | "True"
                            | "TRUE"
                            | "1"
                            | "t"
                            | "T"
                            | "false"
                            | "False"
                            | "FALSE"
                            | "0"
                            | "f"
                            | "F"
                    )
                })
        }
        super::openai_image_sizes::KEY => value.is_array(),
        COMPACT_CHECKED => value
            .as_str()
            .is_some_and(|s| chrono::DateTime::parse_from_rfc3339(s).is_ok()),
        COMPACT_MODE => matches!(value.as_str(), Some("auto" | "force_on" | "force_off")),
        _ => value.is_boolean(),
    }
}

pub(super) fn take_bulk_transport(
    incoming: &mut Map<String, Value>,
    changes: &mut Map<String, Value>,
) -> super::Result<()> {
    for key in [
        MODE,
        FLAGS[0],
        OAUTH_MODE,
        OAUTH_ENABLED,
        FLATTEN_NAMESPACES,
    ]
    .into_iter()
    .chain(PASSTHROUGH_FLAGS)
    {
        if let Some(value) = incoming.remove(key) {
            if !valid_setting(key, &value) {
                return Err(super::Error::Bad(
                    "Invalid OpenAI Responses routing setting",
                ));
            }
            changes.insert(key.into(), value);
        }
    }
    Ok(())
}

pub(super) fn project(
    kind: &str,
    extra: Option<&Map<String, Value>>,
    out: &mut Map<String, Value>,
) {
    let Some(extra) = extra else {
        return;
    };
    if kind == "oauth" {
        super::openai_quota::project(extra, out);
        for key in super::openai_quota::options::KEYS {
            if let Some(v) = extra.get(key).filter(|v| v.is_boolean() || v.is_number()) {
                out.insert(key.into(), v.clone());
            }
        }
    }
    for &key in super::scheduling_threshold::CODEX_USAGE_FIELDS {
        if let Some(value) = extra.get(key) {
            let valid = if key.ends_with("_at") {
                value
                    .as_str()
                    .is_some_and(|s| chrono::DateTime::parse_from_rfc3339(s).is_ok())
            } else {
                value
                    .as_f64()
                    .or_else(|| value.as_str()?.trim().parse().ok())
                    .is_some_and(f64::is_finite)
            };
            if valid {
                out.insert(key.to_owned(), value.clone());
            }
        }
    }
    if strips_image_tools(extra) {
        out.insert(IMAGE_POLICY.into(), "strip".into());
    }
    if ![IMAGE_BRIDGE, LEGACY_IMAGE_BRIDGE]
        .iter()
        .any(|key| extra.get(*key).is_some_and(Value::is_boolean))
        && let Some(nested) = extra.get("openai").and_then(Value::as_object)
    {
        for key in [IMAGE_BRIDGE, LEGACY_IMAGE_BRIDGE] {
            if let Some(value) = nested.get(key).and_then(Value::as_bool) {
                out.insert(key.into(), value.into());
            }
        }
    }
    for key in editor_fields(kind).chain([COMPACT_SUPPORTED, COMPACT_CHECKED]) {
        if let Some(value) = extra.get(key).filter(|v| valid_setting(key, v)) {
            if key == IMAGE_POLICY {
                if !strips_image_tools(extra) {
                    out.insert(key.into(), "allow".into());
                }
            } else if key == super::openai_image_sizes::KEY {
                let tiers: Vec<_> = super::openai_image_sizes::selected(value)
                    .map(|(tier, _)| tier)
                    .collect();
                out.insert(key.into(), serde_json::json!(tiers));
            } else {
                out.insert(key.into(), value.clone());
            }
        }
    }
}

pub(super) fn edit(
    kind: &str,
    saved: &mut Map<String, Value>,
    incoming: &mut Map<String, Value>,
) -> super::Result<()> {
    // The editor echoes the observation captured when the modal was opened.
    if kind == "oauth" {
        for key in super::openai_quota::CACHE_KEYS {
            incoming.remove(key);
        }
    }
    if kind == "apikey" {
        incoming.remove("openai_responses_supported");
    }
    if matches!(kind, "oauth" | "setup-token") {
        saved.remove("codex_cli_only_allowed_clients");
        incoming.remove("codex_cli_only_allowed_clients");
    }
    for key in COMPACT_OBSERVATIONS {
        incoming.remove(key);
    }
    incoming.remove("model_rate_limits");
    for &key in super::scheduling_threshold::CODEX_USAGE_FIELDS {
        incoming.remove(key);
    }
    // The form writes these options at the root. Remove historical nested
    // overrides too, so choosing "inherit" does not revive a stale setting.
    if let Some(nested) = saved.get_mut("openai").and_then(Value::as_object_mut) {
        for key in [IMAGE_BRIDGE, LEGACY_IMAGE_BRIDGE, IMAGE_POLICY] {
            nested.remove(key);
        }
        if nested.is_empty() {
            saved.remove("openai");
        }
    }
    for key in editor_fields(kind) {
        if matches!(
            key,
            super::bulk_openai::IGNORE_DEFAULT_TIER | CHAT_SESSION_ID | CHAT_REASONING
        ) && !incoming.contains_key(key)
        {
            continue;
        }
        match incoming.remove(key) {
            None | Some(Value::Null) => {
                saved.remove(key);
            }
            Some(value) => {
                if !valid_setting(key, &value) {
                    return Err(super::Error::Bad(
                        "Invalid OpenAI Responses routing setting",
                    ));
                }
                saved.insert(key.into(), value);
            }
        }
    }
    Ok(())
}

/// Text billing identity supplied by the selected forwarding path.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ForwardBilling {
    OutboundOnly,
    AccountMapped,
    Unspecified,
}

pub(crate) struct Account {
    pub platform: &'static str,
    pub protocol: Protocol,
    pub token_header: axum::http::HeaderName,
    pub opencode_go_plan: bool,
    pub stateless_responses: bool,
    pub request_integrity: Option<super::protection::Check>,
    pub integrity_model_mapping: BTreeMap<String, String>,
    efforts: BTreeMap<String, String>,
    pub id: String,
    pub meter_quota: bool,
    pub images_url_to_base64: bool,
    pub strip_image_tools: bool,
    pub grok_image_probe: bool,
    pub(super) grok_previous_rate: Option<(i64, i64)>,
    pub(super) grok_observed_at: Option<chrono::DateTime<chrono::Utc>>,
    pub chat_session_id: bool,
    pub chat_reasoning: bool,
    pub ignore_default_tier: bool,
    pub long_context_billing: bool,
    pub transient_key: Key,
    pub credential_tag: Vec<u8>,
    pub grok_grant_tag: Option<Vec<u8>>,
    pub parent_credential: Option<(String, Vec<u8>)>,
    pub ollama_usage_group: String,
    pub messages_output_cap: Option<u64>,
    pub(super) handled_codes: Option<Vec<i64>>,
    pub(super) rules: Vec<super::temp_rules::Rule>,
    pub pool: Option<super::dispatch::pool::PoolMode>,
    request_id_header: Option<axum::http::HeaderName>,
    pub destination: Destination,
    pub proxy: Option<crate::proxies::ForwardProxy>,
    pub token: Option<HeaderValue>,
    pub oauth: Option<TokenState>,
    pub transform_oauth: bool,
    pub flatten_namespaces: bool,
    pub messages_namespace: Option<String>,
    pub search_needs_metadata: bool,
    pub session_bound: bool,
    pub preserve_session_binding: bool,
    pub passthrough: bool,
    pub refreshable: bool,
    pub overrides: HeaderMap,
    pub model: String,
    pub billing_model: Option<String>,
    pub forward_billing: ForwardBilling,
    pub concurrency: i64,
    pub remaining_slots: i64,
    pub scheduled_slot: Option<crate::load::Lease>,
    pub ws_mode: crate::gemini_config::WsMode,
}
impl Account {
    pub(crate) fn started(&self, transient: &Transient) {
        transient.sent(&self.transient_key);
    }
    pub(crate) fn requires_configured_price(&self, model: &str) -> bool {
        (super::cn_protocol::is_cn_provider(self.platform) || self.opencode_go_plan)
            && model.to_ascii_lowercase().contains("claude")
    }

    pub(crate) fn credential_owner(&self) -> (&str, &[u8]) {
        self.parent_credential
            .as_ref()
            .map_or((&self.id, &self.credential_tag), |(id, tag)| {
                (id.as_str(), tag.as_slice())
            })
    }
    pub(crate) fn handles_error(&self, status: u16) -> bool {
        self.handled_codes
            .as_ref()
            .is_none_or(|codes| codes.is_empty() || codes.contains(&i64::from(status)))
    }

    pub(crate) fn upstream_request_id(&self, headers: &HeaderMap) -> Option<String> {
        let read = |name: &axum::http::HeaderName| {
            super::dto::upstream_request_id(headers, Some(name), |s| self.echoes_credential(s))
        };
        self.request_id_header.as_ref().and_then(read).or_else(|| {
            (self.platform == "grok")
                .then(|| {
                    ["x-request-id", "xai-request-id"]
                        .into_iter()
                        .find_map(|name| read(&axum::http::HeaderName::from_static(name)))
                })
                .flatten()
        })
    }
    pub(crate) fn forwarded_request_id(
        &self,
        headers: &HeaderMap,
        client_key: &str,
    ) -> Option<String> {
        let read = |name: &axum::http::HeaderName| {
            super::dto::upstream_request_id(headers, Some(name), |raw| {
                self.echoes_credential(raw) || raw.contains(client_key)
            })
        };
        self.request_id_header
            .as_ref()
            .and_then(read)
            .or_else(|| read(&axum::http::HeaderName::from_static("x-request-id")))
            .or_else(|| {
                (self.platform == "grok")
                    .then(|| read(&axum::http::HeaderName::from_static("xai-request-id")))
                    .flatten()
            })
    }
    fn echoes_transport_secret(&self, text: &str) -> bool {
        self.destination.echoes_secret(text)
            || self.proxy.as_ref().is_some_and(|p| p.echoes_secret(text))
    }
    pub(crate) fn echoes_credential(&self, text: &str) -> bool {
        self.echoes_transport_secret(text)
            || self
                .token
                .iter()
                .chain(self.overrides.values().filter(|value| value.is_sensitive()))
                .any(|v| {
                    v.to_str().ok().is_some_and(|secret| {
                        let secret = secret.strip_prefix("Bearer ").unwrap_or(secret);
                        !secret.is_empty() && text.contains(secret)
                    })
                })
    }
    pub(crate) fn effort(&self, model: &str) -> Option<&'static str> {
        mapped(&self.efforts, model).and_then(crate::groups::normalized_effort)
    }
}
#[derive(Clone, Copy)]
pub(crate) enum Transport<'a> {
    WebSocket {
        require_passthrough: bool,
        allow_http_bridge: bool,
        origin: Option<&'a str>,
        excluded: &'a [String],
        held_slot: Option<&'a str>,
        continuation: Option<&'a str>,
    },
    Http(Option<&'a str>, &'a [String]),
}
impl<'a> Transport<'a> {
    pub(crate) fn excluded(self) -> &'a [String] {
        match self {
            Self::WebSocket { excluded, .. } | Self::Http(_, excluded) => excluded,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum MediaTarget<'a> {
    Generate(ImageTarget<'a>),
    // HTTP image routing ranks size tiers. WS only requires Responses capability.
    ResponsesImage { size: Option<&'a str> },
    VideoLookup(&'a str),
}
#[derive(Clone, Copy)]
pub(crate) struct ImageTarget<'a> {
    pub request: &'a crate::image_request::ImageRequest,
    pub retry_account: Option<&'a str>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Standalone {
    VoiceHttp,
    GrokSearch,
    Embeddings,
    SystemOne,
    AlphaSearch,
}
pub(crate) struct SessionPreference {
    pub(crate) account_id: String,
}

#[derive(Clone, Copy)]
pub(crate) struct Scheduling<'a> {
    pub previous_account: Option<&'a str>,
    pub key_id: &'a str,
}

#[derive(Clone, Copy)]
pub(crate) struct Target<'a> {
    pub scheduling: Option<Scheduling<'a>>,
    pub held_slot: Option<&'a str>,
    pub session_preference: Option<&'a SessionPreference>,
    pub oauth_only: bool,
    pub require_privacy: bool,
    pub image: Option<MediaTarget<'a>>,
    pub count_tokens: bool,
    pub standalone: Option<Standalone>,
    pub profit_gate: Option<&'a super::profit_control::Gate>,
    pub platform: &'static str,
    pub channel: &'a crate::model_channels::Routing,
    pub connected_account: Option<&'a str>,
    pub model: &'a str,
    pub owner_alias: Option<&'a str>,
    pub http_selection_model: Option<&'a str>,
    pub messages_default_model: Option<&'a str>,
    pub channel_billing_model: Option<&'a str>,
    pub require_forwarding: bool,
    pub use_result_price: bool,
    pub priced_model: Option<fn(&str) -> bool>,
    pub group_forwarded: bool,
    pub chat: bool,
    pub messages_ingress: bool,
    pub responses_bridge: bool,
    pub compact: bool,
}

#[derive(sqlx::FromRow)]
struct Candidate {
    priority: i64,
    group_ids: String,
    last_used_us: Option<i64>,
    last_scheduled: Option<i64>,
    created_at: Option<String>,
    occupied: i64,
    live_slots: i64,
    rate_limited_at: Option<i64>,
    rate_limit_reset_at: Option<i64>,
    parent_id: Option<String>,
    parent_tag: Option<Vec<u8>>,
    parent_envelope: Option<Vec<u8>>,
    kind: String,
    id: String,
    envelope: Vec<u8>,
    concurrency: i64,
    credential_tag: Vec<u8>,
    proxy_id: Option<String>,
    rate_units: Option<i64>,
}

pub(crate) async fn select(
    db: &mut SqliteConnection,
    store: &Store,
    pool: &super::scheduling_pool::Pool,
    target: Target<'_>,
    transport: Transport<'_>,
    transient: &Transient,
) -> Result<(Option<Account>, bool), sqlx::Error> {
    if target.platform != "openai" {
        return Ok((None, false));
    }
    let policy = &store.8.openai_gateway;
    let mut candidates = Vec::new();
    let (_, blocked) = scan(
        db,
        store,
        pool,
        target,
        transport,
        transient,
        Scan::Rank(&mut candidates),
    )
    .await?;
    let key = target.scheduling.map_or("", |r| r.key_id);
    let count = candidates.len();
    let held = target.held_slot.or_else(|| match transport {
        Transport::WebSocket { held_slot, .. } => held_slot,
        _ => None,
    });
    let decision = if let Some(id) = held {
        candidates.into_iter().find(|c| c.id == id)
    } else {
        scheduler::choose(candidates, policy, || transient.next_cursor(key))
    };
    let Some(chosen) = decision else {
        return Ok((None, blocked));
    };
    let (mut account, more) = scan(
        db,
        store,
        pool,
        target,
        transport,
        transient,
        Scan::Resolve(&chosen.id),
    )
    .await?;
    if let Some(a) = &mut account {
        if policy.diagnostics {
            store.log_openai_selection(&a.id,serde_json::json!({
                "strategy":format!("{:?}",policy.strategy),"candidates":count,"priority":chosen.priority,
                "load":chosen.load,"quota":chosen.quota,"score":chosen.score,"bound":chosen.bound,
                "busy":chosen.busy,"waiting":chosen.waiting,"previous":chosen.previous
            }));
        }
    }
    Ok((account, blocked || more))
}

enum Scan<'a> {
    Rank(&'a mut Vec<scheduler::Candidate>),
    Resolve(&'a str),
}

#[allow(clippy::too_many_arguments)]
async fn scan(
    db: &mut SqliteConnection,
    store: &Store,
    pool: &super::scheduling_pool::Pool,
    target: Target<'_>,
    transport: Transport<'_>,
    transient: &Transient,
    mut scan: Scan<'_>,
) -> Result<(Option<Account>, bool), sqlx::Error> {
    if !super::managed_platform(target.platform) {
        return Ok((None, false));
    }
    let policy = &store.8.openai_gateway;
    let Target {
        scheduling,
        session_preference,
        held_slot,
        oauth_only,
        require_privacy,
        image,
        count_tokens,
        standalone,
        profit_gate,
        platform,
        channel,
        connected_account,
        model,
        owner_alias,
        http_selection_model,
        messages_default_model,
        channel_billing_model,
        require_forwarding,
        use_result_price,
        priced_model,
        group_forwarded,
        compact,
        chat,
        messages_ingress,
        responses_bridge,
    } = target;
    let (image, lookup, responses_image, responses_size) = match image {
        Some(MediaTarget::Generate(image)) => (Some(image), None, false, None),
        Some(MediaTarget::ResponsesImage { size }) if platform == "openai" => {
            (None, None, true, size)
        }
        Some(MediaTarget::VideoLookup(id)) if platform == "grok" && connected_account.is_some() => {
            (None, Some(id), false, None)
        }
        Some(_) => return Ok((None, false)),
        None => (None, None, false, None),
    };
    let retry_account = image.as_ref().and_then(|t| t.retry_account);
    let image = image.map(|t| t.request);
    let now = std::time::SystemTime::now().into();
    let defaults = crate::settings::ops::quota_defaults(db).await?;
    let global_threshold = super::scheduling_threshold::openai_threshold(db).await?;
    let session_preference = session_preference
        .filter(|_| policy.affinity != crate::gemini_config::openai_gateway::Affinity::Relaxed);
    let bridge_allowed = matches!(
        transport,
        Transport::WebSocket {
            allow_http_bridge: true,
            ..
        }
    );
    let grok_bridge = platform == "grok" && bridge_allowed;
    let allow_oauth =
        platform == "openai" || matches!(transport, Transport::Http(..)) || grok_bridge;
    let grok_default = if platform == "grok" && allow_oauth {
        Some(crate::settings::grok::default_endpoint(db).await?)
    } else {
        None
    };
    // A resumed client's first turn must still run every first-turn channel check.
    let required_account = match transport {
        Transport::WebSocket { continuation, .. } => connected_account.or(continuation),
        Transport::Http(..) => connected_account,
    };
    let required_native = required_account;
    let required_account = match &scan {
        Scan::Resolve(id) => Some(*id),
        _ => required_account,
    };
    let mut rows = sqlx::query_as::<_, Candidate>(
        concat!("WITH candidates AS MATERIALIZED (
            SELECT a.id,a.parent_account_id AS parent_id,a.account_type AS kind,a.proxy_id,d.concurrency,CASE WHEN typeof(d.rate_units)='integer' THEN d.rate_units END AS rate_units,d.priority,d.last_used_us,
                coalesce((SELECT occupied FROM live_bound_account_load WHERE account_id=a.id),0) AS live_slots,
                (SELECT count(*) FROM native_dispatch_occupancy m WHERE m.account_id=a.id) AS occupied
            FROM managed_upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id
            WHERE a.platform=?4 AND (a.account_type='apikey' OR (?2 AND a.account_type='oauth' AND (?4='openai' OR (?4='grok' AND a.parent_account_id IS NULL)))) AND a.deleted_at IS NULL
                AND (?3 IS NULL OR a.id=?3)
                AND d.status='active' AND d.schedulable AND coalesce(d.rate_limit_reset_at,0)<=unixepoch()
                AND coalesce(d.overload_until,0)<=unixepoch() AND coalesce(d.temp_unschedulable_until,0)<=unixepoch()
                AND (NOT d.auto_pause OR d.expires_at IS NULL OR d.expires_at>unixepoch())
                AND ", super::scheduling_pool::includes!("a.id", "?1", "?6"), "
        ) SELECT c.kind,c.id,c.priority,c.occupied,c.parent_id,sc.owner_tag AS parent_tag,
                 CASE WHEN ?5 IS NULL OR c.rate_units BETWEEN 0 AND ?5 THEN pd.envelope END AS parent_envelope,
                 c.last_used_us,CASE WHEN ?8 THEN d.created_at END AS created_at,
                 CASE WHEN ?8 THEN (SELECT max(selected_at) FROM current_openai_last_scheduled w
                   WHERE w.account_id=c.id) END AS last_scheduled,
                 CASE WHEN ?7 THEN (SELECT json_group_array(b.group_id) FROM upstream_account_groups b WHERE b.account_id=c.id) ELSE '[]' END AS group_ids,
                 c.proxy_id,c.concurrency,c.live_slots,c.rate_units,d.credential_tag,
                 CASE WHEN ?5 IS NULL OR c.rate_units BETWEEN 0 AND ?5 THEN d.envelope ELSE x'' END AS envelope,d.rate_limited_at,d.rate_limit_reset_at
          FROM candidates c JOIN upstream_account_data d ON d.account_id=c.id
          LEFT JOIN openai_shadow_credentials sc ON sc.account_id=c.id
          LEFT JOIN upstream_account_data pd ON pd.account_id=sc.owner_id
          WHERE c.parent_id IS NULL OR sc.owner_id IS NOT NULL")
    ).bind(pool.group_ids_json.as_deref()).bind(allow_oauth).bind(required_account).bind(platform).bind(profit_gate.map(|g| g.max_rate_e4)).bind(pool.platform_wide).bind(!policy.shifts.is_empty()).bind(!matches!(&scan, Scan::Resolve(_))).fetch(&mut *db);
    let provider_http =
        grok_bridge || platform != "openai" && matches!(transport, Transport::Http(..));
    let mut selected = None;

    let free_policy = store.8.grok_free_quota;
    let check_free = platform == "grok"
        && free_policy.threshold > 0
        && lookup.is_none()
        && connected_account.is_none();
    let mut missing_usage = Vec::new();

    let mut compact_blocked = false;
    while let Some(Candidate {
        priority,
        occupied,
        group_ids,
        last_used_us,
        last_scheduled,
        created_at,
        live_slots,
        rate_limited_at,
        rate_limit_reset_at,
        parent_id,
        parent_tag,
        parent_envelope,
        kind,
        id,
        envelope,
        concurrency,
        credential_tag,
        proxy_id,
        rate_units,
    }) = rows.try_next().await?
    {
        if retry_account.is_some_and(|required| required != id)
            || transport.excluded().contains(&id)
        {
            continue;
        }
        if !policy.shifts.is_empty()
            && !policy.on_duty(
                &id,
                &serde_json::from_str::<Vec<String>>(&group_ids)
                    .map_err(|_| sqlx::Error::Protocol("invalid account groups".into()))?,
                now,
            )
            && !(policy.keep_off_shift_sessions
                && (required_native == Some(id.as_str())
                    || session_preference.is_some_and(|p| p.account_id == id)))
        {
            continue;
        }
        if profit_gate.is_some_and(|gate| !gate.allows(rate_units)) {
            continue;
        }

        let private = match crypto::open(&store.1, &id, &envelope) {
            Ok(fields) => fields,

            Err(_) => return Err(sqlx::Error::Protocol("unreadable account policy".into())),
        };
        if check_free
            && kind == "oauth"
            && super::grok_quota::free::explicit(&private)
            && store
                .2
                .grok_free_quota
                .blocked(&id, free_policy, &mut missing_usage)
        {
            continue;
        }
        let _rate_units =
            rate_units.ok_or_else(|| sqlx::Error::Protocol("invalid account rate".into()))?;
        let parent = match (&parent_id, parent_envelope.as_deref()) {
            (Some(owner), Some(envelope)) => Some(
                crypto::open(&store.1, owner, envelope)
                    .map_err(|_| sqlx::Error::Protocol("unreadable parent credential".into()))?,
            ),
            (None, None) => None,
            _ => continue,
        };
        let auth_fields = parent
            .as_ref()
            .map_or(&private.credentials, |p| &p.credentials);
        let oauth = kind == "oauth";
        if matches!(
            standalone,
            Some(Standalone::GrokSearch | Standalone::VoiceHttp)
        ) && platform != "grok"
        {
            continue;
        }
        if (platform == "typesafe") != (standalone == Some(Standalone::SystemOne))
            || platform == "typesafe" && (kind != "apikey" || parent.is_some())
        {
            continue;
        }
        if standalone == Some(Standalone::AlphaSearch)
            && (platform != "openai"
                || !matches!(kind.as_str(), "apikey" | "oauth")
                || !super::dto::supports_endpoint(&private.credentials, "alpha_search"))
        {
            continue;
        }
        if standalone == Some(Standalone::Embeddings)
            && (kind != "apikey"
                || platform != "openai"
                || !super::dto::supports_endpoint(&private.credentials, "embeddings"))
        {
            continue;
        }
        let grok_image = (image.is_some() || lookup.is_some()) && platform == "grok";
        let grok_image_probe = if grok_image && lookup.is_none() {
            let (eligible, reason) = super::grok_media::eligibility(&private, oauth);
            if !eligible && reason != "billing_unobserved" {
                continue;
            }
            !eligible
        } else {
            false
        };
        if messages_ingress && platform == "grok" && oauth
            || oauth_only && !oauth
            || platform == "openai"
                && require_privacy
                && private
                    .extra
                    .as_ref()
                    .and_then(|e| e.get("privacy_mode"))
                    .and_then(Value::as_str)
                    != Some("training_off")
        {
            continue;
        }
        if image.is_some()
            && !grok_image
            && (platform != "openai"
                || oauth
                    && [Some(&private), parent.as_ref()]
                        .into_iter()
                        .flatten()
                        .any(|p| {
                            p.extra
                                .as_ref()
                                .and_then(|e| e.get("anti_degrade"))
                                .is_some_and(|v| v["enabled"] != false)
                        }))
        {
            continue;
        }
        let codex_oauth = oauth && platform == "openai";
        let oauth_socket = codex_oauth && matches!(transport, Transport::WebSocket { .. });
        let grok_oauth = oauth && platform == "grok";
        let grok_state = if grok_oauth {
            let Some(state) = super::refresh::dispatch::grok_state(auth_fields, now) else {
                continue;
            };
            Some(state)
        } else {
            None
        };
        let passthrough = platform != "grok" && super::models::passthrough(&private);
        let transform_oauth = codex_oauth
            && (oauth_socket
                || standalone.is_some()
                || image.is_some()
                || messages_ingress
                || chat
                || !passthrough);
        // The HTTP handler supplies the scheduling model for its endpoint.
        // Account mapping below operates on the model in the forwarded body.
        if http_selection_model
            .or(parent_id.as_ref().map(|_| model))
            .is_some_and(|name| {
                !super::availability::supports(&private, platform, &kind, name, owner_alias)
            })
        {
            continue;
        }
        if oauth
            && (auth_fields
                .get("auth_mode")
                .and_then(Value::as_str)
                .is_some_and(|v| v.eq_ignore_ascii_case("agentIdentity"))
                || private
                    .extra
                    .as_ref()
                    .and_then(|e| e.get("codex_cli_only"))
                    .and_then(Value::as_bool)
                    == Some(true))
        {
            continue;
        }
        if codex_oauth
            && parent.is_none()
            && super::scheduling_threshold::blocked_without_credit(&private, global_threshold, now)
        {
            continue;
        }
        let mut extra = private.extra.unwrap_or_default();
        let provider_cap = if messages_ingress {
            extra
                .remove("ollama_max_tokens_cap")
                .and_then(|v| v.as_i64())
                .unwrap_or(65535)
        } else {
            65535
        };
        let raw_chat = chat
            || ((platform != "grok" && responses_bridge
                || messages_ingress && matches!(platform, "openai" | "grok"))
                && !oauth
                && super::responses_probe::uses_chat(Some(&extra)));
        let responses_text =
            image.is_none() && lookup.is_none() && standalone.is_none() && !count_tokens;
        let standalone_api_key = kind == "apikey"
            && matches!(
                standalone,
                Some(Standalone::Embeddings | Standalone::AlphaSearch)
            );
        let configured = if platform == "openai" && (responses_text || standalone_api_key) {
            super::protection::Check::effective(platform, &kind, &extra)
        } else {
            None
        };
        if oauth_socket && super::protection::validate_integrity(Some(&extra)).is_err() {
            continue;
        }
        if configured.is_some()
            && oauth
            && (parent.is_some() && !oauth_socket
                || !supports_oauth_protection(
                    &extra,
                    codex_oauth
                        && !oauth_socket
                        && !chat
                        && !messages_ingress
                        && !compact
                        && !responses_image
                        && responses_text,
                ))
        {
            continue;
        }
        // Routing mode, Spark quota and concurrency belong to the selected child.
        // Restrictions on use of the borrowed authorization still apply.
        let configured = if let Some(owner) = parent
            .as_ref()
            .and_then(|p| p.extra.as_ref())
            .filter(|_| oauth_socket)
        {
            if owner.get("codex_cli_only") == Some(&Value::Bool(true))
                || !supports_oauth_protection(owner, false)
                || super::protection::validate_integrity(Some(owner)).is_err()
            {
                continue;
            }
            let inherited = super::protection::Check::effective(platform, &kind, owner);
            if matches!(inherited, Some(super::protection::Check::Enforce)) {
                inherited
            } else {
                configured.or(inherited)
            }
        } else {
            configured
        };
        if configured.is_some()
            || extra
                .get(super::protection::INTEGRITY_MODE)
                .is_some_and(|v| v.is_null() || v == "off")
        {
            extra.remove(super::protection::INTEGRITY_MODE);
        }
        super::protection::omit_concurrency_metadata(&mut extra);
        if (standalone.is_some() || raw_chat || provider_http)
            && !codex_oauth
            && !known_policy(&extra, true, platform, false)
        {
            continue;
        }
        let mode_key = if oauth { OAUTH_MODE } else { MODE };
        let enabled_key = if oauth { OAUTH_ENABLED } else { FLAGS[0] };
        let mode = extra.get(mode_key).and_then(Value::as_str);
        let enabled = [enabled_key, FLAGS[1], FLAGS[2]]
            .into_iter()
            .find_map(|key| extra.get(key).and_then(Value::as_bool));
        use crate::gemini_config::WsMode;
        let ws_mode = if grok_bridge {
            WsMode::HttpBridge
        } else {
            store
                .8
                .openai_ws
                .ingress_mode(mode, enabled, concurrency, oauth)
        };
        match transport {
            Transport::WebSocket {
                require_passthrough: true,
                ..
            } if ws_mode != WsMode::Passthrough => continue,
            Transport::WebSocket { .. } => match ws_mode {
                WsMode::Off => continue,
                WsMode::HttpBridge
                    if !grok_bridge
                        && !(bridge_allowed
                            && platform == "openai"
                            && http_mode(&extra, oauth_socket)) =>
                {
                    continue;
                }
                WsMode::HttpBridge => (),
                _ if !known_policy(&extra, false, "openai", oauth_socket)
                    || extra.get("openai_ws_force_http").and_then(Value::as_bool) == Some(true) =>
                {
                    continue;
                }
                _ => (),
            },
            Transport::Http(..)
                if !oauth && image.is_some() && !known_policy(&extra, true, platform, false) =>
            {
                continue;
            }
            Transport::Http(..)
                if image.is_none()
                    && standalone.is_none()
                    && !raw_chat
                    && !provider_http
                    && !oauth
                    && !http_mode(&extra, false) =>
            {
                continue;
            }
            _ => (),
        }
        let Some(meter_quota) = (if oauth {
            Some(false)
        } else {
            super::quota::eligibility(Some(&extra), now)
        }) else {
            continue;
        };
        if platform == "openai"
            && super::openai_quota_pause::by_quota(
                Some(&extra),
                defaults,
                now,
                codex_oauth
                    && parent.is_none()
                    && super::scheduling_threshold::trusted(&private.credentials, &extra),
            )
            || lookup.is_none()
                && image.is_none()
                && standalone.is_none()
                && !super::dto::supports_openai_text(&private.credentials)
            || !oauth
                && private.credentials.keys().any(|k| {
                    if standalone.is_some() && k == "user_agent" {
                        return false;
                    }
                    if super::cn_protocol::editor_fields(platform, &kind).contains(&k.as_str())
                        || platform == "opencode_go"
                            && (super::opencode::EDIT_FIELDS.contains(&k.as_str())
                                || k == "api_base_urls")
                    {
                        return false;
                    }
                    if matches!(
                        k.as_str(),
                        "pool_mode"
                            | "pool_mode_retry_count"
                            | "pool_mode_retry_status_codes"
                            | "custom_error_codes"
                            | "custom_error_codes_enabled"
                            | "temp_unschedulable_rules"
                            | "temp_unschedulable_enabled"
                    ) {
                        return !matches!(transport, Transport::Http(..));
                    }
                    !matches!(
                        k.as_str(),
                        "api_key"
                            | super::scheduling_threshold::OVERRIDE
                            | "base_url"
                            | "plan_type"
                            | "model_mapping"
                            | "model_forwarding"
                            | "compact_model_mapping"
                            | "model_reasoning_efforts"
                            | super::dto::OPENAI_CAPABILITIES
                            | super::header_overrides::ENABLED
                            | super::header_overrides::MAPPING
                            | "login_username"
                            | "login_password"
                            | "login_totp_secret"
                    )
                })
        {
            continue;
        }
        let rules: BTreeMap<String, String> = match private.credentials.get("model_mapping") {
            None => Default::default(),
            Some(v) => match serde_json::from_value(v.clone()) {
                Ok(map) => map,
                Err(_) => continue,
            },
        };
        if owner_alias.is_some_and(|alias| rules.get(alias).is_none_or(|v| v.trim().is_empty())) {
            continue;
        }
        let forwarding = super::models::model_map(private.credentials.get("model_forwarding"));
        let forwarded = (platform == "openai")
            .then(|| super::model_forwarding::resolve(&forwarding, model))
            .flatten();
        let http_passthrough = standalone.is_none()
            && image.is_none()
            && !messages_ingress
            && !chat
            && passthrough
            && matches!(transport, Transport::Http(..));
        let mapped_model = ((!codex_oauth || transform_oauth) && !http_passthrough)
            .then(|| {
                if platform == "openai" {
                    super::model_forwarding::lookup(&rules, model)
                } else {
                    mapped(&rules, model)
                }
            })
            .flatten();
        let allow_unmapped = if transform_oauth {
            rules.is_empty() && super::model_names::oauth_servable(model)
        } else {
            codex_oauth || http_passthrough || rules.is_empty()
        };
        if platform == "deepseek"
            && forwarded.is_none()
            && mapped_model.is_none()
            && http_selection_model.is_none()
            && !super::model_names::deepseek_servable(model)
        {
            continue;
        }
        let Some(target) = lookup
            .map(|_| model)
            .or(forwarded)
            .or(mapped_model)
            .or(messages_default_model)
            .or((http_selection_model.is_some() || allow_unmapped).then_some(model))
        else {
            continue;
        };
        let target = if standalone == Some(Standalone::SystemOne) {
            model
        } else if platform == "grok" && !grok_image && (grok_bridge || mapped_model.is_some()) {
            super::grok_quota::mapped_text_model(target)
        } else {
            super::model_names::outbound_model(platform, target)
        };
        if platform == "grok"
            && !grok_image
            && standalone != Some(Standalone::GrokSearch)
            && !super::grok_quota::known_text_model(target)
            || platform != "grok"
                && super::grok_quota::known_text_model(target)
                && (oauth
                    || !matches!(transport, Transport::Http(..))
                    || mapped_model.is_none() && forwarded.is_none())
        {
            continue;
        }
        if grok_oauth
            && super::grok_quota::team::blocked(store, auth_fields, target, now.timestamp())
        {
            continue;
        }
        let billing_model = target;
        let compact_rules = (compact && platform == "openai")
            .then(|| super::models::model_map(private.credentials.get("compact_model_mapping")));
        let compact_target = compact_rules
            .as_ref()
            .and_then(|m| mapped(m, target))
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != target);
        let provider_text = provider_http && responses_text && super::is_cn_or_opencode(platform);
        if require_forwarding
            && !provider_text
            && forwarded.is_none()
            && !((messages_ingress
                || raw_chat
                || provider_http
                || transform_oauth
                || use_result_price)
                && mapped_model.is_some())
            && !(use_result_price && compact_target.is_some())
        {
            continue;
        }
        let codex_target = (transform_oauth && compact_target.is_none())
            .then(|| super::model_names::codex_forward_model(target));
        let target = compact_target.or(codex_target.as_deref()).unwrap_or(target);
        if target.eq_ignore_ascii_case("jev-latest") != (standalone == Some(Standalone::SystemOne))
        {
            continue;
        }
        // Use the provider's native model family only on its Chat inlet or an explicitly
        // mapped compatible API key. A new price card alone cannot authorize a transport.
        let native_provider = match target.to_ascii_lowercase().as_str() {
            n if n.starts_with("glm-") => Some("zhipu"),
            n if n.starts_with("kimi-") || matches!(n, "k3" | "k3-256k") => Some("kimi"),
            n if n.starts_with("minimax-") => Some("minimax"),
            _ => None,
        };
        if priced_model.is_some()
            && native_provider.is_some_and(|p| {
                !((chat || provider_http) && (platform == p || platform == "opencode_go"))
            })
        {
            continue;
        }
        if priced_model.is_some()
            && target.starts_with("deepseek-")
            && !matches!(platform, "deepseek" | "opencode_go")
            && !(raw_chat && !oauth && (mapped_model.is_some() || forwarded.is_some()))
        {
            continue;
        }
        // Established WebSocket turns reuse their account. The scheduler's
        // passthrough check ignores the normal account model map.
        let upstream = if standalone == Some(Standalone::SystemOne) {
            mapped_model.unwrap_or(model)
        } else if image.is_none()
            && standalone.is_none()
            && !messages_ingress
            && !chat
            && passthrough
            && !http_passthrough
        {
            forwarded.unwrap_or(model)
        } else {
            target
        };
        if (connected_account.is_none() || grok_bridge)
            && channel.upstream_restricted(platform, upstream)
        {
            continue;
        }
        let separate_billing_model = if forwarded.is_some() || group_forwarded {
            None
        } else if use_result_price {
            (billing_model != target).then_some(billing_model)
        } else {
            channel_billing_model
                .map(|m| super::model_names::outbound_model(platform, m))
                .or(Some(billing_model))
                .filter(|price| *price != target)
        };
        // An unsupported OAuth mapping must not displace another eligible paid route.
        if (messages_ingress
            || transform_oauth
            || use_result_price
            || super::cn_protocol::is_cn_provider(platform)
            || matches!(platform, "opencode_go" | "grok"))
            && !provider_text
            && priced_model.is_some_and(|priced| {
                !priced(target)
                    || (!use_result_price && separate_billing_model.is_some_and(|m| !priced(m)))
            })
        {
            continue;
        }
        if !model_name(target)
            || retired(target)
            || platform == "openai"
                && (image.is_some()
                    || responses_image
                    || http_selection_model.is_some_and(crate::image_request::native_model)
                    || crate::image_request::native_model(target)
                    || crate::image_request::native_model(model))
                && super::temp_rules::exact_model_blocked(
                    Some(&extra),
                    super::openai_health::IMAGE_FAMILY,
                    now.timestamp_micros(),
                )
            || platform == "openai"
                && model != target
                && super::temp_rules::exact_model_blocked(
                    Some(&extra),
                    model,
                    now.timestamp_micros(),
                )
            || super::temp_rules::exact_model_blocked(Some(&extra), target, now.timestamp_micros())
        {
            continue;
        }
        let Some(transient_key) = Key::new(&id, target, &credential_tag, parent_tag.as_deref())
        else {
            continue;
        };
        if transient.blocked(&transient_key, std::time::Instant::now()) {
            continue;
        }
        if super::cn_protocol::is_cn_provider(platform)
            && private
                .credentials
                .get("base_url")
                .is_some_and(|v| !v.is_string())
        {
            continue;
        }
        let (protocol, base) = if platform == "opencode_go" {
            let protocol = match Protocol::resolve(&private.credentials, target) {
                Err(_) => continue,
                Ok(protocol) => protocol,
            };
            (protocol, protocol.base(&private.credentials))
        } else if (chat || provider_http)
            && let Some(route) =
                super::cn_protocol::chat_route(platform, &private.credentials, &extra)
        {
            route
        } else {
            let base = match private.credentials.get("base_url") {
                None => "",
                Some(value) => match value.as_str() {
                    Some(base) => base,
                    None => continue,
                },
            };
            let protocol = if (platform != "grok" || messages_ingress)
                && (chat || responses_bridge || messages_ingress || responses_image)
                && !oauth
                && super::responses_probe::uses_chat(Some(&extra))
            {
                Protocol::Chat
            } else {
                Protocol::Responses
            };
            (protocol, base)
        };
        let stateless_responses =
            matches!(platform, "deepseek" | "kimi" | "minimax" | "opencode_go")
                && private
                    .credentials
                    .get("api_protocol")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    == Some("responses");
        let protocol = if provider_http
            && !messages_ingress
            && !chat
            && super::cn_protocol::is_cn_provider(platform)
            && !stateless_responses
            && protocol != Protocol::Messages
        {
            Protocol::Chat
        } else {
            protocol
        };
        let supported = messages_ingress
            || !provider_http
            || chat
            || responses_bridge
            || protocol == Protocol::Responses;
        if !supported || responses_image && protocol != Protocol::Responses {
            continue;
        }
        // The pinned Chat sender handles Chat, Messages and Responses ingress.
        // Its wire format has no Responses snapshot. Only the Responses sender
        // compares that snapshot, including when the client submitted Chat.
        let request_integrity = match (configured.filter(|_| responses_text), protocol) {
            (mode, Protocol::Responses) => mode,
            (None, _) => None,
            (Some(_), Protocol::Chat) if kind == "apikey" => None,
            _ => continue,
        };
        let size = if let Some(request) = image.filter(|_| !grok_image) {
            if request.capability(target).is_err()
                || codex_oauth
                    && request.capability(target) == Ok(crate::image_request::Capability::ApiKey)
            {
                continue;
            }
            Some(request.size.as_str())
        } else {
            responses_size
        };
        let image_rank = if let Some(size) = size {
            let Some(rank) =
                super::openai_image_sizes::rank(extra.get(super::openai_image_sizes::KEY), size)
            else {
                continue;
            };
            rank
        } else {
            0
        };
        let destination = if let Some(id) = lookup {
            Destination::grok_video_status(
                &transport,
                base,
                grok_default.filter(|_| oauth),
                &store.8.url_allowlist,
                id,
            )
        } else if let Some(request) = image.filter(|_| grok_image) {
            Destination::grok(
                &transport,
                base,
                grok_default.filter(|_| oauth),
                &store.8.url_allowlist,
                request
                    .media_path()
                    .strip_prefix("/v1")
                    .expect("Images endpoint"),
            )
        } else if let Some(request) = image.filter(|_| codex_oauth) {
            Destination::codex_image(&transport, request.endpoint)
        } else if let Some(request) = image {
            Destination::select(
                &transport,
                platform,
                base,
                &store.8.url_allowlist,
                request
                    .endpoint
                    .path()
                    .strip_prefix("/v1")
                    .expect("Images endpoint"),
            )
        } else if standalone == Some(Standalone::AlphaSearch) && codex_oauth {
            Destination::codex(&transport).map(|mut dest| {
                if !super::refresh::openai::personal(auth_fields) {
                    dest.url.set_path("/backend-api/codex/alpha/search");
                }
                dest
            })
        } else if let Some(endpoint) = standalone {
            match endpoint {
                Standalone::SystemOne => {
                    Destination::systemone(&transport, base, &store.8.url_allowlist)
                }
                Standalone::GrokSearch | Standalone::VoiceHttp => Destination::grok(
                    &transport,
                    base,
                    grok_default.filter(|_| oauth),
                    &store.8.url_allowlist,
                    if endpoint == Standalone::VoiceHttp {
                        "/custom-voices"
                    } else {
                        "/responses"
                    },
                ),
                Standalone::AlphaSearch | Standalone::Embeddings => Destination::select(
                    &transport,
                    platform,
                    base,
                    &store.8.url_allowlist,
                    if endpoint == Standalone::Embeddings {
                        "/embeddings"
                    } else {
                        "/alpha/search"
                    },
                ),
            }
        } else if count_tokens && platform == "openai" {
            Destination::select(
                &transport,
                platform,
                if oauth { "" } else { base },
                &store.8.url_allowlist,
                "/responses/input_tokens",
            )
        } else if grok_oauth {
            Destination::grok(
                &transport,
                base,
                grok_default,
                &store.8.url_allowlist,
                protocol.path(),
            )
        } else if codex_oauth {
            Destination::codex(&transport)
        } else {
            Destination::select(
                &transport,
                platform,
                base,
                &store.8.url_allowlist,
                protocol.path(),
            )
        };
        let Some(destination) = destination else {
            continue;
        };
        let oauth_state = grok_state
            .or_else(|| codex_oauth.then(|| super::refresh::dispatch::state(auth_fields, now)));
        let bearer = protocol != Protocol::Messages
            || super::dispatch::uses_bearer(
                base,
                extra
                    .get("anthropic_apikey_auth_scheme")
                    .and_then(Value::as_str),
            );
        let token = auth_fields
            .get(if oauth { "access_token" } else { "api_key" })
            .and_then(Value::as_str)
            .map(|s| if oauth { s.trim() } else { s })
            .filter(|s| {
                !s.is_empty()
                    && (oauth || s.len() <= 4096)
                    && s.bytes().all(|b| b.is_ascii_graphic())
            })
            .and_then(|s| {
                if bearer {
                    HeaderValue::from_str(&format!("Bearer {s}")).ok()
                } else {
                    HeaderValue::from_str(s).ok()
                }
            })
            .map(|mut v| {
                v.set_sensitive(true);
                v
            });
        if token.is_none() && !matches!(oauth_state, Some(TokenState::Renew | TokenState::Expired))
        {
            continue;
        }
        let mut overrides =
            if grok_oauth && !grok_image && standalone != Some(Standalone::VoiceHttp) {
                HeaderMap::new()
            } else if codex_oauth {
                let Some(mut headers) = super::codex_catalog::account_headers(auth_fields) else {
                    continue;
                };
                if (image.is_some() || standalone.is_some())
                    && let Some(ua) = auth_fields
                        .get("user_agent")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                {
                    let Ok(value) = HeaderValue::from_str(ua) else {
                        continue;
                    };
                    headers.insert(axum::http::header::USER_AGENT, value);
                }
                headers
            } else {
                super::header_overrides::effective(&private.credentials)
            };
        let support = if compact && platform == "openai" {
            match extra
                .get(COMPACT_MODE)
                .and_then(Value::as_str)
                .map(str::trim)
            {
                Some(mode) if mode.eq_ignore_ascii_case("force_on") => Some(true),
                Some(mode) if mode.eq_ignore_ascii_case("force_off") => Some(false),
                _ => extra.get(COMPACT_SUPPORTED).and_then(Value::as_bool),
            }
        } else {
            Some(true)
        };
        if support == Some(false) {
            compact_blocked = true;
            continue;
        }
        let bound = session_preference.filter(|p| p.account_id == id);

        // Eligibility above already rejected a bound account that cannot serve an
        // explicit size. An eligible binding joins the first automatic-size pass.
        let image_rank = if bound.is_some() { 0 } else { image_rank };

        if standalone.is_some()
            && !overrides.contains_key(axum::http::header::USER_AGENT)
            && let Some(ua) = auth_fields
                .get("user_agent")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
        {
            let Ok(value) = HeaderValue::from_str(ua) else {
                continue;
            };
            overrides.insert(axum::http::header::USER_AGENT, value);
        }
        if !matches!(scan, Scan::Resolve(_)) {
            let last_use = last_scheduled
                .map(|s| s.saturating_mul(1_000_000))
                .max(last_used_us)
                .or_else(|| {
                    chrono::DateTime::parse_from_rfc3339(created_at.as_deref()?)
                        .ok()
                        .map(|t| t.timestamp_micros())
                })
                .unwrap_or(0);
            let Scan::Rank(candidates) = &mut scan else {
                unreachable!()
            };
            let mut item = scheduler::Candidate {
                previous: scheduling.and_then(|s| s.previous_account) == Some(id.as_str()),
                bound: bound.is_some(),
                priority,
                image_rank,
                compact_unknown: support.is_none(),
                last: last_use,
                busy: false,
                load: 0.,
                quota: 0.,
                score: 0.,
                reset: None,
                reset_rank: 0.,
                waiting: 0,
                id,
            };
            item.observe(
                store,
                transient,
                scheduler::Observation {
                    key: &transient_key,
                    extra: &extra,
                    now,
                    occupied,
                    live: live_slots,
                    limit: concurrency,
                    held: held_slot == Some(item.id.as_str()),
                },
            );
            candidates.push(item);
            continue;
        }
        let account = Account {
            scheduled_slot: None,
            session_bound: platform == "openai" && bound.is_some(),
            remaining_slots: if concurrency > 0 {
                (concurrency - live_slots).max(0)
            } else {
                i64::MAX
            },
            request_integrity,
            ws_mode,
            strip_image_tools: platform == "openai" && strips_image_tools(&extra),
            grok_image_probe,
            platform,
            protocol,
            token_header: if bearer {
                axum::http::header::AUTHORIZATION
            } else {
                axum::http::HeaderName::from_static("x-api-key")
            },
            stateless_responses,
            opencode_go_plan: platform == "opencode_go"
                && private
                    .credentials
                    .get("account_mode")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    != Some("zen"),
            messages_output_cap: (messages_ingress
                && super::dispatch::ollama_base(base)
                && target.to_ascii_lowercase().starts_with("deepseek-"))
            .then(|| u64::try_from(provider_cap).ok().filter(|n| *n > 0))
            .flatten(),
            ollama_usage_group: super::ollama::group(
                &store.1,
                platform,
                &kind,
                &private.credentials,
            ),
            efforts: super::models::model_map(private.credentials.get("model_reasoning_efforts")),
            id,
            chat_reasoning: platform == "openai"
                && kind == "apikey"
                && (extra.get(CHAT_REASONING) == Some(&Value::Bool(true))
                    || extra
                        .get(super::bulk_openai::MODE)
                        .is_some_and(|mode| mode == "force_chat_completions")
                        && (super::dispatch::ollama_base(base)
                            || [
                                "ollama_cloud_usage_session",
                                "ollama_cloud_usage_auto_refresh",
                                "ollama_cloud_usage_snapshot",
                            ]
                            .iter()
                            .any(|key| extra.contains_key(*key)))),
            chat_session_id: platform == "openai"
                && kind == "apikey"
                && extra.get(CHAT_SESSION_ID) == Some(&Value::Bool(true)),
            ignore_default_tier: platform == "openai"
                && (oauth
                    || kind == "apikey"
                        && super::bulk_openai::custom_endpoint(&private.credentials)
                        && extra
                            .get(super::bulk_openai::IGNORE_DEFAULT_TIER)
                            .and_then(Value::as_bool)
                            == Some(true)),
            long_context_billing: platform == "grok"
                || parent
                    .as_ref()
                    .map_or(Some(&extra), |p| p.extra.as_ref())
                    .and_then(|e| e.get(super::bulk_openai::LONG_CONTEXT))
                    .and_then(Value::as_bool)
                    == Some(true),
            grok_previous_rate: rate_limited_at.zip(rate_limit_reset_at),
            grok_observed_at: (platform == "grok")
                .then(|| super::grok_quota::passive::observed_at(&extra))
                .flatten(),
            meter_quota,
            images_url_to_base64: platform == "openai"
                && kind == "apikey"
                && extra.get(IMAGES_URL_TO_BASE64).and_then(Value::as_bool) == Some(true),
            transient_key,
            credential_tag,
            grok_grant_tag: None,
            parent_credential: parent_id.zip(parent_tag),
            handled_codes: super::dispatch::handled_codes(&private.credentials),
            rules: super::temp_rules::read(&private.credentials),
            pool: super::dispatch::pool::PoolMode::read(&private.credentials),
            request_id_header: extra
                .get(super::dto::REQUEST_ID_HEADER)
                .and_then(|v| super::dto::request_id_header(v).ok().flatten())
                .and_then(|s| axum::http::HeaderName::from_bytes(s.as_bytes()).ok()),
            destination,
            proxy: None,
            token,
            oauth: oauth_state,
            transform_oauth,
            flatten_namespaces: codex_oauth
                && extra.get(FLATTEN_NAMESPACES) == Some(&Value::Bool(true)),
            messages_namespace: None,
            search_needs_metadata: standalone == Some(Standalone::AlphaSearch)
                && codex_oauth
                && super::refresh::openai::needs_pat_metadata(auth_fields),
            passthrough,
            refreshable: auth_fields
                .get("refresh_token")
                .and_then(Value::as_str)
                .is_some_and(|v| !v.trim().is_empty()),
            overrides,
            model: target.into(),
            billing_model: separate_billing_model.map(str::to_owned),
            forward_billing: if forwarded.is_some() || group_forwarded {
                ForwardBilling::OutboundOnly
            } else if (messages_ingress
                || chat
                || protocol == Protocol::Chat
                || !passthrough
                || standalone == Some(Standalone::Embeddings))
                && matches!(transport, Transport::Http(..))
            {
                ForwardBilling::AccountMapped
            } else {
                ForwardBilling::Unspecified
            },
            integrity_model_mapping: if codex_oauth && request_integrity.is_some() {
                rules
            } else {
                BTreeMap::new()
            },
            concurrency,
            preserve_session_binding: false,
        };
        selected = Some((account, proxy_id));
        break;
    }
    drop(rows);
    store
        .2
        .grok_free_quota
        .refresh(&store.0, free_policy, missing_usage);
    let Some((mut account, proxy_id)) = selected else {
        return Ok((None, compact_blocked));
    };
    if grok_bridge && account.oauth.is_some() {
        account.grok_grant_tag = Some(super::refresh::grok::grant_tag(db, &account.id).await?);
    }
    if let Some(proxy_id) = proxy_id {
        account.proxy = Some(
            crate::proxies::ForwardProxy::load(db, &store.1, &proxy_id)
                .await
                .map_err(|_| sqlx::Error::Protocol("unreadable account proxy".into()))?,
        );
    }
    if (messages_ingress
        || standalone == Some(Standalone::AlphaSearch)
            && account.destination.url.path() == "/backend-api/codex/responses")
        && account.oauth.is_some()
    {
        account.messages_namespace =
            Some(messages_namespace(db, store, account.credential_owner().0).await?);
    }
    Ok((Some(account), false))
}
// Called within the admission transaction after the final candidate is known.
async fn messages_namespace(
    db: &mut SqliteConnection,
    store: &Store,
    id: &str,
) -> Result<String, sqlx::Error> {
    let envelope: Vec<u8> =
        sqlx::query_scalar("SELECT envelope FROM upstream_account_data WHERE account_id=?")
            .bind(id)
            .fetch_one(&mut *db)
            .await?;
    let mut private = crypto::open(&store.1, id, &envelope)
        .map_err(|_| sqlx::Error::Protocol("unreadable account policy".into()))?;
    let text = |k: &str| {
        private
            .credentials
            .get(k)
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
    };
    let account = text("chatgpt_account_id");
    if !account.is_empty() {
        let user = text("chatgpt_user_id");
        return Ok(if user.is_empty() {
            format!("chatgpt:{account}")
        } else {
            format!("chatgpt:{account}:user:{user}")
        });
    }
    let extra = private.extra.get_or_insert_with(Map::new);
    let field = "codex_fingerprint_seed";
    if let Some(seed) = extra.get(field).and_then(Value::as_str).map(str::trim)
        && uuid::Uuid::parse_str(seed).is_ok_and(|v| !v.is_nil() && v.to_string() == seed)
    {
        return Ok(format!("seed:{seed}"));
    }
    let seed = uuid::Uuid::new_v4().to_string();
    extra.insert(field.to_owned(), seed.clone().into());
    let sealed = crypto::seal(&store.1, id, &private)
        .map_err(|_| sqlx::Error::Protocol("unable to save account session identity".into()))?;
    sqlx::query("UPDATE upstream_account_data SET envelope=? WHERE account_id=?")
        .bind(sealed)
        .bind(id)
        .execute(db)
        .await?;
    Ok(format!("seed:{seed}"))
}
pub(crate) fn model_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_./:".contains(&b))
}
pub(super) fn supports_oauth_protection(extra: &Map<String, Value>, native_http: bool) -> bool {
    // v0.0.103 resolveCodexFingerprintIDs returns nil for legacy accounts
    // without a seed. No identity rewrite applies in that case. Never silently
    // drop a persisted identity, a specialized transport or integrity checks.
    let legacy_session = native_http
        && !extra.contains_key("codex_fingerprint_seed")
        && extra
            .get("codex_fingerprint_mode")
            .is_some_and(|v| v == "session");
    (!(extra.contains_key("anti_degrade")
        || extra.get("anti_degradation") == Some(&Value::Bool(true)))
        || super::protection::native_concurrency(extra))
        && extra
            .get("codex_fingerprint_mode")
            .is_none_or(|v| v.is_null() || v == "off" || legacy_session)
        && extra
            .get("enable_tls_fingerprint")
            .is_none_or(|v| v.is_null() || v == false)
        && extra
            .get("proxy_mode")
            .is_none_or(|v| v.is_null() || v == "fixed")
}

fn known_policy(
    e: &serde_json::Map<String, serde_json::Value>,
    raw_chat: bool,
    platform: &str,
    oauth_socket: bool,
) -> bool {
    if e.get(super::bulk_openai::LONG_CONTEXT)
        .is_some_and(|v| !v.is_boolean())
    {
        return false;
    }
    if e.get(super::bulk_openai::MODE).is_some_and(|v| {
        !(v.is_null()
            || matches!(v.as_str(), Some("auto" | "force_responses"))
            || raw_chat && v == "force_chat_completions")
    }) {
        return false;
    }
    if e.get("model_rate_limits")
        .is_some_and(|v| !v.is_null() && !v.is_object())
    {
        return false;
    }
    e.keys().all(|k| {
        oauth_socket
            && match k.as_str() {
                OAUTH_MODE | OAUTH_ENABLED | "privacy_mode" => true,
                "codex_cli_only" | "enable_tls_fingerprint" => e[k].is_null() || e[k] == false,
                "codex_fingerprint_mode" => e[k].is_null() || e[k] == "off",
                "proxy_mode" => e[k].is_null() || e[k] == "fixed",
                _ => false,
            }
            // API keys can carry a migrated privacy observation too. The group gate
            // above still requires an exact training_off value when configured.
            || platform == "openai" && k == "privacy_mode" && (e[k].is_null() || e[k].is_string())
            || platform == "openai"
                && matches!(
                    k.as_str(),
                    super::bulk_openai::IGNORE_DEFAULT_TIER | CHAT_SESSION_ID | CHAT_REASONING
                )
                && e[k].is_boolean()
            || platform == "grok"
                && (super::grok_quota::passive::SCHEDULER_FIELDS.contains(&k.as_str())
                    || super::refresh::grok::REAUTH_FIELDS.contains(&k.as_str()))
            || platform == "grok"
                && matches!(
                    k.as_str(),
                    super::grok_media::KEY
                        | "upstream_model_catalog"
                        | "upstream_model_metadata"
                        | "grok_observed_models"
                        | "grok_usage_snapshot"
                        | "grok_quota_snapshot"
                        | "grok_billing_snapshot"
                        | "subscription_tier"
                )
            || ((platform == "opencode_go" || super::cn_protocol::is_cn_provider(platform))
                && k == "anthropic_apikey_auth_scheme")
            || (platform == "opencode_go" && k == "opencode_go_balance_low")
            || super::quota::known_field(k)
            || super::ollama::MANAGED_FIELDS.contains(&k.as_str())
            || matches!(
                k.as_str(),
                super::opencode::usage::AUTO | super::opencode::usage::SNAPSHOT
            )
            || super::scheduling_threshold::CODEX_USAGE_FIELDS.contains(&k.as_str())
            || COMPACT_OBSERVATIONS.contains(&k.as_str())
            || (platform == "openai"
                && (matches!(
                    k.as_str(),
                    IMAGES_URL_TO_BASE64 | IMAGE_POLICY | IMAGE_BRIDGE | LEGACY_IMAGE_BRIDGE
                ) || PASSTHROUGH_FLAGS.contains(&k.as_str())
                    || (k == "openai"
                        && e[k].as_object().is_some_and(|m| {
                            m.keys().all(|key| {
                                matches!(
                                    key.as_str(),
                                    IMAGE_POLICY | IMAGE_BRIDGE | LEGACY_IMAGE_BRIDGE
                                )
                            })
                        }))))
            || (oauth_socket
                && (super::openai_quota::options::KEYS.contains(&k.as_str())
                    || super::openai_quota::CACHE_KEYS.contains(&k.as_str())))
            || QUOTA_THRESHOLDS.contains(&k.as_str())
            || QUOTA_DISABLED.contains(&k.as_str())
            || FLAGS.contains(&k.as_str())
            || matches!(
                k.as_str(),
                "openai_ws_force_http"
                    | super::bulk_openai::MODE
                    | super::bulk_openai::LONG_CONTEXT
                    | MODE
                    | "model_rate_limits"
                    | COMPACT_MODE
                    | super::openai_image_sizes::KEY
                    | "openai_responses_supported"
                    | super::dto::REQUEST_ID_HEADER
                    | "upstream_billing_probe_enabled"
                    | "upstream_billing_rate_sync_enabled"
                    | "upstream_billing_probe"
            )
    })
}
fn http_mode(e: &Map<String, Value>, oauth_socket: bool) -> bool {
    known_policy(e, false, "openai", oauth_socket)
        && (e.get(super::bulk_openai::MODE).and_then(Value::as_str) == Some("force_responses")
            || e.get("openai_responses_supported").and_then(Value::as_bool) != Some(false))
}

#[cfg(test)]
mod legacy_session_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn seedless_session_only_uses_native_http_with_compatible_transport() {
        let extra = json!({"codex_fingerprint_mode":"session","request_integrity_mode":"enforce"});
        let fields = extra.as_object().unwrap();
        assert!(supports_oauth_protection(fields, true));
        assert!(!supports_oauth_protection(fields, false));
        assert!(matches!(
            super::super::protection::Check::effective("openai", "oauth", fields),
            Some(super::super::protection::Check::Enforce)
        ));
        for (key, value) in [
            ("codex_fingerprint_seed", json!(uuid::Uuid::new_v4())),
            ("enable_tls_fingerprint", json!(true)),
            ("proxy_mode", json!("random")),
            ("codex_fingerprint_mode", json!("full")),
            ("anti_degradation", json!(true)),
        ] {
            let mut policy = fields.clone();
            policy.insert(key.into(), value);
            assert!(!supports_oauth_protection(&policy, true));
        }
    }
}
