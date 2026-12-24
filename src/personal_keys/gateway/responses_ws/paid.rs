//! Metered Responses turns. Terminal evidence is persisted before delivery.
mod client_tools;
mod grok;
mod replay;
use super::super::response_model::Observation;
use super::super::{
    Error, Tariff,
    error_events::{Attempt, Provider},
    messages::{self, Admission, Claim},
    settlement,
    usage::Authorized,
};
use super::{
    Account, Gateway, Result, invalid,
    wire::{In, Live, upstream},
};
use axum::extract::ws::{CloseFrame, Message, WebSocket, close_code};
use futures_util::{SinkExt, StreamExt, stream::SplitSink};
pub(super) use replay::Replay;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::time::{Duration, Instant, SystemTime};
use tokio::time::timeout;
const MAX_BYTES: usize = 8 * 1024 * 1024;

#[derive(Default, Deserialize)]
pub(super) struct Turn {
    #[serde(flatten)]
    passthrough_fields: Map<String, Value>,
    #[serde(skip)]
    requested_effort: Option<&'static str>,
    #[serde(skip)]
    pub(super) empty_warmup: bool,
    r#type: String,
    #[serde(default, deserialize_with = "super::wire::present_value")]
    pub(super) service_tier: Option<Value>,
    pub model: String,
    #[serde(default, deserialize_with = "super::wire::present_value")]
    input: Option<Value>,
    #[serde(default, deserialize_with = "super::wire::present_value")]
    prompt_cache_key: Option<Value>,
    #[serde(default, deserialize_with = "super::wire::present_value")]
    prompt_cache_retention: Option<Value>,
    #[serde(default, deserialize_with = "super::wire::present_value")]
    tools: Option<Value>,
    #[serde(default, deserialize_with = "super::wire::present_value")]
    size: Option<Value>,
    #[serde(default, deserialize_with = "super::wire::present_value")]
    tool_choice: Option<Value>,
    #[serde(default, deserialize_with = "super::wire::present_value")]
    parallel_tool_calls: Option<Value>,
    #[serde(default)]
    client_metadata: Option<Map<String, Value>>,
    #[serde(default)]
    reasoning: Option<Map<String, Value>>,
    #[serde(default)]
    reasoning_effort: Option<String>,
    #[serde(default)]
    max_output_tokens: Option<u64>,
    #[serde(default)]
    instructions: Option<String>,
    #[serde(default)]
    event_id: Option<String>,
    #[serde(default)]
    pub(super) previous_response_id: Option<String>,
    #[serde(default)]
    generate: Option<bool>,
    #[serde(default)]
    stream: Option<bool>,
    #[serde(default, deserialize_with = "super::wire::present_value")]
    stream_options: Option<Value>,
    #[serde(default, deserialize_with = "super::wire::present_value")]
    store: Option<Value>,
}
pub(super) fn inferred_tool_anchor<'a>(
    body: &Map<String, Value>,
    tip: Option<&'a Anchor>,
) -> Option<&'a str> {
    let tip = tip?;
    if body
        .get("previous_response_id")
        .is_some_and(|id| !id.is_null())
        || body
            .get("store")
            .is_some_and(|v| v.as_bool() != Some(false))
        || !body
            .get("input")
            .is_some_and(client_tools::needs_tool_anchor)
    {
        return None;
    }
    Some(&tip.id)
}

impl Turn {
    pub(super) fn warmup(
        model: String,
        service_tier: Option<Value>,
        input: Option<Value>,
        store: Option<Value>,
    ) -> Self {
        Self {
            r#type: "response.create".into(),
            generate: Some(false),
            empty_warmup: true,
            model,
            service_tier,
            input,
            store,
            ..Self::default()
        }
    }
    pub(super) fn is_warmup(&self) -> bool {
        self.generate == Some(false)
    }

    pub(super) fn parse(text: &str, session_input: bool) -> Result<Self> {
        let v: Self = serde_json::from_str(text).map_err(|_| invalid())?;
        let image = v
            .tools
            .as_ref()
            .and_then(Value::as_array)
            .is_some_and(|tools| tools.iter().any(|t| t["type"] == "image_generation"));
        if v.size
            .as_ref()
            .is_some_and(|size| !image || !(size.is_null() || size.is_string()))
            || v.r#type != "response.create"
            || !super::openai_ws::model_name(&v.model)
            || v.prompt_cache_key
                .as_ref()
                .is_some_and(|v| !(v.is_string() || v.is_null()))
            || v.prompt_cache_retention
                .as_ref()
                .is_some_and(|v| !(v.is_string() || v.is_null()))
            || v.stream_options
                .as_ref()
                .is_some_and(|opts| !(opts.is_object() || opts.is_null()))
            || v.store.as_ref().is_some_and(|value| !value.is_boolean())
            || !super::passthrough::request_fields(&v.passthrough_fields)
            || v.stream == Some(false)
            || v.max_output_tokens == Some(0)
            || !v.valid_turn_input(session_input)
            || v.tools
                .as_ref()
                .is_some_and(|t| !t.is_null() && !client_tools::turn_list(t) && !grok_tool_list(t))
            || v.tool_choice
                .as_ref()
                .is_some_and(|c| !client_tools::choice(c, image) && !grok_search_tool(c))
            || v.parallel_tool_calls
                .as_ref()
                .is_some_and(|v| !(v.is_null() || v.is_boolean()))
            || v.event_id.as_deref().is_some_and(|s| !valid_id(s))
            || v.previous_response_id.as_deref().is_some_and(|s| {
                !((s.starts_with("resp_") && s.len() > 5 || grok_uuid(s)) && valid_id(s))
            })
        {
            return Err(invalid());
        }
        Ok(v)
    }
    fn input_items(&self) -> &[Value] {
        match self.input.as_ref() {
            None => &[],
            Some(Value::Array(items)) => items,
            Some(item) => std::slice::from_ref(item),
        }
    }

    // A fresh upstream conversation can use only context supplied by this
    // client. Every result must have its own call, regardless of input order.
    pub(super) fn can_rebuild_first_input(&self) -> bool {
        let items = self.input_items();
        if !super::lite::local_references(items) {
            return false;
        }
        if !items.iter().any(client_tools::is_output) {
            return true;
        }
        let contexts: std::collections::HashSet<_> = items
            .iter()
            .filter(|item| client_tools::is_call(item) || item["type"] == "item_reference")
            .filter_map(|item| {
                let field = if item["type"] == "item_reference" {
                    "id"
                } else {
                    "call_id"
                };
                item[field]
                    .as_str()
                    .map(str::trim)
                    .filter(|id| !id.is_empty())
            })
            .collect();
        items
            .iter()
            .filter(|item| client_tools::is_output(item))
            .all(|item| {
                item["call_id"]
                    .as_str()
                    .is_some_and(|id| contexts.contains(id.trim()))
            })
    }

    fn valid_turn_input(&self, session_input: bool) -> bool {
        let anchored = self.previous_response_id.is_some();
        let Some(input) = self.input.as_ref() else {
            return anchored || session_input;
        };
        let message_input = |item: &Value| {
            item.as_str().is_some_and(|s| !s.is_empty())
                || text_message(item, false)
                || item["type"] == "input_text"
                    && item["text"].is_string()
                    && item.as_object().is_some_and(|fields| fields.len() == 2)
        };
        let Some(items) = input.as_array() else {
            if super::passthrough::audio::message(input) {
                return message_fields(input, false, true);
            }
            return message_input(input)
                || super::http::grok::tool_output(input)
                || input.is_null() && (anchored || session_input);
        };
        if items.is_empty() {
            return self.is_warmup() || anchored || session_input;
        }
        (super::lite::local_references(items) || anchored && client_tools::valid_references(items))
            && items.iter().all(|item| {
                if super::passthrough::audio::message(item) {
                    return message_fields(item, false, true);
                }
                message_input(item)
                    || super::astra::configuration_update(item)
                    || vision_input(item)
                    || super::http::compaction_trigger(item)
                    || client_tools::history(item)
                    || super::http::grok::tool_output(item)
                    || grok_additional_tools(item)
                    || super::http::grok::compact_history(item)
            })
    }

    fn effective_effort(&self, model: &str) -> Option<&'static str> {
        let explicit = self
            .reasoning
            .as_ref()
            .and_then(|r| r.get("effort"))
            .and_then(Value::as_str)
            .or(self.reasoning_effort.as_deref());
        super::effort::effective(explicit, &[model, &self.model])
    }

    pub(super) fn requires_passthrough(&self) -> bool {
        self.passthrough_fields
            .keys()
            .any(|key| !super::codex_adapter::codex_option(key))
            || self.store == Some(Value::Bool(true))
            || self
                .input_items()
                .iter()
                .any(super::passthrough::audio::message)
    }

    pub(super) fn requires_grok(&self) -> bool {
        self.input
            .as_ref()
            .is_some_and(super::http::grok::tool_output)
            || self.previous_response_id.as_deref().is_some_and(grok_uuid)
            || self
                .input
                .as_ref()
                .and_then(Value::as_array)
                .is_some_and(|items| {
                    items.iter().any(|item| {
                        super::http::grok::tool_output(item) && !client_tools::history(item)
                            || grok_additional_tools(item)
                            || super::http::grok::compact_history(item)
                                && !client_tools::history(item)
                    })
                })
            || self.tools.as_ref().is_some_and(|v| {
                v.as_array()
                    .is_some_and(|tools| tools.iter().any(grok_search_tool))
            })
            || self.tool_choice.as_ref().is_some_and(grok_search_tool)
    }

    pub(super) fn context(
        &self,
        tip: Option<&Anchor>,
        conversation: &super::passthrough::Conversation,
    ) -> Result<(u64, bool)> {
        let anchor = match self.previous_response_id.as_deref() {
            None if conversation.bytes == 0 => None,
            None => tip,
            Some(id) => Some(
                tip.filter(|t| t.id == id && t.model == self.model)
                    .ok_or_else(|| {
                        Error::new(
                            400,
                            "invalid_request_error",
                            "Previous response is not the current response on this connection",
                        )
                    })?,
            ),
        };
        let staged_images = conversation.has_images();
        Ok(match anchor {
            Some(t) => {
                // The terminal meter already includes items staged before this
                // generation. Items appended while it ran belong to the next one.
                let extra = conversation.new_bytes();
                (
                    t.tokens.saturating_add(extra as u64),
                    t.has_images || staged_images,
                )
            }
            None => (conversation.bytes as u64, staged_images),
        })
    }
    fn parameters(&self, model: &str) -> Map<String, Value> {
        let mut p = Map::from_iter([
            ("type".into(), json!("response.create")),
            ("model".into(), json!(model)),
            ("stream".into(), json!(true)),
        ]);
        if !self.is_warmup() || self.store.is_some() {
            p.insert("store".into(), self.store.clone().unwrap_or(false.into()));
        }
        for (field, value) in [
            ("prompt_cache_key", &self.prompt_cache_key),
            ("prompt_cache_retention", &self.prompt_cache_retention),
            ("tools", &self.tools),
            ("size", &self.size),
            ("tool_choice", &self.tool_choice),
            ("parallel_tool_calls", &self.parallel_tool_calls),
            ("stream_options", &self.stream_options),
        ] {
            if let Some(value) = value {
                p.insert(field.into(), value.clone());
            }
        }
        p.extend(self.passthrough_fields.clone());
        if let Some(metadata) = &self.client_metadata {
            p.insert("client_metadata".into(), json!(metadata));
        }
        if let Some(tier) = &self.service_tier {
            p.insert("service_tier".into(), tier.clone());
        }
        if let Some(n) = self.max_output_tokens {
            p.insert("max_output_tokens".into(), json!(n));
        }
        if let Some(reasoning) = &self.reasoning {
            p.insert("reasoning".into(), json!(reasoning));
        }
        if let Some(value) = &self.reasoning_effort {
            p.insert("reasoning_effort".into(), json!(value));
        }
        if let Some(v) = &self.instructions {
            p.insert("instructions".into(), json!(v));
        }
        p
    }

    // The request tag doubles as a protocol event ID. Keep wire metadata
    // separate from the persisted idempotency digest used by existing clients.
    fn add_event_fields(&self, fields: &mut Map<String, Value>) {
        if let Some(id) = &self.event_id {
            fields.insert("event_id".into(), json!(id));
        }
        if let Some(generate) = self.generate {
            fields.insert("generate".into(), generate.into());
        }
    }

    pub(super) fn payload(&self, model: &str) -> Map<String, Value> {
        let mut p = self.parameters(model);
        if let Some(input) = &self.input {
            p.insert("input".into(), input.clone());
        }
        if let Some(id) = &self.previous_response_id {
            p.insert("previous_response_id".into(), json!(id));
        }
        p
    }
    pub(super) fn prepare(
        self,
        account: &Account,
        bridge: bool,
        seed: Option<&super::http::grok::Seed>,
        headers: &axum::http::HeaderMap,
        key_id: &str,
        changed_account: bool,
    ) -> Result<PreparedTurn> {
        let mut payload = self.payload(&account.model);
        let mut codex_context = super::codex_adapter::is_codex(account)
            .then(|| super::codex_adapter::Context::new(account, headers, changed_account));
        let shared_responses = super::codex_adapter::uses_adapter(account);
        if codex_context.is_none()
            && self.passthrough_fields.keys().any(|key| {
                super::codex_adapter::codex_option(key)
                    && !(shared_responses
                        && matches!(key.as_str(), "max_tokens" | "max_completion_tokens"))
            })
        {
            return Err(invalid());
        }
        if account.platform == "openai" {
            super::astra::prepare(&mut payload, &account.model).map_err(|_| invalid())?;
            if account.oauth.is_some() {
                if account.upstream_settings.guardian_review
                    && headers
                        .get("x-codex-guardian")
                        .is_some_and(|v| v == "reviewer")
                {
                    payload.insert("model".into(), Value::String("codex-auto-review".into()));
                }
            }
            if let Some(context) = &mut codex_context {
                context.project(&mut payload);
            }
            if shared_responses && !bridge && self.stream.is_none() {
                payload.remove("stream");
            }
            if codex_context.is_some() {
                let lite = if account.overrides.contains_key(super::lite::HEADER) {
                    super::lite::header(&account.overrides)
                } else {
                    super::lite::header(headers) || super::lite::marked(&payload)
                };
                super::codex_adapter::normalize(&mut payload, lite);
            } else if shared_responses {
                super::codex_adapter::public_body(&mut payload);
            }
            account
                .upstream_settings
                .apply_body(&mut payload)
                .map_err(|reason| Error::new(400, "privacy_policy", reason))?;
        }
        let mut names = super::http::ToolNames::default();
        let grok_effort = if let Some(seed) = seed {
            super::http::grok::prepare_ws(&mut payload, &mut names, seed, key_id)?
        } else {
            None
        };
        if bridge && account.platform == "openai" && account.oauth.is_none() {
            names.lower_declarations(&mut payload)?;
        }
        Ok(PreparedTurn {
            binary: false,
            grok_effort,
            bridge_headers: if bridge {
                headers.clone()
            } else {
                Default::default()
            },
            codex_context,
            bridge,
            turn: self,
            payload,
            names,
        })
    }
    pub(super) fn apply_reasoning(
        &mut self,
        selection: &super::Selection,
    ) -> std::result::Result<(), String> {
        let astra = selection.account.platform == "openai"
            && crate::accounts::model_names::astra63(&selection.account.model);
        if astra {
            super::astra::validate(&self.payload(&self.model), &selection.account.model)
                .map_err(str::to_owned)?;
        }
        self.requested_effort = apply_effort(
            &self.model,
            &mut self.reasoning,
            self.reasoning_effort.as_deref(),
            selection,
        );
        Ok(())
    }
}
pub(super) struct PreparedTurn {
    binary: bool,
    grok_effort: Option<&'static str>,
    bridge_headers: axum::http::HeaderMap,
    codex_context: Option<super::codex_adapter::Context>,
    bridge: bool,
    turn: Turn,
    payload: Map<String, Value>,
    names: super::http::ToolNames,
}

impl PreparedTurn {
    pub(super) fn keep_client_fields(
        &mut self,
        original: &Map<String, Value>,
        binary: bool,
        keep_default_store: bool,
    ) {
        self.binary = binary;
        // Pooling forces stateless storage and streaming. A private websocket
        // already streams and belongs to this client for its entire lifetime.
        for field in ["store", "stream"] {
            if !original.contains_key(field) && !(keep_default_store && field == "store") {
                self.payload.remove(field);
            }
        }
    }

    pub(super) async fn claim(
        &self,
        g: &Gateway,
        auth: &mut Authorized,
        selection: &super::Selection,
        (prior_tokens, prior_images): (u64, bool),
        (original, previous): (&Map<String, Value>, Option<&Claim>),
        pricing: &super::super::profit::RequestPricing,
    ) -> Result<Claim> {
        let pricing_at = pricing.at.timestamp();
        let account = &selection.account;
        let tariff = Tariff::responses(&account.model).ok_or_else(invalid)?;
        let limits = tariff.limits().ok_or_else(invalid)?;
        let max = limits
            .output_cap(
                self.payload
                    .get("max_output_tokens")
                    .and_then(Value::as_u64),
            )
            .ok_or_else(invalid)?;
        let size = serde_json::to_vec(&self.payload)?.len();
        let tier = self
            .turn
            .service_tier
            .as_ref()
            .and_then(Value::as_str)
            .and_then(super::super::ServiceTier::normalize);
        // The native relay measures the incoming turn. The HTTP bridge measures
        // the replayed input actually submitted in its POST.
        let measured = if self.bridge { &self.payload } else { original };
        let mode = messages::MeterMode::ResponsesWs {
            bridge: self.bridge,
            compaction: measured
                .get("input")
                .and_then(Value::as_array)
                .is_some_and(|items| items.iter().any(super::http::compaction_trigger)),
        };
        messages::admit_request(
            &g.store,
            g.zone,
            auth,
            mode,
            Admission {
                grok_search_endpoint: None,
                search_query: None,
                frozen_price: selection.ranked_price.as_ref(),
                image_input: prior_images
                    || account.platform == "grok"
                        && super::http::grok::message_images(self.payload.get("input"))
                    || self.turn.input_items().iter().any(|item| {
                        vision_input(item)
                            || super::passthrough::audio::message(item)
                                && super::passthrough::has_image_part(&item["content"])
                    }),
                allow_response_price: account.forward_billing
                    != crate::accounts::openai_ws::ForwardBilling::OutboundOnly,
                price_catalog: selection.price_catalog.clone(),
                account_long_context: selection.account_long_context(),
                pricing_at,
                previous,
                requested_effort: self.turn.requested_effort,
                effective_effort: if account.platform == "grok" {
                    self.grok_effort
                } else {
                    self.turn.effective_effort(&account.model)
                },
                group_long_context: selection.group_long_context,
                group_rules: &[],
                chat_platform: (account.platform == "grok").then_some("grok"),
                chat_upstream: None,
                responses_upstream: None,
                provider_messages: false,
                responses_http: None,
                native_compaction_v2: false,
                compact: None,
                tariff: selection
                    .billing_tariff()
                    .ok_or_else(invalid)?
                    .at_request_time(pricing_at, tier),
                channel: selection.channel.clone(),
                missing_price: selection.missing_price,
                quote_model: selection.quote_model.as_deref(),
                billing_model: account.billing_model.as_deref(),
                channel_model: selection.channel_model.as_deref(),
                free_openai_fast: selection.group_tiers.free_openai_fast,
                tier,
                token: self.turn.event_id.as_deref(),
                payload: original,
                requested: &self.turn.model,
                target: &account.model,
                account: &account.id,
                meter_account: account.meter_quota,
                estimated_input: (size as u64).saturating_add(prior_tokens).min(limits.input),
                max,
            },
        )
        .await
    }
}

fn usage_effort(
    reasoning: Option<&Map<String, Value>>,
    legacy: Option<&str>,
    models: &[&str],
) -> Option<&'static str> {
    let explicit = reasoning
        .and_then(|r| r.get("effort"))
        .filter(|v| !v.is_null())
        .map(|v| v.as_str().unwrap_or("unknown").trim())
        .filter(|s| !s.is_empty())
        .or_else(|| legacy.map(str::trim).filter(|s| !s.is_empty()));
    if let Some(value) = explicit {
        return crate::groups::normalized_effort(value);
    }
    models.iter().find_map(|model| {
        let segment = model.rsplit('/').next()?;
        let suffix = segment
            .rsplit(['-', '_', ' '])
            .find(|part| !part.is_empty())?;
        crate::groups::normalized_effort(suffix)
    })
}
pub(super) fn apply_effort(
    model: &str,
    reasoning: &mut Option<Map<String, Value>>,
    legacy: Option<&str>,
    selection: &super::Selection,
) -> Option<&'static str> {
    let requested = usage_effort(reasoning.as_ref(), legacy, &[model]);
    if let Some(effort) = selection.account.effort(model) {
        reasoning
            .get_or_insert_with(Map::new)
            .insert("effort".into(), json!(effort));
    }
    requested
}
#[derive(Clone)]
pub(super) struct Anchor {
    pub(super) id: String,
    model: String,
    tokens: u64,
    has_images: bool,
}
impl Anchor {
    pub(super) fn warmup(id: String, model: &str) -> Self {
        Self {
            id,
            model: model.to_owned(),
            tokens: 0,
            has_images: false,
        }
    }
}

use super::super::grok_search::declaration as grok_search_tool;

fn grok_additional_tools(item: &Value) -> bool {
    item["type"] == "additional_tools"
        && grok_tool_list(&item["tools"])
        && item["tools"]
            .as_array()
            .is_some_and(|tools| tools.iter().any(grok_search_tool))
}
fn grok_tool_list(v: &Value) -> bool {
    v.as_array().is_some_and(|tools| {
        tools
            .iter()
            .all(|t| grok_search_tool(t) || client_tools::declaration(t))
    })
}
fn grok_uuid(s: &str) -> bool {
    s.len() == 36 && uuid::Uuid::try_parse(s).is_ok()
}

pub(super) fn valid_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_:.".contains(&b))
}
pub(super) fn response_id(id: &Value) -> Result<&str> {
    id.as_str().and_then(valid_response_id).ok_or_else(upstream)
}
pub(super) fn valid_response_id(id: &str) -> Option<&str> {
    (id.starts_with("resp_") && id.len() > 5 && valid_id(id)).then_some(id)
}
fn cancellation(msg: Value, active: Option<&str>) -> Option<Value> {
    if msg["type"] != "response.cancel"
        || !msg
            .as_object()?
            .keys()
            .all(|k| matches!(k.as_str(), "type" | "response_id"))
    {
        return None;
    }
    if let Some(id) = msg.get("response_id")
        && Some(response_id(id).ok()?) != active
    {
        return None;
    }
    Some(msg)
}

enum Control {
    KeepAlive,
    Cancel(Value, bool),
    Session(Map<String, Value>, bool),
    Overlap,
    Gone,
    Invalid,
}
fn control(
    frame: Option<std::result::Result<Message, axum::Error>>,
    count: usize,
    id: Option<&str>,
    relay: bool,
) -> Control {
    match frame {
        None | Some(Ok(Message::Close(_)) | Err(_)) => Control::Gone,
        Some(Ok(Message::Ping(_) | Message::Pong(_))) if count <= 256 => Control::KeepAlive,
        Some(Ok(frame @ (Message::Text(_) | Message::Binary(_)))) if count <= 256 => {
            let binary = matches!(frame, Message::Binary(_));
            if binary && !relay {
                return Control::Invalid;
            }
            let Ok(text) = frame.to_text() else {
                return Control::Invalid;
            };
            let Ok(msg) = serde_json::from_str::<Value>(text) else {
                return Control::Invalid;
            };
            match (relay, msg["type"].as_str()) {
                (true, Some("response.create")) => Control::Overlap,
                (true, kind) if super::passthrough::control(kind) => match msg {
                    Value::Object(body) => Control::Session(body, binary),
                    _ => Control::Invalid,
                },
                _ => cancellation(msg, id)
                    .map_or(Control::Invalid, |msg| Control::Cancel(msg, binary)),
            }
        }
        _ => Control::Invalid,
    }
}
pub(super) fn valid_input(v: &Value) -> bool {
    v.as_str().is_some_and(|s| !s.is_empty())
        || v.as_array()
            .is_some_and(|a| !a.is_empty() && a.iter().all(|i| text_message(i, false)))
}

pub(super) fn image_url(part: &Value) -> Option<&str> {
    part["image_url"]
        .as_str()
        .or_else(|| part["image_url"]["url"].as_str())
        .filter(|url| !url.trim().is_empty())
}

pub(super) fn vision_input(item: &Value) -> bool {
    fn image_part(part: &Value) -> bool {
        matches!(part["type"].as_str(), Some("input_image" | "image_url"))
            && (image_url(part).is_some()
                || part["file_id"]
                    .as_str()
                    .is_some_and(|s| !s.trim().is_empty()))
    }
    if item["type"] == "image_generation_call" || item["type"] == "input_image" && image_part(item)
    {
        return true;
    }
    if !(item["type"].is_null() || item["type"] == "message") || item["role"] != "user" {
        return false;
    }
    item["content"].as_array().is_some_and(|parts| {
        parts.iter().any(image_part)
            && parts
                .iter()
                .all(|p| image_part(p) || p["type"] == "input_text" && p["text"].is_string())
    })
}

pub(super) fn text_message(m: &Value, namespaces: bool) -> bool {
    message_fields(m, namespaces, false)
}

pub(super) fn conversation_message(m: &Value) -> bool {
    m["type"] == "message" && m["role"] == "user" && message_fields(m, false, true)
}

#[derive(PartialEq, Eq)]
pub(super) enum ImageSource<'a> {
    Url(&'a str),
    File(&'a str),
}

// Compare the same image and detail across the Responses and chat wire shapes.
// A file ID is opaque to the gateway. Only the connected provider resolves it.
pub(super) fn conversation_image_part(part: &Value) -> Option<(ImageSource<'_>, &str)> {
    let fields = part.as_object()?;
    if !matches!(part["type"].as_str(), Some("input_image" | "image_url"))
        || !fields
            .keys()
            .all(|k| matches!(k.as_str(), "type" | "image_url" | "file_id" | "detail"))
    {
        return None;
    }
    let image = &part["image_url"];
    let detail = part
        .get("detail")
        .filter(|v| !v.is_null())
        .map_or(Some("auto"), Value::as_str)?;
    if !part["file_id"].is_null() {
        let id = part["file_id"].as_str()?;
        return (part["type"] == "input_image" && image.is_null() && valid_id(id))
            .then_some((ImageSource::File(id), detail));
    }
    if let Some(obj) = image.as_object()
        && !obj.keys().all(|k| matches!(k.as_str(), "url" | "detail"))
    {
        return None;
    }
    let detail = if let Some(nested) = image.get("detail").filter(|v| !v.is_null()) {
        let nested = nested.as_str()?;
        if !part["detail"].is_null() && detail != nested {
            return None;
        }
        nested
    } else {
        detail
    };
    let url = image_url(part)?.trim();
    let valid = if url.starts_with("data:image/") {
        url.split_once(',')
            .is_some_and(|(header, data)| header.ends_with(";base64") && !data.is_empty())
    } else {
        (url.starts_with("https://") || url.starts_with("http://"))
            && reqwest::Url::parse(url).is_ok_and(|url| url.has_host())
    };
    valid.then_some((ImageSource::Url(url), detail))
}

pub(super) fn conversation_tool_result(item: &Value) -> bool {
    matches!(
        item["type"].as_str(),
        Some("function_call_output" | "custom_tool_call_output")
    ) && item["call_id"].as_str().is_some_and(valid_id)
        && item.as_object().is_some_and(|fields| {
            fields.keys().all(|k| match k.as_str() {
                "type" | "call_id" | "output" => true,
                "id" => item[k].as_str().is_some_and(valid_id),
                "status" => matches!(
                    item[k].as_str(),
                    Some("in_progress" | "completed" | "incomplete")
                ),
                "object" => item[k] == "realtime.item",
                _ => false,
            })
        })
        && (item["output"].is_string()
            || item["output"].as_array().is_some_and(|parts| {
                parts.iter().all(|p| {
                    conversation_image_part(p).is_some()
                        || p["type"] == "input_text"
                            && p["text"].is_string()
                            && p.as_object().is_some_and(|fields| fields.len() == 2)
                })
            }))
}

fn message_fields(m: &Value, namespaces: bool, conversation: bool) -> bool {
    let allowed = |k: &str| namespaces && k == "namespace";
    m.as_object().is_some_and(|o| {
        o.keys().all(|k| {
            matches!(k.as_str(), "type" | "role" | "content")
                || allowed(k)
                || conversation && k == "id" && m[k].as_str().is_some_and(valid_id)
        })
    }) && (m.get("type").is_none() || m["type"] == "message")
        && matches!(
            m["role"].as_str(),
            Some("user" | "assistant" | "system" | "developer")
        )
        && (m["content"].is_string()
            || m["content"].as_array().is_some_and(|a| {
                !a.is_empty()
                    && a.iter().all(|p| {
                        conversation
                            && (conversation_image_part(p).is_some()
                                || super::passthrough::audio::input(p))
                            || p["type"] == "input_text"
                                && p["text"].is_string()
                                && p.as_object().is_some_and(|o| {
                                    o.keys().all(|k| {
                                        matches!(k.as_str(), "type" | "text") || allowed(k)
                                    })
                                })
                    })
            }))
}

pub(super) struct Meter {
    image: Option<(crate::image_request::output::MeteredImage, u32)>,
    observed: Observation,
    completed: bool,
    id: String,
    model: Option<String>,
    tokens: super::super::TextTokens,
}
impl Meter {
    pub(super) fn has_billable_tokens(&self) -> bool {
        self.tokens.full_input() > 0 || self.tokens.output > 0
    }
}

fn meter(
    r: &Value,
    max: u64,
    selected: &str,
    response_pricing: bool,
    kind: MeterKind,
    observed: Observation,
) -> Result<Meter> {
    let limits = Tariff::responses(selected)
        .and_then(Tariff::limits)
        .ok_or_else(upstream)?;
    let id = response_id(&r["id"])?;
    let model = r["model"]
        .as_str()
        .filter(|s| Tariff::response_matches(selected, s));
    if model.is_none()
        && !response_pricing
        && !(matches!(kind, MeterKind::NativeWarmupAck) && r["model"].is_null())
    {
        return Err(upstream());
    }
    meter_usage(r, max, limits, id, model, kind, observed)
}

pub(super) fn responses_meter(
    reply: &Value,
    claim: &Claim,
    account: &Account,
    observed: Observation,
) -> Result<Meter> {
    measure_response(reply, claim, account, observed, false)
}

fn measure_response(
    reply: &Value,
    claim: &Claim,
    account: &Account,
    mut observed: Observation,
    private_relay: bool,
) -> Result<Meter> {
    let response = if reply["type"]
        .as_str()
        .is_some_and(|s| s.starts_with("response."))
    {
        reply.get("response").unwrap_or(reply)
    } else {
        reply
    };
    // A native relay receipt may report counters without declaring a model.
    // Use the existing turn quote, keeping the observed model NULL in the ledger.
    let allow_unmatched_model = claim.uses_response_price()
        || (private_relay
            && response["model"].is_null()
            && observed.model().is_none()
            && !observed.conflict);
    if let Some(price) = &claim.responses_image
        && observed.has_images()
    {
        let limits = super::http::model_limits(account)?;
        let (mut tokens, reported_input, generated) =
            super::image_usage(reply).ok_or_else(upstream)?;
        if !limits.contains(tokens.full_input(), tokens.output) || tokens.output > claim.max {
            return Err(upstream());
        }
        tokens.images.generated = generated;
        let id = response_id(&response["id"])?;
        let model = response["model"]
            .as_str()
            .filter(|m| Tariff::response_matches(&account.model, m));
        if model.is_none() && !allow_unmatched_model {
            return Err(upstream());
        }
        let output = observed
            .images
            .take()
            .ok_or_else(upstream)?
            .finish(&price.size, 0);
        let evidence = crate::image_request::output::MeteredImage {
            output,
            upstream_endpoint: None,
            token_costs: None,
            billing_mode: None,
            reported_input,
            image_input_tokens: tokens.images.input,
            image_cached_tokens: tokens.images.cached,
        };
        return Ok(Meter {
            image: Some((evidence, generated)),
            observed,
            completed: response["status"] == "completed",
            id: id.into(),
            model: model.map(str::to_owned),
            tokens,
        });
    }
    if account.platform == "openai" {
        if super::codex_adapter::uses_adapter(account)
            && !super::codex_adapter::complete_usage(&response["usage"])
        {
            return Err(upstream());
        }
        return meter(
            response,
            claim.max,
            &account.model,
            allow_unmatched_model,
            if claim.image_input {
                MeterKind::ImageInput
            } else {
                MeterKind::Text
            },
            observed,
        );
    }
    // HTTP provider IDs are opaque. Only WS uses a response ID as a continuation anchor.
    let id = response["id"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(upstream)?;
    let model = response["model"]
        .as_str()
        .filter(|m| Tariff::response_matches(&account.model, m));
    meter_usage(
        response,
        claim.max,
        super::http::model_limits(account)?,
        id,
        model,
        if account.platform == "grok" {
            MeterKind::ImageInput
        } else {
            MeterKind::Text
        },
        observed,
    )
}

pub(super) fn chat_meter(
    tokens: super::super::TextTokens,
    selected: &str,
    observed: Observation,
    completed: bool,
) -> Meter {
    let model = observed
        .model()
        .filter(|m| Tariff::response_matches(selected, m))
        .map(str::to_owned);
    Meter {
        image: None,
        model,
        observed,
        completed,
        id: String::new(),
        tokens,
    }
}

pub(super) fn meter_compact(
    r: &Value,
    max: u64,
    selected: &str,
    response_pricing: bool,
    observed: Observation,
) -> Result<Meter> {
    let limits = Tariff::responses(selected)
        .and_then(Tariff::limits)
        .ok_or_else(upstream)?;
    if r["object"] != "response.compaction"
        || !r["output"].is_array()
        || !r["status"].is_null() && r["status"] != "completed"
    {
        return Err(upstream());
    }
    let id = r["id"]
        .as_str()
        .filter(|s| s.starts_with("cmp_") && s.len() > 4 && valid_id(s))
        .ok_or_else(upstream)?;
    let model = match r.get("model") {
        None => None,
        Some(Value::String(s)) if Tariff::response_matches(selected, s) => Some(s.as_str()),
        _ if response_pricing => None,
        _ => return Err(upstream()),
    };
    meter_usage(r, max, limits, id, model, MeterKind::Compact, observed)
}

enum MeterKind {
    NativeWarmupAck,
    Text,
    Compact,
    ImageInput,
}

fn meter_usage(
    r: &Value,
    max: u64,
    limits: crate::personal_keys::gateway::tariff::Limits,
    id: &str,
    model: Option<&str>,
    kind: MeterKind,
    observed: Observation,
) -> Result<Meter> {
    // The fixed Grok Responses forwarder reports a zero token meter when a completed
    // tool response omits usage. Its observed searches still carry the group charge.
    let completed = r["status"] == "completed" || matches!(kind, MeterKind::Compact);
    let tokens = if matches!(kind, MeterKind::NativeWarmupAck)
        || completed && observed.searches.count() > 0 && r["usage"].is_null()
    {
        super::super::TextTokens::default()
    } else {
        super::text_usage::parse_input(
            &r["usage"],
            limits,
            max,
            matches!(kind, MeterKind::ImageInput),
        )
        .ok_or_else(upstream)?
    };
    Ok(Meter {
        image: None,
        observed,
        completed,
        id: id.into(),
        model: model.map(str::to_owned),
        tokens,
    })
}
pub(super) async fn persist(
    g: &Gateway,
    claim: &Claim,
    m: Meter,
    account: &Account,
    start: Instant,
    first_token_ms: Option<i64>,
    upstream_request_id: Option<&str>,
) -> Result<()> {
    let adopted = if m.image.is_none() {
        claim.response_quote(&m.observed, m.tokens, Some(account))
    } else {
        None
    };
    let lower = if m.image.is_none() {
        claim.lower_tier_quote(&m.observed, m.tokens, account, adopted.as_ref())
    } else {
        None
    };
    let search_model = match claim.tariff {
        Tariff::GrokSearch { x: true } => Some(super::http::grok_standalone::Kind::X.model()),
        Tariff::GrokSearch { x: false } => Some(super::http::grok_standalone::Kind::Web.model()),
        _ => None,
    };
    let search_count = if search_model.is_some() {
        1
    } else {
        m.observed.searches.count()
    };
    let (base, actual, image_output, generated) = if let Some((mut evidence, generated)) = m.image {
        let price = claim.responses_image.as_ref().ok_or_else(Error::storage)?;
        let cost = price
            .quote
            .costs(&evidence, m.tokens, generated, claim.rate)?;
        evidence.token_costs = cost.details;
        evidence.billing_mode = cost.mode;
        (
            super::super::images::base_text(&cost.base, claim.subscription_id.is_some())?,
            cost.actual.text(),
            Some(serde_json::to_string(&evidence)?),
            generated,
        )
    } else {
        let (base, actual) = claim.receipt_cost(
            lower
                .as_ref()
                .map(|(_, q)| q)
                .or(adopted.as_ref())
                .unwrap_or(&claim.quote),
            m.tokens,
            search_count,
        )?;
        (base, actual, None, 0)
    };
    let snapshot = adopted.as_ref().map(serde_json::to_string).transpose()?;
    let us = chrono::DateTime::<chrono::Utc>::from(SystemTime::now()).timestamp_micros();
    let mut tx = g.store.0.begin_with("BEGIN IMMEDIATE").await?;
    let w = sqlx::query(
        "UPDATE message_calls SET state='metered',measured_us=?,input_tokens=?,output_tokens=?,
         cached_input=?,responses_write=?,responses_write_30m=?,responses_write_12h=?,chat_write_5m=?,chat_write_1h=?,base_cost=?,actual_cost=?,duration_ms=?,first_token_ms=?,response_price_quote=?,metered_response_model=?,response_model=?,response_model_conflict=?,response_model_mismatch=?,upstream_request_id=?,grok_search_count=?,image_input_tokens=?,image_cached_tokens=?,embedding_image_input=?,image_output=?,generated_image_tokens=?,observed_service_tier=?,settled_service_tier=?,tier_price_quote=?
         WHERE id=? AND state='sending' AND tariff=? AND price_version IS ? AND account_id=? AND model=? AND billing_model IS ? AND responses_service_tier IS ? AND priority_at_standard=? AND coalesce(group_text_quote,responses_catalog_quote) IS ? AND channel_id IS ? AND channel_mapped_model IS ? AND responses_image_quote IS ?",
    )
    .bind(us)
    .bind(m.tokens.input as i64)
    .bind(m.tokens.output as i64)
    .bind(m.tokens.cached as i64)
    .bind(m.tokens.writes.total).bind(m.tokens.writes.short).bind(m.tokens.writes.long)
    .bind(m.tokens.writes.five_minute).bind(m.tokens.writes.one_hour)
    .bind(base)
    .bind(actual)
    .bind(if search_model.is_some() {0} else {start.elapsed().as_millis() as i64})
    .bind(first_token_ms)
    .bind(snapshot).bind(m.model)
    .bind(m.observed.model()).bind(m.observed.conflict).bind(m.observed.mismatch(&account.model))
    .bind(upstream_request_id)
    .bind(search_count).bind(if claim.tariff == Tariff::Embeddings || image_output.is_some() { 0 } else { m.tokens.images.input }).bind(if image_output.is_some() { 0 } else { m.tokens.images.cached })
    .bind((claim.tariff == Tariff::Embeddings).then_some(m.tokens.images.input)).bind(image_output).bind(generated)
    .bind(m.observed.tier).bind(lower.as_ref().map(|(t,_)|*t)).bind(lower.as_ref().map(|(_,q)|serde_json::to_string(q)).transpose()?)
    .bind(&claim.id)
    .bind(claim.tariff.receipt_kind())
    .bind(claim.tariff.version())
    .bind(&account.id)
    .bind(search_model.unwrap_or(&account.model))
    .bind(account.billing_model.as_deref().filter(|_| search_model.is_none()))
    .bind(claim.tier).bind(claim.priority_at_standard).bind(serde_json::to_string(&claim.quote)?).bind(claim.channel_id()).bind(&claim.channel_model).bind(claim.responses_image.as_ref().map(serde_json::to_string).transpose()?)
    .execute(&mut *tx)
    .await?;
    if w.rows_affected() != 1 {
        return Err(Error::storage());
    }
    if m.completed {
        sqlx::query("DELETE FROM openai_forbidden_counts WHERE account_id=? AND credential_tag=?")
            .bind(&account.id)
            .bind(&account.credential_tag)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    if claim.missing_price {
        g.store
            .log_missing_usage_price(account.platform, &account.id, &claim.id);
    }
    if m.completed {
        if account.platform == "openai" {
            g.openai.ws.transient
                .report(&g.store, &account.id, true, first_token_ms)
                .await;
        }
        g.openai.ws.transient.success(&account.transient_key);
    }
    settlement::settle(&g.store, &claim.id)
        .await
        .map_err(|_| Error::storage())
}

fn part(p: &Value) -> Result<Value> {
    match p["type"].as_str() {
        Some("output_text") if p["text"].is_string() => {
            Ok(json!({"type":"output_text","text":p["text"],"annotations":[]}))
        }
        Some(kind @ ("summary_text" | "reasoning_text")) if p["text"].is_string() => {
            Ok(json!({"type":kind,"text":p["text"]}))
        }
        Some("refusal") if p["refusal"].is_string() => {
            Ok(json!({"type":"refusal","refusal":p["refusal"]}))
        }
        _ => Err(upstream()),
    }
}
fn image_fields(to: &mut Value, from: &Value) {
    for key in [
        "result",
        "b64_json",
        "url",
        "size",
        "quality",
        "output_format",
        "background",
        "revised_prompt",
        "action",
    ] {
        if let Some(value) = from[key].as_str() {
            to[key] = value.into();
        }
    }
    if let Some(id) = from["call_id"].as_str().filter(|s| valid_id(s)) {
        to["call_id"] = id.into();
    }
}

fn item(m: &Value, image_turn: bool, done: bool) -> Result<Value> {
    let mut v = match m["type"].as_str() {
        Some("image_generation_call") if image_turn => {
            let mut image = json!({"type":"image_generation_call"});
            image_fields(&mut image, m);
            image
        }
        Some("message") if m["role"] == "assistant" => {
            let content = m["content"]
                .as_array()
                .ok_or_else(upstream)?
                .iter()
                .map(part)
                .collect::<Result<Vec<_>>>()?;
            json!({"type":"message","role":"assistant","content":content})
        }
        Some(kind @ ("compaction" | "compaction_summary" | "reasoning")) => {
            let mut v = json!({"type":kind});
            for key in ["summary", "content"] {
                if let Some(parts) = m.get(key).filter(|v| !v.is_null()) {
                    let parts = parts
                        .as_array()
                        .ok_or_else(upstream)?
                        .iter()
                        .map(part)
                        .collect::<Result<Vec<_>>>()?;
                    v[key] = parts.into();
                }
            }
            if let Some(sealed) = m["encrypted_content"].as_str() {
                v["encrypted_content"] = sealed.into();
            }
            v
        }
        Some(kind @ ("function_call" | "custom_tool_call" | "tool_search_call")) => {
            let call_id = m["call_id"]
                .as_str()
                .filter(|id| valid_id(id))
                .ok_or_else(upstream)?;
            let mut v = json!({"type":kind,"call_id":call_id});
            if kind == "tool_search_call" {
                if m["execution"] != "client" || !m["arguments"].is_object() {
                    return Err(upstream());
                }
                v["execution"] = "client".into();
                v["arguments"] = m["arguments"].clone();
            } else {
                v["name"] = m["name"].as_str().ok_or_else(upstream)?.into();
                let field = if kind == "function_call" {
                    "arguments"
                } else {
                    "input"
                };
                v[field] = m[field].as_str().ok_or_else(upstream)?.into();
                if let Some(ns) = m["namespace"].as_str() {
                    v["namespace"] = ns.into();
                }
            }
            v
        }
        _ => return Err(upstream()),
    };
    if let Some(value) = m.get("id") {
        v["id"] = json!(
            value
                .as_str()
                .filter(|s| valid_id(s))
                .ok_or_else(upstream)?
        );
    }
    if let Some(value) = m.get("status") {
        v["status"] = json!(
            value
                .as_str()
                .filter(|s| matches!(*s, "in_progress" | "incomplete" | "completed")
                    || m["type"] == "image_generation_call"
                        && matches!(*s, "generating" | "failed" | "queued"))
                .ok_or_else(upstream)?
        );
    }
    if done {
        crate::image_request::output::normalize_image(&mut v);
    }
    Ok(v)
}
fn public_event(
    raw: &Value,
    kind: &str,
    turn_id: &mut Option<String>,
    image_turn: bool,
) -> Result<Value> {
    let mut v = json!({"type":kind});
    if let Some(value) = raw.get("response_id") {
        let id = response_id(value)?;
        if turn_id.get_or_insert_with(|| id.to_owned()) != id {
            return Err(upstream());
        }
        v["response_id"] = json!(id);
    }
    for k in [
        "sequence_number",
        "output_index",
        "content_index",
        "summary_index",
    ] {
        if let Some(n) = raw.get(k).and_then(Value::as_u64) {
            v[k] = json!(n);
        }
    }
    for key in ["item_id", "call_id"] {
        if let Some(id) = raw[key].as_str().filter(|s| valid_id(s)) {
            v[key] = json!(id);
        }
    }
    match kind {
        "response.created"
        | "response.queued"
        | "response.in_progress"
        | "response.completed"
        | "response.done"
        | "response.failed"
        | "response.incomplete"
        | "response.cancelled"
        | "response.canceled" => {
            let r = &raw["response"];
            let id = response_id(&r["id"])?;
            if turn_id.get_or_insert_with(|| id.to_owned()) != id {
                return Err(upstream());
            }
            let mut body = json!({"object":"response","id":id});
            if let Some(n) = r["created_at"].as_u64() {
                body["created_at"] = json!(n);
            }
            if let Some(s) = r["model"]
                .as_str()
                .filter(|s| Tariff::responses(s).is_some())
            {
                body["model"] = json!(s);
            }
            if let Some(s) = r["status"].as_str().filter(|s| {
                matches!(
                    *s,
                    "queued"
                        | "in_progress"
                        | "completed"
                        | "incomplete"
                        | "cancelled"
                        | "canceled"
                        | "failed"
                )
            }) {
                body["status"] = json!(s);
            }
            if let Some(a) = r.get("output") {
                body["output"] = json!(
                    a.as_array()
                        .ok_or_else(upstream)?
                        .iter()
                        .map(|entry| item(
                            entry,
                            image_turn,
                            matches!(kind, "response.completed" | "response.done")
                        ))
                        .collect::<Result<Vec<_>>>()?
                );
            }
            if r["incomplete_details"]["reason"] == "max_output_tokens" {
                body["incomplete_details"] = json!({"reason":"max_output_tokens"});
            }
            v["response"] = body;
        }
        "response.output_text.delta"
        | "response.refusal.delta"
        | "response.reasoning_summary_text.delta"
        | "response.reasoning_text.delta"
        | "response.function_call_arguments.delta"
        | "response.custom_tool_call_input.delta" => {
            v["delta"] = json!(raw["delta"].as_str().ok_or_else(upstream)?)
        }
        "response.function_call_arguments.done" | "response.custom_tool_call_input.done" => {
            let field = if kind == "response.function_call_arguments.done" {
                "arguments"
            } else {
                "input"
            };
            v[field] = raw[field].as_str().ok_or_else(upstream)?.into();
            if let Some(name) = raw["name"].as_str() {
                v["name"] = name.into();
            }
        }
        "response.output_text.done"
        | "response.reasoning_summary_text.done"
        | "response.reasoning_text.done" => {
            v["text"] = json!(raw["text"].as_str().ok_or_else(upstream)?)
        }
        "response.refusal.done" => {
            v["refusal"] = json!(raw["refusal"].as_str().ok_or_else(upstream)?)
        }
        "response.output_item.added" | "response.output_item.done" => {
            v["item"] = item(
                &raw["item"],
                image_turn,
                kind == "response.output_item.done",
            )?
        }
        "response.image_generation_call.in_progress"
        | "response.image_generation_call.generating"
        | "response.image_generation_call.completed"
            if image_turn =>
        {
            ()
        }
        "response.image_generation_call.partial_image" if image_turn => {
            v["partial_image_b64"] = raw["partial_image_b64"]
                .as_str()
                .ok_or_else(upstream)?
                .into();
            for field in ["size", "output_format", "background", "quality"] {
                if let Some(text) = raw[field].as_str() {
                    v[field] = text.into();
                }
            }
            if let Some(index) = raw["partial_image_index"].as_u64() {
                v["partial_image_index"] = index.into();
            }
        }
        "image_generation.completed" if image_turn => {
            if let Some(key) = ["item", "output"]
                .into_iter()
                .find(|key| raw[*key].is_object())
            {
                let mut image = json!({});
                image_fields(&mut image, &raw[key]);
                for field in ["type", "id", "status"] {
                    if let Some(s) = raw[key][field].as_str() {
                        image[field] = s.into();
                    }
                }
                v[key] = image;
            } else {
                image_fields(&mut v, raw);
                if let Some(id) = raw["id"].as_str().filter(|s| valid_id(s)) {
                    v["id"] = id.into();
                }
            }
        }
        "response.content_part.added"
        | "response.content_part.done"
        | "response.reasoning_summary_part.added"
        | "response.reasoning_summary_part.done" => v["part"] = part(&raw["part"])?,
        _ => return Err(upstream()),
    }
    Ok(v)
}

pub(super) fn starts_ttft(semantic: bool, kind: &str, event: &Value) -> bool {
    if semantic {
        return !matches!(
            kind,
            "response.created"
                | "response.queued"
                | "response.in_progress"
                | "response.metadata"
                | "codex.rate_limits"
                | "codex.response.metadata"
                | "keepalive"
                | "response.failed"
        );
    }
    // The upstream JSON accessor renders numbers, arrays and objects as nonempty text.
    let nonempty = |v: &Value| !v.is_null() && v.as_str() != Some("");
    let visible_part = |p: &Value| nonempty(&p["text"]) || nonempty(&p["transcript"]);
    let visible_item = |item: &Value| {
        ["arguments", "input", "result"]
            .iter()
            .any(|k| nonempty(&item[k]))
            || ["content", "summary"]
                .iter()
                .filter_map(|k| item[k].as_array())
                .flatten()
                .any(visible_part)
    };
    match kind {
        k if k.ends_with(".delta") => nonempty(&event["delta"]),
        "response.output_text.done"
        | "response.reasoning_summary_text.done"
        | "response.reasoning_text.done"
        | "response.audio_transcript.done" => nonempty(&event["text"]),
        "response.function_call_arguments.done" => nonempty(&event["arguments"]),
        "response.custom_tool_call_input.done" => nonempty(&event["input"]),
        "response.image_generation_call.partial_image" => nonempty(&event["partial_image_b64"]),
        "response.content_part.added"
        | "response.content_part.done"
        | "response.reasoning_summary_part.added"
        | "response.reasoning_summary_part.done" => visible_part(&event["part"]),
        "response.output_item.added" | "response.output_item.done" => visible_item(&event["item"]),
        "response.completed" | "response.done" => event["response"]["output"]
            .as_array()
            .is_some_and(|items| items.iter().any(visible_item)),
        _ => false,
    }
}

pub(super) enum Forward {
    Next,
    End,
    Retry(Box<Claim>, u16, super::super::recovery::Advice),
}

pub(super) async fn forward(
    g: &Gateway,
    live: &mut Live,
    (input, output): (&mut In, &mut SplitSink<WebSocket, Message>),
    prepared: PreparedTurn,
    start: Instant,
    claim: Claim,
    (attempt, session): (&Attempt, &mut super::wire::SessionControl<'_>),
) -> Result<Forward> {
    let mut first_token_ms = None;
    let read = match live.route.account.upstream_settings.stream_idle_ms {
        0 => Duration::from_secs(g.store.8.openai_ws.read_timeout_seconds),
        ms => Duration::from_millis(ms),
    };
    let write = Duration::from_secs(g.store.8.openai_ws.write_timeout_seconds);
    let mut delivered = false;
    let mut created_at = None;
    let caller_key = session.key;
    // Keep the accepted route and its billing model stable during session updates.
    let route = live.route.clone();
    let sent_model = &route.account.model;
    let first = std::mem::take(&mut live.first);
    let may_switch =
        first && !(live.route.account.platform == "grok" && live.route.account.oauth.is_some());
    let relay = live.route.account.ws_mode == crate::gemini_config::WsMode::Passthrough;
    let PreparedTurn {
        binary,
        turn,
        mut payload,
        bridge_headers,
        codex_context,
        names,
        ..
    } = prepared;
    let display = &turn.model;
    turn.add_event_fields(&mut payload);
    let mut tools = names
        .active()
        .then(|| super::http::Restorer::new(&names, g.store.8.sse_limits.event()));
    let mut bridge = if let Some(native) = &mut live.native {
        let body = if super::codex_adapter::uses_adapter(&route.account) {
            super::codex_adapter::websocket_frame(&payload)?
        } else {
            serde_json::to_string(&payload)?
        };
        timeout(
            write,
            native.remote.send(super::passthrough::frame(body, binary)),
        )
        .await
        .map_err(|_| upstream())?
        .map_err(|_| upstream())?;
        route.account.started(&g.openai.ws.transient);
        None
    } else {
        let mut headers = axum::http::HeaderMap::new();
        if let Some(context) = &codex_context {
            headers = super::http::request_headers(
                &bridge_headers,
                &route.account,
                caller_key,
                false,
                false,
            );
            context.headers(&mut headers, &claim.id);
        } else if route.account.platform == "grok"
            && let Some(beta) = bridge_headers.get("openai-beta")
            && let Ok(value) = beta.to_str()
            && !value.contains(caller_key)
            && !route.account.echoes_credential(value)
        {
            headers.insert("openai-beta", beta.clone());
        }
        let opened = super::http_bridge::Events::start(
            g,
            &live.route.account,
            payload,
            live.turn_state.current.as_ref(),
            headers,
            caller_key,
            live.encrypted_session.as_ref(),
        )
        .await?;
        route.account.started(&g.openai.ws.transient);
        match opened {
            super::http_bridge::Start::Streaming(events) => Some(events),
            super::http_bridge::Start::Rejected {
                error,
                service_unavailable,
            } => {
                let account = &live.route.account;
                attempt.observe_rejection(
                    &error,
                    &account.id,
                    account.platform,
                    account.proxy.as_ref(),
                    account.passthrough,
                    None,
                );
                if may_switch && service_unavailable {
                    return Ok(Forward::Retry(Box::new(claim), error.0, error.6));
                }
                claim.discard_rejected(&g.store).await?;
                return Err(error);
            }
        }
    };
    // A first-turn HTTP bridge can fail before any model output. Keep its
    // placeholders private until the first visible output or terminal event.
    let mut prelude = Vec::new();
    let mut prelude_bytes = 0;
    let mut client = true;
    // A disconnected peer can still have an accepted, billable turn. The fixed
    // relay waits 1.2 seconds in total, even if nonterminal frames keep arriving.
    let disconnect_deadline = || tokio::time::Instant::now() + Duration::from_millis(1200);
    let mut drain_until = None;
    let mut total = 0;
    let grok = live.route.account.platform == "grok";
    let upstream_id = bridge
        .as_ref()
        .and_then(|events| live.route.account.upstream_request_id(events.headers()))
        .filter(|id| !id.contains(caller_key));
    let mut id = None;
    let mut observed = Observation::for_responses(&claim);
    let image_turn = claim.responses_image.is_some();
    let native_text_warmup =
        turn.is_warmup() && bridge.is_none() && !image_turn && !claim.image_input;
    let mut native_warmup_ack = native_text_warmup;
    let mut warmup_usage_seen = false;
    let mut cancelled = false;
    let mut tool_calls = std::collections::HashSet::new();
    let mut empty_prelude = first && !relay || grok && bridge.is_some();
    let mut pending_rejection: Option<(Error, bool)> = None;
    let mut control_frames = 0;
    let mut items_fit = true;
    let mut first_output = relay
        .then(|| {
            tokio::time::sleep(
                g.store
                    .8
                    .stream_timing
                    .first_output(turn.effective_effort(sent_model))
                    .unwrap_or(read),
            )
        })
        .map(Box::pin);
    for event_index in 0..32768 {
        let idle = tokio::time::sleep(read);
        tokio::pin!(idle);
        let event = loop {
            tokio::select! {
                biased;
                _ = async { tokio::time::sleep_until(drain_until.expect("disconnected peer")).await }, if drain_until.is_some() => {
                    // The provider already received the request. Leave the sending receipt for reconciliation.
                    return Ok(Forward::End);
                }
                _ = async { first_output.as_mut().expect("armed deadline").await }, if first_output.is_some() => {
                    if first && !delivered { return Err(upstream()); }
                    return Err(Error::new(502,"ws_relay_timeout","upstream produced no semantic output; please reconnect"));
                }
                _ = &mut idle, if first_output.is_none() => {
                    if relay { return Err(Error::new(502,"ws_relay_timeout","upstream websocket read timeout; please reconnect")); }
                    break Err(upstream());
                }
                result = async {
                    if let Some(events) = &mut bridge {
                        events.next().await.map(|s| (s, false))
                    } else {
                        super::wire::read_event(&mut live.native.as_mut().expect("native socket").remote).await
                    }
                } => break result,
                // A private relay starts reading subsequent client frames after
                // delivering its first upstream frame on this connection.
                frame = input.next(), if client && bridge.is_none() && (!relay || !first || delivered) => {
                    control_frames += 1;
                    match control(frame, control_frames, id.as_deref(), relay) {
                        Control::KeepAlive => (),
                        Control::Cancel(msg, binary) => {
                            if !cancelled {
                                let remote = &mut live.native.as_mut().expect("native socket").remote;
                                timeout(write, remote.send(super::passthrough::frame(msg.to_string(), binary)))
                                    .await.map_err(|_| upstream())?.map_err(|_| upstream())?;
                                cancelled = true;
                            }
                        }
                        Control::Session(body, binary) => {
                            let item_control = body.get("type").is_some_and(|kind| kind != "session.update");
                            if let Err(error) = session.send_control(g, live, body, binary, Some(&route.account.id)).await {
                                if item_control {
                                    super::wire::finish_socket(output, Err(error)).await;
                                } else {
                                    let (code, reason) = if error.0 >= 500 {
                                        (close_code::AGAIN, "session update unavailable")
                                    } else {
                                        (close_code::POLICY, "session update rejected")
                                    };
                                    let close = Message::Close(Some(CloseFrame { code, reason: reason.into() }));
                                    let _ = timeout(Duration::from_secs(2), output.send(close)).await;
                                }
                                // Finish metering the accepted response after the downstream closes.
                                client = false;
                            }
                        }
                        Control::Gone => {
                            client = false;
                            if relay {
                                drain_until = Some(disconnect_deadline());
                            }
                        }
                        invalid @ (Control::Invalid | Control::Overlap) => {
                            let reason = if matches!(invalid, Control::Overlap) {
                                "overlapping response.create is not supported"
                            } else {
                                "Unexpected frame during an active response"
                            };
                            let close = Message::Close(Some(CloseFrame { code: close_code::POLICY, reason: reason.into() }));
                            let _ = timeout(Duration::from_secs(2), output.send(close)).await;
                            client = false;
                        }
                    }
                }
            }
        };
        let (text, upstream_binary) = match event {
            Ok(frame) => frame,
            Err(_)
                if bridge.as_ref().is_some_and(|events| events.ended)
                    && pending_rejection.is_some() =>
            {
                let (error, switch) = pending_rejection.take().expect("pending Grok rejection");
                if !delivered && empty_prelude && observed.searches.count() == 0 {
                    if may_switch && switch {
                        return Ok(Forward::Retry(Box::new(claim), error.0, error.6));
                    }
                    claim.discard_rejected(&g.store).await?;
                }
                return Err(error);
            }
            Err(_) if client && delivered => {
                return Err(
                    super::wire::disconnected(output, id.as_deref(), created_at, write).await,
                );
            }
            Err(error) => return Err(error),
        };
        if !image_turn {
            total += text.len();
            if total > MAX_BYTES {
                return Err(upstream());
            }
        }
        let mut raw: Value = serde_json::from_str(&text).map_err(|_| upstream())?;
        crate::responses_sse::sanitize_failure(&mut raw);
        if relay && raw["type"].as_str().is_some_and(super::passthrough::notice) {
            super::passthrough::check_public(&route.account, caller_key, &raw)?;
            if !session.acknowledge(&raw) {
                continue;
            }
            if client {
                client = matches!(
                    timeout(
                        write,
                        output.send(super::passthrough::client_frame(
                            text.to_string(),
                            upstream_binary
                        ))
                    )
                    .await,
                    Ok(Ok(()))
                );
                delivered |= client;
                if !client {
                    drain_until = Some(disconnect_deadline());
                }
            }
            continue;
        }
        if grok {
            grok::normalize(&mut raw, &mut id)?;
            observed
                .searches
                .observe_mapped(&raw, true, |item| names.search_item(item));
        }
        let terminal = matches!(
            raw["type"].as_str(),
            Some(
                "response.completed"
                    | "response.done"
                    | "response.failed"
                    | "response.incomplete"
                    | "response.canceled"
                    | "response.cancelled"
            )
        );
        let frame_has_id = relay && super::passthrough::bind_frame(&raw, terminal, &mut id)?;
        observed.openai_frame(&raw, !relay || id.is_some(), |name| {
            live.route.account.echoes_credential(name)
        });
        let grok_failure =
            if grok && matches!(raw["type"].as_str(), Some("error" | "response.failed")) {
                let status = super::http::grok::stream_error_status(&raw)?;
                raw["status"] = status.into();
                Some(status)
            } else {
                None
            };
        let mut audio_details = super::passthrough::audio::Details::default();
        if relay
            && terminal
            && let Some(usage) = raw.get_mut("response").and_then(|r| r.get_mut("usage"))
        {
            audio_details = super::passthrough::audio::Details::take(usage)?;
        }
        let relay_terminal = if relay && terminal {
            Some(super::passthrough::terminal(
                &mut raw,
                id.as_deref().filter(|_| frame_has_id),
                &route.account,
                caller_key,
                &observed,
            )?)
        } else {
            None
        };
        let kind = raw["type"].as_str().ok_or_else(upstream)?;

        if first_output.is_some() && !upstream_binary && super::passthrough::starts_output(kind) {
            first_output = None;
        }
        if native_text_warmup {
            warmup_usage_seen |= !super::wire::zero_usage(&raw["usage"])
                || !super::wire::zero_usage(&raw["response"]["usage"]);
        }
        native_warmup_ack = native_warmup_ack
            && matches!(
                kind,
                "response.created"
                    | "response.queued"
                    | "response.in_progress"
                    | "response.completed"
                    | "response.done"
            )
            && super::http_bridge::no_meter_or_output(&raw);
        empty_prelude = empty_prelude && super::http_bridge::unbilled_prelude(kind, &raw);
        let mut temporary_error = None;
        let mut advice = super::super::recovery::Advice::default();
        if let Some(status) = grok_failure {
            let events = bridge.as_mut().ok_or_else(upstream)?;
            if kind == "error" && super::http::encrypted::rejected_code(&raw["error"]) {
                events
                    .mark_rejected_input(g, live.encrypted_session.as_ref().ok_or_else(upstream)?);
            }
            let rejection = crate::accounts::grok_quota::rejection::observe(
                &g.store,
                &live.route.account,
                events.headers(),
                status,
                text.as_bytes(),
                caller_key,
                std::time::SystemTime::now().into(),
            )
            .await;
            let switch = rejection.class.switch(status);
            if kind == "error" {
                // A notice can precede a chargeable response.failed. A clean
                // end alone proves that no terminal meter followed this notice.
                pending_rejection = Some((
                    Error::new(status, "upstream_error", "Upstream request failed")
                        .with_upstream_status(status),
                    switch,
                ));
                continue;
            }
            if switch {
                temporary_error = Some(status);
            }
        } else if matches!(kind, "error" | "response.failed")
            && !(relay && super::passthrough::policy_rejection(&raw))
        {
            let signal = super::signals::Signals::new(text.as_bytes(), &raw);
            if let Some(status) = signal.ws_status() {
                advice = super::super::recovery::read(
                    status,
                    &raw,
                    signal.capacity,
                    &axum::http::HeaderMap::new(),
                );
                if !signal.context
                    && (status >= 500
                        || status == 429
                        || signal.capacity
                        || signal.processing
                        || advice.reason == super::super::recovery::Reason::Ineligible)
                {
                    temporary_error = Some(status);
                }
                signal
                    .observe(
                        g,
                        &live.route.account,
                        status,
                        &axum::http::HeaderMap::new(),
                    )
                    .await?;
            }
        }
        if terminal {
            let r = &raw["response"];
            if !matches!(
                (kind, r["status"].as_str()),
                ("response.completed" | "response.done", Some("completed"))
                    | ("response.incomplete", Some("incomplete"))
                    | ("response.failed", Some("failed") | None)
                    | (
                        "response.canceled" | "response.cancelled",
                        Some("canceled" | "cancelled")
                    )
            ) || if kind == "response.failed" {
                !r["error"].is_object()
            } else {
                !r["error"].is_null()
            } || !(r["tools"].is_null()
                || grok && grok_tool_list(&r["tools"])
                || if image_turn {
                    client_tools::turn_list(&r["tools"])
                } else {
                    client_tools::list(&r["tools"])
                })
            {
                return Err(upstream());
            }
        }
        if kind == "error" || kind == "response.failed" && temporary_error.is_some() {
            if kind == "error" && !raw["error"].is_object()
                || raw.get("response_id").is_some_and(|v| {
                    grok::response_id_for(v, grok)
                        .ok()
                        .is_none_or(|s| id.as_deref().is_some_and(|prev| prev != s))
                })
            {
                return Err(upstream());
            }
            let detail = if kind == "error" {
                &raw["error"]
            } else {
                &raw["response"]["error"]
            };
            let error = Provider::ws_error(&raw, detail);
            if relay
                && first
                && event_index == 0
                && kind == "error"
                && !upstream_binary
                && client
                && !cancelled
                && !session.awaiting_control()
                && error.0 == 429
                && !super::passthrough::policy_rejection(&raw)
                && raw["response_id"].is_null()
                && raw["response"].is_null()
                && super::http_bridge::no_meter_or_output(&raw)
                && super::http_bridge::no_meter_or_output(detail)
                && !observed.has_images()
                && observed.searches.count() == 0
            {
                // The provider rejected the turn before assigning a response or reporting work.
                claim.discard_rejected(&g.store).await?;
                super::signals::Signals::new(text.as_bytes(), &raw)
                    .observe(g, &live.route.account, 429, &axum::http::HeaderMap::new())
                    .await?;
                return Err(error);
            }
            if !grok
                && kind == "error"
                && super::http::encrypted::rejected_code(detail)
                && let Some(events) = bridge.as_mut()
            {
                events
                    .mark_rejected_input(g, live.encrypted_session.as_ref().ok_or_else(upstream)?);
                if empty_prelude
                    && !delivered
                    && !observed.has_images()
                    && observed.searches.count() == 0
                {
                    claim.discard_rejected(&g.store).await?;
                }
                return Err(error);
            }
            if empty_prelude
                && !delivered
                && !observed.has_images()
                && observed.searches.count() == 0
                && let Some(status) = temporary_error
                && first
                && !(relay && session.awaiting_control())
                && (grok
                    || status == 429
                    || advice.reason == super::super::recovery::Reason::Ineligible
                    || !matches!(error.0, 401..=499))
            {
                if kind == "response.failed" {
                    // Apply the same identity and output validation as a terminal forwarded to the client.
                    if !grok {
                        public_event(&raw, kind, &mut id, image_turn)?;
                    }
                }
                let account = &live.route.account;
                attempt.observe_rejection(
                    &error,
                    &account.id,
                    account.platform,
                    account.proxy.as_ref(),
                    account.passthrough,
                    None,
                );
                if !may_switch {
                    claim.discard_rejected(&g.store).await?;
                    return Err(error);
                }
                return Ok(Forward::Retry(Box::new(claim), status, advice));
            }
            if kind == "error" && relay && session.awaiting_control() {
                // A standalone error may refer to the control frame while the
                // generation is still running. Reconnect before another turn
                // can inherit an uncertain model, and finish reading its meter.
                if client {
                    let note =
                        json!({"type":"error","status":error.0,"error":error.websocket_error()});
                    let _ = timeout(write, async {
                        output.send(Message::text(note.to_string())).await?;
                        output
                            .send(Message::Close(Some(CloseFrame {
                                code: close_code::POLICY,
                                reason: "session update or response rejected".into(),
                            })))
                            .await
                    })
                    .await;
                    client = false;
                }
                continue;
            }
            // A relay notice can precede a response.failed carrying the final meter.
            // Keep reading the same connection after a noninitial rate-limit event.
            if kind == "error" && !(relay && error.0 == 429) {
                return Err(error);
            }
        }
        let mut value = if let Some(public) = relay_terminal {
            public
        } else if relay {
            super::passthrough::check_public(&live.route.account, caller_key, &raw)?;
            raw.clone()
        } else if grok {
            grok::public(&raw)?
        } else {
            public_event(&raw, kind, &mut id, image_turn)?
        };
        if tools.is_some()
            && kind == "response.function_call_arguments.delta"
            && let Some(name) = raw["name"].as_str()
        {
            value["name"] = name.into();
        }
        if bridge.is_some()
            && let Some(time) = super::missing_created_at(&mut created_at, kind, &raw["response"])
            && let Some(response) = value.get_mut("response").and_then(Value::as_object_mut)
        {
            response.insert("created_at".into(), time.into());
        }
        if let Some(response) = value.get_mut("response").and_then(Value::as_object_mut) {
            for (field, requested) in [
                ("tools", &turn.tools),
                ("tool_choice", &turn.tool_choice),
                ("parallel_tool_calls", &turn.parallel_tool_calls),
            ] {
                if let Some(v) = requested
                    && raw["response"].get(field) == Some(v)
                {
                    response.insert(field.into(), v.clone());
                }
            }
        }
        if display != sent_model && value["response"]["model"].as_str() == Some(sent_model) {
            value["response"]["model"] = json!(display);
        }
        let mut restored = match &mut tools {
            Some(tools) => tools.restore(&mut value, false, terminal)?,
            None => None,
        };
        let events = restored
            .as_deref_mut()
            .unwrap_or_else(|| std::slice::from_mut(&mut value));
        for event in events.iter() {
            let client_kind = event["type"].as_str().ok_or_else(upstream)?;
            if live.route.account.ws_mode != crate::gemini_config::WsMode::Passthrough {
                live.replay.observe(&mut tool_calls, client_kind, event)?;
            }
            if first_token_ms.is_none() && starts_ttft(live.semantic_ttft, client_kind, event) {
                first_token_ms = Some(start.elapsed().as_millis() as i64);
            }
        }
        let failed = kind == "response.failed";
        if terminal {
            let [value] = events else {
                return Err(upstream());
            };
            let r = &raw["response"];
            if grok && pending_rejection.is_some() && r["usage"].is_null() && !empty_prelude {
                return Err(upstream());
            }
            let saw_images = observed.has_images();
            let has_searches = observed.searches.count() > 0;
            let evidence = std::mem::take(&mut observed);
            let measurement = if native_warmup_ack {
                meter(
                    r,
                    claim.max,
                    sent_model,
                    claim.uses_response_price(),
                    MeterKind::NativeWarmupAck,
                    evidence,
                )
            } else {
                measure_response(&raw, &claim, &live.route.account, evidence, relay)
            };
            let measured = match measurement {
                Ok(m) => Some(m),
                Err(_)
                    if failed
                        && !saw_images
                        && !has_searches
                        && (!grok || r["usage"].is_null()) =>
                {
                    None
                }
                Err(e) => return Err(e),
            };
            if let Some(usage) = measured {
                if warmup_usage_seen && !usage.has_billable_tokens() {
                    // Conflicting counters need reconciliation under the existing reservation.
                    return Err(upstream());
                }
                if native_warmup_ack && r["usage"].is_null() {
                    if r.get("usage").is_some() {
                        value["response"]["usage"] = Value::Null;
                    }
                } else {
                    value["response"]["usage"] =
                        super::text_usage::public_usage(&r["usage"], usage.tokens);
                    if native_warmup_ack {
                        value["response"]["usage"]["input_tokens"] = 0.into();
                    }
                }
                if image_turn || claim.image_input {
                    super::text_usage::public_image_details(&mut value["response"], r);
                    if r["usage"].is_null() {
                        value["response"]["usage"] = Value::Null;
                    }
                }
                if let Some(usage) = value["response"].get_mut("usage") {
                    audio_details.restore(usage);
                }
                let next = matches!(kind, "response.completed" | "response.done").then(|| Anchor {
                    id: usage.id.clone(),
                    model: turn.model.clone(),
                    tokens: if native_warmup_ack {
                        claim.estimated_input
                    } else {
                        usage.tokens.full_input() + usage.tokens.output
                    },
                    has_images: claim.image_input || saw_images,
                });
                persist(
                    g,
                    &claim,
                    usage,
                    &live.route.account,
                    start,
                    first_token_ms,
                    upstream_id.as_deref(),
                )
                .await?;
                if let (Some(anchor), Some(slot)) =
                    (&next, live.native.as_ref().and_then(|n| n.slot.as_ref()))
                {
                    slot.remember(anchor, &live.route, g.store.8.response_id_ttl());
                }
                if !failed
                    && !grok
                    && let Some(state) = bridge
                        .as_ref()
                        .and_then(super::http_bridge::Events::turn_state)
                {
                    g.openai.ws.turn_states.remember(
                        &mut live.turn_state,
                        state,
                        &live.route.account,
                        caller_key,
                    );
                }
                live.tip = next;
            } else {
                value["response"]["usage"] = Value::Null;
                if grok && empty_prelude && !delivered {
                    claim.discard_rejected(&g.store).await?;
                }
            }
            if failed {
                let e = Provider::ws_error(&raw, &r["error"]);
                attempt.failed(&g.store, &e).await;
                value["response"]["status"] = json!("failed");
                let error =
                    e.4.as_ref()
                        .expect("classified provider failure")
                        .public_error();
                if relay && value["response"]["status_details"]["error"].is_object() {
                    value["response"]["status_details"]["error"] = error.clone();
                    if !value["response"]["error"].is_null() {
                        value["response"]["error"] = error;
                    }
                } else {
                    value["response"]["error"] = error;
                }
            }
        }
        for event in events.iter() {
            if !client {
                break;
            }
            let client_kind = event["type"].as_str().ok_or_else(upstream)?;
            let text = event.to_string();
            if first
                && (bridge.is_some() || !relay)
                && !delivered
                && !terminal
                && !super::progress::starts_output(
                    client_kind,
                    if tools.is_some() { event } else { &raw },
                )
            {
                prelude_bytes += text.len();
                if prelude_bytes > MAX_BYTES {
                    return Err(upstream());
                }
                prelude.push(text);
                continue;
            }
            for frame in prelude.drain(..).chain(std::iter::once(text)) {
                client = matches!(
                    timeout(
                        write,
                        output.send(super::passthrough::client_frame(
                            frame,
                            relay && upstream_binary
                        ))
                    )
                    .await,
                    Ok(Ok(()))
                );
                if !client {
                    if relay {
                        drain_until = Some(disconnect_deadline());
                    }
                    break;
                }
                delivered = true;
            }
            if client && relay && items_fit {
                items_fit = session.conversation.observe_response(
                    event,
                    &claim.id,
                    g.store.8.ws_client_read_limit(),
                );
            }
        }
        if terminal {
            if client && !items_fit {
                // Deliver the terminal event and settle the accepted turn before ending
                // a session whose item ownership table can no longer grow.
                let close = Message::Close(Some(CloseFrame {
                    code: close_code::SIZE,
                    reason: "conversation item limit reached".into(),
                }));
                let _ = timeout(write, output.send(close)).await;
                return Ok(Forward::End);
            }
            return Ok(if client && !failed {
                Forward::Next
            } else {
                Forward::End
            });
        }
    }
    Err(upstream())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_terminal_bounds_follow_the_wire_model_for_sync_stream_and_compact() {
        let model = "gpt-5.3-codex";
        let mut reply = json!({"id":"resp_limits","status":"completed","object":"response","model":model,
            "usage":{"input_tokens":272000,"output_tokens":128000,"total_tokens":400000}});
        assert!(
            meter(
                &reply,
                128000,
                model,
                false,
                MeterKind::Text,
                Default::default()
            )
            .is_ok()
        );
        assert!(
            meter(
                &reply,
                127999,
                model,
                false,
                MeterKind::Text,
                Default::default()
            )
            .is_err()
        );
        reply["usage"]["input_tokens"] = json!(272001);
        reply["usage"]["total_tokens"] = json!(400001);
        assert!(
            meter(
                &reply,
                128000,
                model,
                false,
                MeterKind::Text,
                Default::default()
            )
            .is_err()
        );
        let mut compact = json!({"id":"cmp_limits","object":"response.compaction","output":[],
            "usage":{"input_tokens":272000,"output_tokens":128000}});
        assert!(meter_compact(&compact, 128000, model, false, Default::default()).is_ok());
        compact["usage"]["output_tokens"] = json!(128001);
        assert!(meter_compact(&compact, u64::MAX, model, false, Default::default()).is_err());
        assert!(meter_compact(&compact, u64::MAX, "gpt-4.1", false, Default::default()).is_err());
    }

    #[test]
    fn cache_writes_use_reported_ttl_and_preserve_explicit_zero() {
        let mut reply = json!({"id":"resp_write","model":"gpt-6-luna","status":"completed",
            "usage":{"input_tokens":2402,"output_tokens":5,"cache_creation_input_tokens":50,"input_tokens_details":{
                "cache_write_tokens":2399,"cache_write_tokens_details":{"ttl_30m_tokens":9,"ttl_12h_tokens":2390}}}});
        let read = |r: &Value| {
            meter(
                r,
                128000,
                "gpt-6-luna",
                false,
                MeterKind::Text,
                Default::default(),
            )
            .ok()
            .unwrap()
            .tokens
        };
        let t = read(&reply);
        assert_eq!(
            (t.input, t.writes.total, t.writes.short, t.writes.long),
            (3, 2399, 9, 2390)
        );
        let mut compact = json!({"id":"cmp_cache","object":"response.compaction","output":[],"usage":reply["usage"]});
        let compact_usage = meter_compact(&compact, 5, "gpt-6-luna", false, Default::default())
            .ok()
            .unwrap()
            .tokens;
        assert_eq!(compact_usage.writes, t.writes);
        compact["usage"]["input_tokens_details"]["cache_write_tokens_details"]["unknown_provider_field"] =
            json!("not part of usage");
        let public = super::super::text_usage::public_usage(&compact["usage"], compact_usage);
        assert_eq!(
            public["input_tokens_details"]["cache_write_tokens_details"],
            json!({"ttl_30m_tokens":9,"ttl_12h_tokens":2390})
        );
        for details in [
            json!({"ttl_12h_tokens":2399}),
            json!({"ttl_30m_tokens":0,"ttl_12h_tokens":2398}),
            json!({"ttl_30m_tokens":0.5,"ttl_12h_tokens":2398.5}),
        ] {
            reply["usage"]["input_tokens_details"]["cache_write_tokens_details"] = details;
            let t = read(&reply);
            assert_eq!(
                (t.input, t.writes.total, t.writes.short, t.writes.long),
                (3, 2399, 0, 0)
            );
        }
        reply["usage"]["input_tokens_details"]["cache_write_tokens"] = json!(0);
        assert_eq!(read(&reply).input, 2402);
        reply["usage"]
            .as_object_mut()
            .unwrap()
            .remove("input_tokens_details");
        assert_eq!(read(&reply).writes.total, 50);
    }

    #[test]
    fn first_token_depends_on_the_connection_mode_and_event_content() {
        let part = json!({"type":"output_text","text":" "});
        let item = json!({"type":"message","role":"assistant","content":[part]});
        for (kind, payload, visible, semantic) in [
            ("response.created", json!({}), false, false),
            ("response.in_progress", json!({}), false, false),
            ("response.queued", json!({}), false, false),
            ("codex.rate_limits", json!({}), false, false),
            (
                "response.function_call_arguments.delta",
                json!({"delta":"{"}),
                true,
                true,
            ),
            (
                "response.function_call_arguments.done",
                json!({"arguments":""}),
                false,
                true,
            ),
            (
                "response.reasoning_summary_part.done",
                json!({"part":{"text":" "}}),
                true,
                true,
            ),
            (
                "response.output_item.done",
                json!({"item":{"type":"custom_tool_call","input":"hello"}}),
                true,
                true,
            ),
            ("response.failed", json!({}), false, false),
            (
                "response.output_text.delta",
                json!({"delta":""}),
                false,
                true,
            ),
            ("response.refusal.delta", json!({"delta":"x"}), true, true),
            ("response.output_text.done", json!({"text":" "}), true, true),
            ("response.refusal.done", json!({"refusal":"x"}), false, true),
            (
                "response.output_item.added",
                json!({"item":{"content":[]}}),
                false,
                true,
            ),
            (
                "response.output_item.done",
                json!({"item":item}),
                true,
                true,
            ),
            (
                "response.content_part.added",
                json!({"part":part}),
                true,
                true,
            ),
            ("response.cancelled", json!({}), false, true),
            (
                "response.completed",
                json!({"response":{"output":[]}}),
                false,
                true,
            ),
            (
                "response.done",
                json!({"response":{"output":[item]}}),
                true,
                true,
            ),
        ] {
            assert_eq!(starts_ttft(false, kind, &payload), visible, "{kind}");
            assert_eq!(starts_ttft(true, kind, &payload), semantic, "{kind}");
        }
    }

    #[test]
    fn tool_results_select_the_transport_that_can_forward_their_content() {
        let route = |input: Value| {
            let frame = json!({"type":"response.create","model":"alias","input":input});
            Turn::parse(&frame.to_string(), false)
                .ok()
                .map(|turn| turn.requires_grok())
        };
        let plain = json!({"type":"function_call_output","call_id":"c","output":"ok"});
        assert_eq!(route(json!([plain])), Some(false));
        let mut with_image = plain.clone();
        with_image["output"] =
            json!([{"type":"input_image","image_url":"https://example.invalid/item.png"}]);
        assert_eq!(route(json!([with_image])), Some(true));
        assert_eq!(
            route(json!({"role":"tool","content":{"count":2}})),
            Some(true)
        );
        assert_eq!(
            route(json!([{"type":"item_reference","id":"missing"}, plain])),
            None
        );
    }

    #[test]
    fn continuation_requires_the_latest_settled_turn_on_the_same_model() {
        let model = "gpt-4.1-mini";
        let mut q = json!({"type":"response.create","model":model,"input":"next","previous_response_id":"resp_a"});
        let turn = Turn::parse(&q.to_string(), false).ok().unwrap();
        let mut anchor = Anchor {
            id: "resp_a".into(),
            model: model.into(),
            tokens: 102,
            has_images: true,
        };
        assert_eq!(
            turn.context(Some(&anchor), &Default::default()).ok(),
            Some((102, true))
        );
        assert_eq!(turn.payload(model)["previous_response_id"], "resp_a");
        assert!(turn.context(None, &Default::default()).is_err());
        anchor.id = "resp_b".into();
        assert!(turn.context(Some(&anchor), &Default::default()).is_err());
        anchor.id = "resp_a".into();
        anchor.model = "gpt-4.1-mini-2025-04-14".into();
        assert!(turn.context(Some(&anchor), &Default::default()).is_err());
        q["previous_response_id"] = json!("msg_1");
        assert!(Turn::parse(&q.to_string(), false).is_err());
        q.as_object_mut().unwrap().remove("previous_response_id");
        assert_eq!(
            Turn::parse(&q.to_string(), false)
                .ok()
                .unwrap()
                .context(Some(&anchor), &Default::default())
                .ok(),
            Some((0, false))
        );
    }

    #[test]
    fn only_validated_final_counts_can_be_billed() {
        let r = json!({"id":"resp_fixture","model":"gpt-4.1-mini","usage":{"input_tokens":100,"output_tokens":10,"total_tokens":110,"input_tokens_details":{"cached_tokens":20},"output_tokens_details":{"reasoning_tokens":0}}});
        let m = meter(
            &r,
            16,
            "gpt-4.1-mini",
            false,
            MeterKind::Text,
            Default::default(),
        )
        .ok()
        .unwrap();
        assert_eq!(
            (m.tokens.input, m.tokens.output, m.tokens.cached),
            (80, 10, 20)
        );
        for (pointer, bad) in [
            ("/usage/input_tokens", json!(-1)),
            ("/usage/output_tokens", json!(17)),
            ("/usage/total_tokens", json!(109)),
            ("/usage/input_tokens_details/cached_tokens", json!(101)),
            ("/usage/output_tokens_details", json!({"image_tokens":1})),
            (
                "/usage/input_tokens_details",
                json!({"unknown_billable_dimension":1}),
            ),
            ("/usage", Value::Null),
            ("/model", json!("unpriced")),
            ("/model", json!("gpt-4.1-nano")),
        ] {
            let mut reply = r.clone();
            *reply.pointer_mut(pointer).unwrap() = bad;
            assert!(
                meter(
                    &reply,
                    16,
                    "gpt-4.1-mini",
                    false,
                    MeterKind::Text,
                    Default::default()
                )
                .is_err(),
                "{pointer}"
            );
        }
    }

    #[test]
    fn cancellation_and_provider_frames_belong_to_the_current_response() {
        let mut active = None;
        let bare = r#"{"type":"response.cancel"}"#;
        let named = r#"{"type":"response.cancel","response_id":"resp_one"}"#;
        let cancellation = |text: &str, active: Option<&str>| {
            super::cancellation(serde_json::from_str(text).ok()?, active)
        };
        assert!(cancellation(bare, None).is_some());
        assert!(cancellation(named, None).is_none());
        assert!(
            public_event(
                &json!({"response":{"id":"resp_one"}}),
                "response.created",
                &mut active,
                false
            )
            .is_ok()
        );
        assert!(cancellation(named, active.as_deref()).is_some());
        assert!(cancellation(named, Some("resp_other")).is_none());
        assert!(cancellation(r#"{"type":"response.create"}"#, active.as_deref()).is_none());
        assert!(cancellation(r#"{"type":"response.cancel","input":"unexpected"}"#, None).is_none());
        assert!(
            public_event(
                &json!({"response_id":"resp_other","delta":"x"}),
                "response.output_text.delta",
                &mut active,
                false
            )
            .is_err()
        );
        assert!(
            public_event(
                &json!({"response":{"id":"resp_other"}}),
                "response.completed",
                &mut active,
                false
            )
            .is_err()
        );
    }
}
