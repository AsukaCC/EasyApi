use super::count::Plan;
use super::tariff::group::{self, Quote, Rule};
pub(super) mod antigravity;
mod keepalive;
pub(super) mod stream;
pub(super) mod web_search;
use super::{Error, Gateway, HaikuCache, Result, ServiceTier, Tariff, settlement, usage};
use crate::{groups, personal_keys::crypto, wallet::Amount};
use axum::{
    http::{HeaderMap, header},
    response::Response,
};
use serde_json::{Map, Value};
use sqlx::SqliteConnection;

const MODEL: &str = "claude-haiku-4-5-20251001";
const ALIAS: &str = "claude-haiku-4-5";
const FABLE_5: &str = "claude-fable-5";
const FABLE: &str = "claude-fable-5-1";
const FABLE_52: &str = "claude-fable-5-2";
const MYTHOS_52: &str = "claude-mythos-5-2";

mod bedrock;
pub(super) mod cache_ttl;
mod models;
pub(super) use models::{WireModel, catalog_price_id};

#[derive(Clone, Copy)]
struct WireMeter {
    image_output: bool,
    vertex: bool,
    bedrock: bool,
    model: WireModel,
    max: u64,
    response_pricing: bool,
}

impl WireMeter {
    fn native_name(self, name: &str) -> &str {
        if self.bedrock {
            bedrock_meter_name(name)
        } else {
            meter_name(name, self.vertex)
        }
    }
    fn verified_name(self, name: &str) -> bool {
        WireModel::parse(self.native_name(name)) == Some(self.model)
    }
}
pub(super) fn bedrock_meter_name(name: &str) -> &str {
    let id = crate::accounts::model_names::bedrock_claude_id(name).unwrap_or(name);
    let native = crate::accounts::model_names::without_bedrock_revision(id);
    if priced_v1(native) { native } else { id }
}

fn route_meter_name(route: &crate::accounts::dispatch::Route) -> &str {
    if route.is_bedrock() {
        route
            .profile_meter
            .unwrap_or_else(|| bedrock_meter_name(&route.model))
    } else {
        meter_name(&route.model, route.is_vertex())
    }
}

pub(super) fn meter_name(name: &str, vertex: bool) -> &str {
    if vertex {
        models::vertex_meter_name(name).unwrap_or(name)
    } else {
        name
    }
}

fn unsupported() -> Error {
    Error::new(
        503,
        "billing_service_error",
        "No verified billing policy for this request",
    )
}
fn invalid() -> Error {
    Error::new(
        400,
        "invalid_request_error",
        "Expected a text message and positive max_tokens",
    )
}
fn conflict() -> Error {
    Error::new(
        409,
        "invalid_request_error",
        "A request with this identity was already accepted; it was not sent again",
    )
}
fn upstream() -> Error {
    Error::new(
        502,
        "upstream_error",
        "No verified upstream usage; request requires reconciliation",
    )
}
pub(super) fn provider_error(status: u16) -> Error {
    let (status, kind, message) = match status {
        400 => (400, "upstream_error", "Upstream rejected request"),
        401 => (
            502,
            "upstream_error",
            "Upstream authentication failed, please contact administrator",
        ),
        403 => (
            502,
            "upstream_error",
            "Upstream access forbidden, please contact administrator",
        ),
        429 => (
            429,
            "rate_limit_error",
            "Upstream rate limit exceeded, please retry later",
        ),
        529 => (
            503,
            "overloaded_error",
            "Upstream service overloaded, please retry later",
        ),
        500 | 502 | 503 | 504 => (
            502,
            "upstream_error",
            "Upstream service temporarily unavailable",
        ),
        _ => (502, "upstream_error", "Upstream request failed"),
    };
    Error::new(status, kind, message)
}
pub(super) fn priced_v1(model: &str) -> bool {
    WireModel::parse(model).is_some()
}

fn cache_control(v: &Value) -> bool {
    v.as_object().is_some_and(|fields| {
        fields.keys().all(|k| matches!(k.as_str(), "type" | "ttl"))
            && v["type"] == "ephemeral"
            && fields
                .get("ttl")
                .is_none_or(|ttl| matches!(ttl.as_str(), Some("5m" | "1h")))
    })
}

fn text_block(block: &Value) -> bool {
    block.as_object().is_some_and(|o| {
        o.keys()
            .all(|k| matches!(k.as_str(), "type" | "text" | "cache_control"))
            && o.get("cache_control").is_none_or(cache_control)
            && block["type"] == "text"
            && block["text"].is_string()
    })
}

fn text(v: &Value) -> bool {
    v.is_string()
        || v.as_array()
            .is_some_and(|a| !a.is_empty() && a.iter().all(text_block))
}

fn image_block(block: &Value) -> bool {
    if block["type"] != "image" || !block.get("cache_control").is_none_or(cache_control) {
        return false;
    }
    let source = &block["source"];
    match source["type"].as_str() {
        Some("base64") => {
            matches!(
                source["media_type"].as_str(),
                Some("image/png" | "image/jpeg" | "image/gif" | "image/webp")
            ) && source["data"].as_str().is_some_and(|data| !data.is_empty())
        }
        Some("url") => source["url"]
            .as_str()
            .is_some_and(|url| !url.trim().is_empty()),
        _ => false,
    }
}

fn pdf_block(block: &Value) -> bool {
    let source = &block["source"];
    match source["type"].as_str() {
        Some("base64") => {
            source["media_type"] == "application/pdf"
                && source["data"].as_str().is_some_and(|s| !s.is_empty())
        }
        Some("url") => source["url"].as_str().is_some_and(|s| !s.trim().is_empty()),
        _ => false,
    }
}

fn message_content(role: &str, content: &Value, policy: PayloadPolicy) -> bool {
    content.is_string()
        || content.as_array().is_some_and(|blocks| {
            !blocks.is_empty()
                && blocks.iter().all(|block| {
                    if !block.get("cache_control").is_none_or(cache_control) {
                        return false;
                    }
                    match (role, block["type"].as_str()) {
                        (_, Some("text")) => text_block(block),
                        ("assistant", Some("thinking")) => {
                            block["thinking"].is_string()
                                && block.get("signature").is_none_or(|v| {
                                    v.is_string()
                                        || (matches!(policy, PayloadPolicy::AntigravityOAuth)
                                            && v.is_null())
                                })
                        }
                        ("assistant", Some("redacted_thinking")) => {
                            block["data"].is_string()
                                && block.get("signature").is_none_or(Value::is_string)
                        }
                        ("user", Some("document")) => pdf_block(block),
                        ("user", Some("image")) => image_block(block),
                        ("assistant", Some("server_tool_use"))
                            if matches!(policy, PayloadPolicy::GrokResponses) =>
                        {
                            block["name"] == "web_search"
                                && block["id"].is_string()
                                && block["input"].is_object()
                        }
                        ("assistant", Some("web_search_tool_result"))
                            if matches!(policy, PayloadPolicy::GrokResponses) =>
                        {
                            block["tool_use_id"].is_string()
                                && (block["content"].is_array() || block["content"].is_object())
                        }
                        ("assistant", Some("tool_use")) => {
                            block["id"].is_string()
                                && block["name"].is_string()
                                && block["input"].is_object()
                        }
                        ("user", Some("tool_result")) => {
                            block["tool_use_id"].is_string()
                                && block.get("is_error").is_none_or(Value::is_boolean)
                                && block.get("content").is_none_or(|v| {
                                    v.is_string()
                                        || v.as_array().is_some_and(|a| {
                                            a.iter().all(|b| {
                                                text_block(b)
                                                    || image_block(b)
                                                    || (matches!(
                                                        policy,
                                                        PayloadPolicy::AntigravityOAuth
                                                    ) && antigravity::tool_attachment(b))
                                            })
                                        })
                                })
                        }
                        _ => false,
                    }
                })
        })
}

fn client_tool(tool: &Value) -> bool {
    tool.get("type").is_none_or(|kind| kind == "custom")
        && tool["name"].is_string()
        && tool["input_schema"].is_object()
        && tool.get("cache_control").is_none_or(cache_control)
}

pub(super) fn output_effort(body: &Map<String, Value>) -> Option<&'static str> {
    let effort = body.get("output_config")?.get("effort")?.as_str()?.trim();
    ["low", "medium", "high", "xhigh", "max"]
        .into_iter()
        .find(|level| effort.eq_ignore_ascii_case(level))
}

fn validate(
    body: &Map<String, Value>,
    headers: &HeaderMap,
    model: WireModel,
    bedrock_cc: bool,
    route: &crate::accounts::dispatch::Route,
) -> Result<u64> {
    validate_payload(
        body,
        headers,
        model.limits(),
        PayloadPolicy::Messages {
            between_tools: model.signed_history_by_default(),
            direct_oauth: route.direct_oauth.is_some(),
            vertex: route.is_vertex(),
        },
        bedrock_cc,
    )
}

#[derive(Clone, Copy)]
pub(super) enum PayloadPolicy {
    Messages {
        between_tools: bool,
        direct_oauth: bool,
        vertex: bool,
    },
    Responses,
    GrokResponses,
    AntigravityOAuth,
}
pub(super) fn validate_payload(
    body: &Map<String, Value>,
    headers: &HeaderMap,
    limits: super::tariff::Limits,
    policy: PayloadPolicy,
    bedrock_cc: bool,
) -> Result<u64> {
    let vertex = matches!(policy, PayloadPolicy::Messages { vertex: true, .. });
    let unpriced_beta = headers
        .get_all("anthropic-beta")
        .iter()
        .flat_map(|value| value.as_bytes().split(|byte| *byte == b','))
        .map(<[u8]>::trim_ascii)
        .any(|token| {
            if vertex
                && matches!(
                    token,
                    b"context-management-2025-06-27" | b"context-1m-2025-08-07"
                )
            {
                return false;
            }
            if matches!(
                policy,
                PayloadPolicy::Messages {
                    direct_oauth: true,
                    ..
                }
            ) && token == crate::accounts::dispatch::anthropic_oauth::BETA.as_bytes()
            {
                return false;
            }
            if bedrock_cc
                && std::str::from_utf8(token).is_ok_and(super::count::bedrock_cc::supported)
            {
                return false;
            }
            if matches!(
                policy,
                PayloadPolicy::Responses | PayloadPolicy::GrokResponses
            ) && token == b"fast-mode-2026-02-01"
            {
                return false;
            }
            !matches!(
                token,
                b"" | b"claude-code-20250219"
                    | b"interleaved-thinking-2025-05-14"
                    | b"fine-grained-tool-streaming-2025-05-14"
                    | b"prompt-caching-scope-2026-01-05"
                    | b"effort-2025-11-24"
                    | b"redact-thinking-2026-02-12"
                    | b"extended-cache-ttl-2025-04-11"
            )
        });
    if unpriced_beta
        || body.get("output_config").is_some_and(|config| {
            !config
                .as_object()
                .is_some_and(|fields| fields.keys().all(|field| field == "effort"))
        })
        || body.get("tools").is_some_and(|v| {
            !v.as_array().is_some_and(|a| {
                a.iter().all(|tool| match policy {
                    PayloadPolicy::AntigravityOAuth => antigravity::supports_tool(tool),
                    PayloadPolicy::GrokResponses => {
                        super::grok_search::messages_tool(tool) || client_tool(tool)
                    }
                    _ => {
                        client_tool(tool)
                            || (bedrock_cc
                                && matches!(
                                    tool["type"].as_str(),
                                    Some(
                                        "computer_20241022"
                                            | "computer_20250124"
                                            | "computer_20251124"
                                            | "tool_search_tool_regex_20251119"
                                            | "tool_search_tool_bm25_20251119"
                                    )
                                ))
                    }
                })
            })
        })
        || headers
            .get("anthropic-version")
            .is_some_and(|h| h != "2023-06-01")
        || body.keys().any(|k| {
            if (vertex || bedrock_cc)
                && matches!(k.as_str(), "context_management" | "anthropic_version")
            {
                return false;
            }
            if bedrock_cc && matches!(k.as_str(), "anthropic_beta" | "anthropic_version") {
                return false;
            }
            !matches!(
                k.as_str(),
                "model"
                    | "messages"
                    | "max_tokens"
                    | "stream"
                    | "system"
                    | "metadata"
                    | "thinking"
                    | "output_config"
                    | "tools"
                    | "tool_choice"
                    | "temperature"
                    | "top_p"
                    | "top_k"
                    | "stop_sequences"
                    | "cache_control"
            )
        })
    {
        return Err(unsupported());
    }
    let max = body
        .get("max_tokens")
        .and_then(Value::as_u64)
        .and_then(|n| limits.output_cap(Some(n)))
        .ok_or_else(invalid)?;
    if body.get("stream").is_some_and(|s| !s.is_boolean())
        || body
            .get("thinking")
            .is_some_and(|v| match v["type"].as_str() {
                Some("enabled" | "disabled" | "adaptive") => false,
                Some("between_tools") => !matches!(
                    policy,
                    PayloadPolicy::Messages {
                        between_tools: true,
                        ..
                    }
                ),
                _ => true,
            })
        || body.get("system").is_some_and(|s| !text(s))
        || body.get("cache_control").is_some_and(|v| !cache_control(v))
        || !body
            .get("messages")
            .and_then(Value::as_array)
            .is_some_and(|a| {
                !a.is_empty()
                    && a.iter().all(|v| {
                        v.as_object().is_some_and(|m| {
                            m.len() == 2
                                && match v["role"].as_str() {
                                    Some(role @ ("user" | "assistant")) => {
                                        message_content(role, &v["content"], policy)
                                    }
                                    Some("system")
                                        if matches!(
                                            policy,
                                            PayloadPolicy::Responses
                                                | PayloadPolicy::GrokResponses
                                                | PayloadPolicy::AntigravityOAuth
                                        ) =>
                                    {
                                        message_content("user", &v["content"], policy)
                                    }
                                    _ => false,
                                }
                        })
                    })
            })
    {
        return Err(invalid());
    }
    Ok(max)
}

// All 0020 receipts use tariff v1. Future prices need a versioned migration,
// not an edit to these coefficients: recovery must use the admitted tariff.
#[cfg(test)]
fn cost_v1(input: u64, output: u64, rate: i64) -> Result<(Amount, Amount)> {
    Tariff::Messages.cost(input, output, 0, rate, None, false)
}
pub(super) struct Claim {
    pub(super) responses_image: Option<Box<super::images::ResponsesImagePrice>>,
    pub(super) gemini_image: Option<super::images::GeminiImagePrice>,
    pub(super) platform: &'static str,
    pub(super) billing_group: Option<String>,
    pub(super) subscription_id: Option<String>,
    search_price: Option<String>,
    search_reserve: Amount,
    price_catalog: std::sync::Arc<crate::model_channels::Catalog>,
    response_pricing: Option<Box<ResponsePricing>>,
    tier_pricing: Option<Box<ResponsePricing>>,
    pub(super) missing_price: bool,
    account_catalog_quote: Option<String>,
    pub(super) channel_model: Option<String>,
    channel: Option<Channel>,
    group_rules: Vec<Rule>,
    group_long_context: bool,
    pub(super) quote: Quote,
    pub(super) tariff: Tariff,
    pub(super) tier: Option<ServiceTier>,
    pub(super) priority_at_standard: bool,
    pub(super) id: String,
    pub(super) rate: i64,
    pub(super) max: u64,
    pub(super) image_input: bool,
    pub(super) estimated_input: u64,
}
struct ResponsePricing {
    regional_vertex: bool,
    anthropic_ttl: bool,
    baseline: String,
    configured: bool,
    account_long_context: bool,
    pricing_at: i64,
    effort: Option<String>,
}

type Channel = std::sync::Arc<crate::model_channels::BillingChannel>;

pub(super) async fn price_channel(
    db: &mut SqliteConnection,
    group: Option<&str>,
    previous: Option<&Claim>,
) -> Result<Option<Channel>> {
    if let Some(previous) = previous {
        return Ok(previous.channel.clone());
    }
    Ok(crate::model_channels::billing_channel(db, group)
        .await?
        .map(std::sync::Arc::new))
}

struct QuoteContext<'a> {
    regional_vertex: bool,
    group_rules: &'a [Rule],
    channel: Option<&'a crate::model_channels::BillingChannel>,
    platform: &'a str,
    tier: Option<ServiceTier>,
    effort: Option<&'a str>,
    pricing_at: i64,
    group_long_context: bool,
}

impl QuoteContext<'_> {
    fn resolve(&self, model: group::TextModel<'_>) -> Result<(Quote, bool)> {
        self.resolve_for(model.name, model)
    }

    fn resolve_for(
        &self,
        billing_name: &str,
        model: group::TextModel<'_>,
    ) -> Result<(Quote, bool)> {
        if let Some(rule) = group::matched(self.group_rules, billing_name) {
            Ok((rule.group_price(model, self.tier, self.effort)?, true))
        } else if let Some(rule) = self
            .channel
            .and_then(|c| c.price(self.platform, billing_name))
        {
            Ok((
                rule.channel_price(
                    model,
                    self.tier,
                    self.effort,
                    self.pricing_at,
                    self.group_long_context,
                )?,
                true,
            ))
        } else {
            Ok((
                model
                    .catalog_quote(self.tier, self.pricing_at, self.effort)?
                    .regional_catalog(self.regional_vertex),
                false,
            ))
        }
    }
}

impl Claim {
    pub(super) fn matches_billing(&self, group: Option<&str>, subscription: Option<&str>) -> bool {
        self.billing_group.as_deref() == group && self.subscription_id.as_deref() == subscription
    }

    pub(super) fn receipt_cost(
        &self,
        quote: &Quote,
        t: super::TextTokens,
        search_count: i64,
    ) -> Result<(String, String)> {
        let search = super::grok_search::surcharge(self.search_price.as_deref(), search_count)?;
        let (base, actual) =
            quote.cost_with_search(t, self.rate, self.priority_at_standard, &search)?;
        let total = if self.subscription_id.is_some() {
            let units = quote.base_e10(t, &search)?;
            groups::point_number(units, 10).to_string()
        } else {
            base.text()
        };
        Ok((total, actual.text()))
    }

    fn wire_meter(&self, route: &crate::accounts::dispatch::Route) -> Result<WireMeter> {
        Ok(WireMeter {
            image_output: route.oauth_messages.is_some(),
            vertex: route.is_vertex(),
            bedrock: route.is_bedrock(),
            model: WireModel::parse(route_meter_name(route)).ok_or_else(unsupported)?,
            max: self.max,
            response_pricing: self.uses_response_price(),
        })
    }

    pub(super) fn uses_response_price(&self) -> bool {
        self.channel
            .as_ref()
            .is_some_and(|c| c.source == crate::model_channels::BillingSource::ResponseModel)
    }

    // Resolve from the same frozen group, channel and catalog used at admission.
    pub(super) fn lower_tier_quote(
        &self,
        observed: &super::response_model::Observation,
        tokens: super::TextTokens,
        account: &crate::accounts::openai_ws::Account,
        adopted: Option<&Quote>,
    ) -> Option<(ServiceTier, Quote)> {
        let tier = ServiceTier::cheaper(self.tier, observed.tier, account.ignore_default_tier)?;
        let pricing = self.tier_pricing.as_ref()?;
        let name = if adopted.is_some() {
            observed.distinct_declaration(&pricing.baseline)?
        } else {
            &pricing.baseline
        };
        let long_context = self.group_long_context && pricing.account_long_context;
        let tariff = Tariff::responses_price_id(name)
            .and_then(Tariff::responses)
            .unwrap_or(self.tariff)
            .with_long_context(long_context);
        let context = QuoteContext {
            regional_vertex: pricing.regional_vertex,
            group_rules: &self.group_rules,
            channel: self.channel.as_deref(),
            platform: self.platform,
            tier: Some(tier),
            effort: pricing.effort.as_deref(),
            pricing_at: pricing.pricing_at,
            group_long_context: self.group_long_context,
        };
        let (candidate, _) = context
            .resolve(group::TextModel {
                image_rates: self.image_input,
                declared: adopted.is_some(),
                anthropic_ttl: pricing.anthropic_ttl,
                name,
                tariff,
                catalog: &self.price_catalog,
                long_context,
            })
            .ok()?;
        let original = adopted.unwrap_or(&self.quote);
        if !original.permits_response_quote(&candidate, tokens)
            || candidate.base_decimal(tokens) > original.base_decimal(tokens)
        {
            return None;
        }
        Some((tier, candidate))
    }

    pub(super) fn response_quote(
        &self,
        observed: &super::response_model::Observation,
        tokens: super::TextTokens,
        account: Option<&crate::accounts::openai_ws::Account>,
    ) -> Option<Quote> {
        let pricing = self.response_pricing.as_ref()?;
        let name = observed.distinct_declaration(&pricing.baseline)?;
        let platform = self.platform;
        let context = QuoteContext {
            regional_vertex: pricing.regional_vertex,
            group_rules: &self.group_rules,
            channel: self.channel.as_deref(),
            platform,
            tier: self.tier,
            effort: pricing.effort.as_deref(),
            pricing_at: pricing.pricing_at,
            group_long_context: self.group_long_context,
        };
        let configured = group::matched(&self.group_rules, name).is_some()
            || self
                .channel
                .as_ref()
                .is_some_and(|c| c.price(platform, name).is_some());
        if !configured
            && (pricing.configured
                || account.is_some_and(|a| a.requires_configured_price(name))
                || !self.price_catalog.identifies_token_price(name))
        {
            return None;
        }
        let long_context = self.group_long_context && pricing.account_long_context;
        let tariff = if matches!(self.tariff, Tariff::Messages | Tariff::GeminiNative) {
            self.tariff
        } else {
            Tariff::responses_price_id(name)
                .and_then(Tariff::responses)
                .map(|t| {
                    t.with_long_context(long_context)
                        .at_request_time(pricing.pricing_at, self.tier)
                })
                .unwrap_or_else(|| {
                    if crate::accounts::is_cn_or_opencode(platform) {
                        Tariff::ProviderText
                    } else {
                        self.tariff
                    }
                })
        };
        let model = group::TextModel {
            image_rates: self.platform == "grok"
                || self.image_input
                    && (self.platform == "antigravity"
                        || self.platform == "openai"
                            && matches!(self.tariff, Tariff::Responses { .. })),
            declared: true,
            anthropic_ttl: pricing.anthropic_ttl,
            name,
            tariff,
            catalog: &self.price_catalog,
            long_context,
        };
        let (candidate, _) = context.resolve(model).ok()?;
        if !self.quote.permits_response_quote(&candidate, tokens)
            || candidate
                .cost(tokens, self.rate, self.priority_at_standard)
                .is_err()
        {
            return None;
        }
        Some(candidate)
    }

    pub(super) fn catalog(
        store: &crate::Store,
        previous: Option<&Self>,
    ) -> std::sync::Arc<crate::model_channels::Catalog> {
        previous.map_or_else(
            || store.8.price_catalog.snapshot(),
            |c| c.price_catalog.clone(),
        )
    }

    pub(super) fn group_rules(&self) -> &[Rule] {
        &self.group_rules
    }

    pub(super) fn channel_id(&self) -> Option<&str> {
        self.channel.as_ref().map(|c| c.id.as_str())
    }

    pub(super) async fn discard_rejected(&self, store: &crate::Store) -> Result<()> {
        Self::release_reservation(store, &self.id).await
    }
    async fn release_reservation(store: &crate::Store, id: &str) -> Result<()> {
        sqlx::query("DELETE FROM message_calls WHERE id=? AND state='sending'")
            .bind(id)
            .execute(&store.0)
            .await?;
        Ok(())
    }
}

pub(super) fn request_identity(headers: &HeaderMap) -> Result<Option<&str>> {
    let mut supplied = headers.get_all("idempotency-key").iter();
    let token = supplied
        .next()
        .map(|v| {
            v.to_str()
                .ok()
                .filter(|s| {
                    !s.is_empty() && s.len() <= 128 && s.bytes().all(|c| c.is_ascii_graphic())
                })
                .ok_or_else(invalid)
        })
        .transpose()?;
    if supplied.next().is_some() {
        return Err(invalid());
    }
    Ok(token)
}
pub(super) async fn prepare(
    g: &Gateway,
    auth: &mut usage::Authorized,
    plan: &Plan,
    headers: &HeaderMap,
    outbound: &super::count::Outbound,
    size: usize,
    pricing: &mut super::profit::MessagesPricing,
    previous: Option<&Claim>,
) -> Result<Claim> {
    let payload = &outbound.payload;
    let route = &plan.route;
    let max = if outbound.web_search {
        0
    } else {
        let wire = WireModel::parse(route_meter_name(route)).ok_or_else(unsupported)?;
        if let Some(oauth) = &route.oauth_messages {
            let requested = validate_payload(
                payload,
                &outbound.headers,
                wire.limits(),
                PayloadPolicy::AntigravityOAuth,
                outbound.bedrock_cc,
            )?;
            wire.limits()
                .output_cap(Some(antigravity::output_limit(
                    payload,
                    oauth.envelope["model"].as_str().ok_or_else(invalid)?,
                    requested,
                )))
                .ok_or_else(invalid)?
        } else {
            validate(payload, &outbound.headers, wire, outbound.bedrock_cc, route)?
        }
    };
    let requested = payload["model"].as_str().ok_or_else(invalid)?;
    let model = if plan.forwarded.is_some() {
        requested.trim()
    } else {
        requested
    };
    let prior_price = previous.filter(|c| c.billing_group == auth.row.group_id);
    let channel = price_channel(&mut auth.tx, auth.row.group_id.as_deref(), prior_price).await?;
    use crate::model_channels::BillingSource;
    let quote_model = match channel.as_ref().map(|c| c.source) {
        Some(BillingSource::Requested) => Some(model),
        Some(BillingSource::Upstream | BillingSource::ResponseModel) => Some(
            plan.channel_model
                .as_deref()
                .unwrap_or_else(|| plan.policy_model(requested)),
        ),
        _ => None,
    };
    // The actual upstream model governs wire limits. The billing name can be
    // an account or channel alias, resolved under the admission snapshot.
    let mut config: Map<String, Value> =
        serde_json::from_str(auth.row.group_config.as_deref().unwrap_or("{}"))?;
    // The scheduling plan has already resolved the Claude Code restriction.
    config.remove("claude_code_only");
    // Antigravity applies its privacy check during selection. Native Anthropic
    // accounts meet this requirement by definition in the pinned provider.
    config.remove("require_privacy_set");
    if route.oauth_messages.is_some() || route.direct_oauth.is_some() {
        config.remove("require_oauth_only");
    }
    config.remove("fallback_group_id");
    // The pinned Messages handler stores this setting but never uses it for dispatch.
    config.remove("fallback_group_id_on_invalid_request");
    let group_long_context = match config.remove("long_context_pricing_enabled") {
        None => true,
        Some(value) => value.as_bool().ok_or_else(unsupported)?,
    };
    if !crate::groups::basic_text_config(&config) {
        return Err(unsupported());
    }
    let token = request_identity(headers)?;
    let effort = output_effort(payload);
    let pricing_at = pricing.at.timestamp();
    let user_price = match &plan.ranked_price {
        Some(price) => price,
        None => pricing.user(&mut auth.tx, &auth.row).await?,
    };
    let tiers = if prior_price.is_none() && auth.row.group_id.is_some() {
        auth.row
            .dispatch_tiers(true, true)?
            .ok_or_else(unsupported)?
    } else {
        usage::GroupTiers::default()
    };
    let claim = admit_request(
        &g.store,
        g.zone,
        auth,
        if route.antigravity_model.is_some() {
            MeterMode::AntigravityMessages
        } else if outbound.web_search {
            MeterMode::WebSearch
        } else {
            MeterMode::Messages {
                bedrock: route.is_bedrock(),
                profile_meter: route.profile_meter,
                vertex: route.is_vertex(),
            }
        },
        Admission {
            grok_search_endpoint: None,
            search_query: None,
            frozen_price: Some(user_price),
            image_input: route.oauth_messages.is_some(),
            pricing_at,
            tariff: Tariff::Messages,
            price_catalog: Claim::catalog(&g.store, previous),
            account_long_context: true,
            allow_response_price: !outbound.web_search,
            requested_effort: effort,
            effective_effort: effort,
            group_rules: tiers.model_pricing.as_deref().unwrap_or_default(),
            group_long_context,
            channel,
            missing_price: false,
            quote_model,
            billing_model: Some(
                plan.channel_model
                    .as_deref()
                    .or(plan.forwarded.as_deref())
                    .unwrap_or(model),
            ),
            channel_model: plan.channel_model.as_deref(),
            tier: None,
            free_openai_fast: false,
            chat_platform: None,
            chat_upstream: None,
            provider_messages: false,
            responses_upstream: None,
            responses_http: None,
            native_compaction_v2: false,
            compact: None,
            previous,
            token,
            payload,
            requested: model,
            target: if outbound.web_search {
                plan.channel_model
                    .as_deref()
                    .unwrap_or_else(|| plan.policy_model(requested))
            } else {
                &route.model
            },
            account: &route.account_id,
            meter_account: route.meter_quota,
            estimated_input: if outbound.web_search {
                0
            } else {
                (size / 4) as u64
            },
            max,
        },
    )
    .await?;
    if let Some(binding) = &route.session_binding {
        binding
            .admit(&mut auth.tx, &route.account_id, &claim.id)
            .await?;
    }
    Ok(claim)
}

pub(super) struct Admission<'a> {
    pub grok_search_endpoint: Option<&'a str>,
    pub search_query: Option<&'a str>,
    pub frozen_price: Option<&'a super::profit::UserPrice>,
    pub price_catalog: std::sync::Arc<crate::model_channels::Catalog>,
    pub account_long_context: bool,
    pub allow_response_price: bool,
    pub channel: Option<Channel>,
    pub missing_price: bool,
    pub quote_model: Option<&'a str>,
    pub pricing_at: i64,
    pub requested_effort: Option<&'a str>,
    pub effective_effort: Option<&'a str>,
    pub group_long_context: bool,
    pub group_rules: &'a [Rule],
    pub tariff: Tariff,
    pub tier: Option<ServiceTier>,
    pub free_openai_fast: bool,
    pub billing_model: Option<&'a str>,
    pub channel_model: Option<&'a str>,
    pub chat_platform: Option<&'static str>,
    pub chat_upstream: Option<&'a str>,
    pub provider_messages: bool,
    pub responses_upstream: Option<&'a str>,
    pub responses_http: Option<bool>,
    pub native_compaction_v2: bool,
    pub compact: Option<&'a super::responses_ws::http::Compact>,
    pub previous: Option<&'a Claim>,
    pub token: Option<&'a str>,
    pub payload: &'a Map<String, Value>,
    pub requested: &'a str,
    pub target: &'a str,
    pub account: &'a str,
    pub meter_account: bool,
    pub image_input: bool,
    pub estimated_input: u64,
    pub max: u64,
}
pub(super) enum MeterMode<'a> {
    ResponsesWs {
        bridge: bool,
        compaction: bool,
    },
    Messages {
        bedrock: bool,
        profile_meter: Option<&'static str>,
        vertex: bool,
    },
    AntigravityMessages,
    AlphaSearch {
        quota_platform: &'static str,
    },
    Upstream {
        responses_http: bool,
    },
    WebSearch,
    GeminiNative {
        upstream_endpoint: &'static str,
        forwarded: &'a str,
        action: crate::accounts::dispatch::gemini::Action,
        regional_vertex: bool,
    },
    Fingerprint {
        platform: &'static str,
        upstream: Option<&'a str>,
    },
}
pub(super) async fn admit_request(
    store: &crate::Store,
    zone: chrono_tz::Tz,
    auth: &mut usage::Authorized,
    mode: MeterMode<'_>,
    request: Admission<'_>,
) -> Result<Claim> {
    let web_search = matches!(mode, MeterMode::WebSearch);
    let antigravity_messages = matches!(mode, MeterMode::AntigravityMessages);
    let Admission {
        grok_search_endpoint,
        search_query,
        frozen_price,
        image_input,
        price_catalog,
        account_long_context,
        allow_response_price,
        channel,
        quote_model,
        missing_price,
        pricing_at,
        requested_effort,
        effective_effort,
        group_rules,
        group_long_context,
        tariff,
        billing_model,
        channel_model,
        tier,
        free_openai_fast,
        responses_http,
        chat_upstream,
        responses_upstream,
        provider_messages,
        chat_platform,
        native_compaction_v2,
        compact,
        previous,
        token,
        payload,
        requested: model,
        target,
        account,
        meter_account,
        estimated_input,
        max,
    } = request;
    let (ws_bridge, ws_compaction) = match mode {
        MeterMode::ResponsesWs { bridge, compaction } => (bridge, compaction),
        _ => (false, false),
    };
    let grok_compact = match (chat_platform, compact, ws_compaction) {
        (Some("grok"), Some(path), _) if path.explicit => Some("explicit"),
        (Some("grok"), Some(_), _) => Some("promoted"),
        (Some("grok"), None, true) => Some("ws_trigger"),
        _ => None,
    };
    let upstream_compact = compact.filter(|_| chat_platform != Some("grok"));
    let ws_compaction = ws_compaction && chat_platform != Some("grok");
    let upstream_stream = if ws_bridge {
        Some(true)
    } else {
        responses_http
    };
    let bedrock = matches!(mode, MeterMode::Messages { bedrock: true, .. });
    let profile_meter = match mode {
        MeterMode::Messages { profile_meter, .. } => profile_meter,
        _ => None,
    };
    let stored_model = if bedrock {
        profile_meter.unwrap_or_else(|| bedrock_meter_name(target))
    } else {
        meter_name(
            target,
            matches!(mode, MeterMode::Messages { vertex: true, .. }),
        )
    };
    let vertex_upstream_model = (!bedrock && stored_model != target).then_some(target);
    let group = auth.row.group_id.as_deref();
    use crate::accounts::dispatch::gemini::Action as GeminiAction;
    let gemini_generation_model = match mode {
        MeterMode::GeminiNative {
            action: GeminiAction::Generate | GeminiAction::Stream,
            forwarded,
            ..
        } => Some(forwarded),
        _ => None,
    };
    let generate = gemini_generation_model.is_some();
    let gemini_stream = matches!(
        mode,
        MeterMode::GeminiNative {
            action: GeminiAction::Stream,
            ..
        }
    );
    let regional_vertex = matches!(
        mode,
        MeterMode::GeminiNative {
            regional_vertex: true,
            ..
        }
    );
    let gemini_endpoint = match mode {
        MeterMode::GeminiNative {
            upstream_endpoint, ..
        } => Some(upstream_endpoint),
        _ => None,
    };
    let gemini_simple = gemini_endpoint.is_some() && store.8.simple_mode;
    let messages_simple = store.8.simple_mode
        && (provider_messages
            || web_search
            || antigravity_messages
            || matches!(mode, MeterMode::Messages { .. }));
    let embeddings_simple = tariff == Tariff::Embeddings && store.8.simple_mode;
    let search_quota_platform = match mode {
        MeterMode::AlphaSearch { quota_platform } => Some(quota_platform),
        _ => None,
    };
    let search_simple = search_quota_platform.is_some() && store.8.simple_mode;
    let native_search = matches!(tariff, Tariff::GrokSearch { .. });
    let grok_search_simple = native_search && store.8.simple_mode;
    let is_responses_http = matches!(
        mode,
        MeterMode::Upstream {
            responses_http: true
        }
    );
    let is_responses_ws = matches!(mode, MeterMode::ResponsesWs { .. });
    let ws_simple = is_responses_ws && store.8.simple_mode;
    let responses_simple = is_responses_http && store.8.simple_mode;
    let chat_simple = chat_upstream.is_some() && store.8.simple_mode;
    let simple = gemini_simple
        || messages_simple
        || embeddings_simple
        || search_simple
        || grok_search_simple
        || chat_simple
        || responses_simple
        || ws_simple;
    let subscription = auth.subscription_id.as_deref();
    if !simple && subscription.is_some() != (auth.row.group_type.as_deref() == Some("subscription"))
    {
        return Err(Error::storage());
    }
    let owner = &auth.row.user_id;
    let key = &auth.row.id;
    let id = previous.map_or_else(
        || uuid::Uuid::now_v7().to_string(),
        |claim| claim.id.clone(),
    );
    let token = if native_search {
        Some(id.as_str())
    } else {
        token
    };
    let tag = crypto::digest(
        &store.1,
        if chat_platform == Some("typesafe") {
            b"typesafe/systemone/id/v1"
        } else if native_search {
            b"grok-search/http/id/v1"
        } else if matches!(tariff, Tariff::AlphaSearch { .. }) {
            b"alpha-search/http/id/v1"
        } else if tariff == Tariff::GeminiNative {
            if gemini_stream {
                b"gemini/stream/id/v1"
            } else if generate {
                b"gemini/generate/id/v1"
            } else {
                b"gemini/count/id/v1"
            }
        } else if tariff == Tariff::Embeddings {
            b"embeddings/http/id/v1"
        } else if provider_messages || tariff == Tariff::Messages {
            b"messages/id/v1"
        } else if chat_upstream.is_some() {
            b"chat/http/id/v1"
        } else if responses_http.is_some() {
            b"responses/http/id/v1"
        } else {
            b"responses/id/v1"
        },
        token.unwrap_or(&id).as_bytes(),
    );
    let db = &mut *auth.tx;
    // The replacement is admitted and committed under the same write lock.
    // On any failed admission the caller rolls back, restoring the old reservation.
    let moved_group = (is_responses_ws
        || is_responses_http
        || chat_upstream.is_some()
        || search_quota_platform.is_some()
        || tariff == Tariff::Embeddings
        || provider_messages
        || matches!(
            mode,
            MeterMode::Messages { .. } | MeterMode::WebSearch | MeterMode::AntigravityMessages
        ))
        && previous.is_some_and(|p| p.billing_group.as_deref() != group);
    let (payload_tag, created_us, saved_price, previous_windows) = if let Some(prior) = previous {
        let (payload_tag, rate, created_us, rule, windows) = sqlx::query_as::<_, (Vec<u8>, i64, i64, Option<String>, Option<bool>)>(
            "DELETE FROM message_calls WHERE id=? AND key_id=? AND user_id=? AND group_id IS ?
             AND request_tag=? AND subscription_id IS ? AND state='sending' AND tariff=? AND price_version IS ? AND coalesce(group_text_quote,haiku_text_quote,responses_catalog_quote) IS ? AND coalesce(haiku_account_catalog_quote,responses_account_catalog_quote) IS ? AND channel_id IS ? AND channel_mapped_model IS ? AND (CASE WHEN responses_ws_bridge=0 THEN responses_http_stream END) IS ? AND (chat_upstream IS NOT NULL)=? AND chat_platform IS ? AND native_compaction_v2=? AND compact_suffix IS ? AND compact_inbound=? AND grok_compact IS ? AND provider_messages=? AND antigravity_messages=? AND messages_simple=? AND embeddings_simple=? AND alpha_search_simple=? AND grok_search_simple=? AND chat_simple=? AND responses_simple=? AND ws_simple=? AND search_quota_platform IS ?
             RETURNING payload_tag,rate_e8,created_us,dynamic_rule,CASE WHEN messages_simple=1 OR embeddings_simple=1 OR alpha_search_simple=1 OR grok_search_simple=1 OR chat_simple=1 OR responses_simple=1 OR ws_simple=1 THEN meter_windows END",
        )
        .bind(&id)
        .bind(key)
        .bind(owner)
        .bind(if moved_group { prior.billing_group.as_deref() } else { group })
        .bind(&tag)
        .bind(if moved_group { prior.subscription_id.as_deref() } else { subscription })
        .bind(prior.tariff.receipt_kind())
        .bind(prior.tariff.version())
        .bind(serde_json::to_string(&prior.quote)?)
        .bind(&prior.account_catalog_quote)
        .bind(prior.channel_id())
        .bind(&prior.channel_model)
        .bind(responses_http)
        .bind(chat_upstream.is_some())
        .bind(chat_platform)
        .bind(native_compaction_v2)
        .bind(upstream_compact.map(|c| c.suffix.as_str()))
        .bind(upstream_compact.is_some_and(|c| c.explicit))
        .bind(grok_compact)
        .bind(provider_messages)
        .bind(antigravity_messages)
        .bind(messages_simple)
        .bind(embeddings_simple)
        .bind(search_simple)
        .bind(grok_search_simple)
        .bind(chat_simple)
        .bind(responses_simple)
        .bind(ws_simple)
        .bind(search_quota_platform)
        .fetch_optional(&mut *db)
        .await?
        .ok_or_else(conflict)?;
        (
            payload_tag,
            created_us,
            Some((rate, rule)).filter(|_| !moved_group),
            windows,
        )
    } else {
        let payload_bytes = match (compact, search_query) {
            (Some(path), _) => serde_json::to_vec(&(&path.suffix, payload))?,
            (_, Some(query)) => serde_json::to_vec(&(query, payload))?,
            (None, None) => serde_json::to_vec(payload)?,
        };
        let payload_tag = crypto::digest(
            &store.1,
            if chat_platform == Some("typesafe") {
                b"typesafe/systemone/payload/v1"
            } else if matches!(tariff, Tariff::AlphaSearch { .. }) {
                b"alpha-search/http/payload/v1"
            } else if tariff == Tariff::GeminiNative {
                if gemini_stream {
                    b"gemini/stream/payload/v1"
                } else if generate {
                    b"gemini/generate/payload/v1"
                } else {
                    b"gemini/count/payload/v1"
                }
            } else if tariff == Tariff::Embeddings {
                b"embeddings/http/payload/v1"
            } else if provider_messages || tariff == Tariff::Messages {
                b"messages/body/v1"
            } else if chat_upstream.is_some() {
                b"chat/http/body/v1"
            } else if responses_http.is_some() {
                b"responses/http/body/v1"
            } else {
                b"responses/body/v1"
            },
            &payload_bytes,
        );
        (payload_tag, auth.now.timestamp_micros(), None, None)
    };
    let (rate, dynamic_rule) = if let Some(price) = saved_price {
        price
    } else {
        // The dispatch target already includes account mapping. Never map it again.
        let billing_target = [Some(target), channel_model, Some(model)]
            .into_iter()
            .flatten()
            .map(str::trim)
            .find(|s| !s.is_empty())
            .unwrap_or_default();
        let (current_rate, rule) = if let Some(plan) = frozen_price {
            (plan.rate_e8, plan.eligible.select(billing_target).cloned())
        } else {
            groups::message_rate_for_model(
                db,
                owner,
                group,
                auth.now.with_timezone(&auth.zone),
                billing_target,
            )
            .await
            .map_err(|_| Error::storage())?
        };
        let rule = rule.as_ref().map(serde_json::to_string).transpose()?;
        (
            current_rate,
            rule.filter(|_| {
                !messages_simple
                    && !embeddings_simple
                    && !search_simple
                    && !grok_search_simple
                    && !chat_simple
                    && !responses_simple
                    && !ws_simple
            }),
        )
    };
    let exists:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM message_calls WHERE key_id=? AND (request_tag=? OR (? AND explicit_id=0 AND payload_tag=? AND state<>'settled')))").bind(key).bind(&tag).bind(token.is_none()).bind(&payload_tag).fetch_one(&mut *db).await?;
    if exists
        || super::billing_keys::recorded(
            db,
            key,
            &super::billing_keys::generated_tag(store, &id, tariff.version()),
        )
        .await?
    {
        return Err(conflict());
    }
    let priority_at_standard = free_openai_fast && tier == Some(ServiceTier::Priority);
    let previous_price = previous.filter(|_| !moved_group);
    let group_rules = previous_price.map_or(group_rules, |p| p.group_rules.as_slice());
    let group_long_context = previous_price.map_or(group_long_context, |p| p.group_long_context);
    let platform = if antigravity_messages {
        "antigravity"
    } else if let MeterMode::Fingerprint { platform, .. } = mode {
        platform
    } else {
        chat_platform.unwrap_or(if tariff == Tariff::Messages {
            "anthropic"
        } else {
            "openai"
        })
    };
    let native_model = match mode {
        MeterMode::Fingerprint { upstream, .. } => upstream,
        _ => None,
    };
    let channel_price = |model| channel.as_ref().and_then(|ch| ch.price(platform, model));
    // System One always sends jev-latest. Its channel mapping only selects the
    // customer's price, independently of the account's transport tariff.
    let systemone = platform == "typesafe";
    let preferred = if systemone {
        use crate::model_channels::BillingSource;
        match channel.as_ref().map(|c| c.source) {
            Some(BillingSource::ChannelMapped) => channel_model.unwrap_or(model),
            Some(BillingSource::Requested) => model,
            _ => target,
        }
    } else {
        quote_model.or(billing_model).unwrap_or(target)
    };
    let billed = if (systemone || tariff == Tariff::Messages)
        && preferred != target
        && group::matched(group_rules, preferred).is_none()
        && channel_price(preferred).is_none()
        && price_catalog
            .lookup(&preferred.trim().to_lowercase())
            .is_none()
    {
        target
    } else {
        preferred
    };
    let profile_catalog_name =
        profile_meter.filter(|_| price_catalog.lookup(&target.to_ascii_lowercase()).is_none());
    let long_context = group_long_context && account_long_context;
    let quote_tariff = if crate::accounts::is_cn_or_opencode(platform)
        && matches!(mode, MeterMode::Upstream { .. })
    {
        Tariff::responses_price_id(billed)
            .and_then(Tariff::responses)
            .map(|t| {
                t.with_long_context(long_context)
                    .at_request_time(pricing_at, tier)
            })
            .unwrap_or(Tariff::ProviderText)
    } else {
        tariff
    };
    let vision_input = image_input
        && (antigravity_messages
            || platform == "openai" && matches!(tariff, Tariff::Responses { .. }));
    let model_price = group::TextModel {
        image_rates: platform == "grok" || vision_input || tariff == Tariff::Embeddings,
        declared: native_model.is_some() || profile_meter.is_some() && billed == target,
        anthropic_ttl: chat_upstream.or(responses_upstream) == Some("/v1/messages"),
        name: if billed == target {
            profile_catalog_name.unwrap_or(billed)
        } else {
            billed
        },
        tariff: quote_tariff,
        catalog: &price_catalog,
        long_context,
    };
    let gemini_image = if let Some(forwarded) = gemini_generation_model {
        use crate::image_request::gemini::image_model;
        let size = payload
            .get("generationConfig")
            .and_then(|config| config.pointer("/imageConfig/imageSize"))
            .and_then(Value::as_str);
        Some(super::images::GeminiImagePrice::resolve(
            model_price,
            &serde_json::from_str(auth.row.group_config.as_deref().unwrap_or("{}"))?,
            group::matched(group_rules, billed),
            channel_price(billed),
            size,
            image_model(target)
                || (gemini_endpoint != Some("/v1internal:streamGenerateContent")
                    && image_model(forwarded)),
            effective_effort,
        )?)
    } else {
        None
    };
    let price = QuoteContext {
        regional_vertex,
        group_rules,
        channel: channel.as_deref(),
        platform,
        tier,
        effort: effective_effort,
        pricing_at,
        group_long_context,
    };
    let search = native_search || matches!(tariff, Tariff::AlphaSearch { .. });
    let (quote, configured_price) = if native_search {
        (price.resolve(model_price)?.0, true)
    } else if search {
        (
            Quote::alpha_search(
                auth.row.group_config.as_deref(),
                previous_price.map(|p| &p.quote),
            )?,
            true,
        )
    } else if missing_price {
        (Quote::unmetered_tokens()?, false)
    } else if web_search {
        let rule = group::matched(group_rules, billed).or_else(|| channel_price(billed));
        if rule
            .is_some_and(|r| matches!(r.billing_mode.as_str(), "per_request" | "image" | "video"))
        {
            price.resolve(model_price)?
        } else {
            (Quote::unmetered_tokens()?, rule.is_some())
        }
    } else {
        price.resolve_for(billed, model_price)?
    };
    let tier_pricing = (platform == "openai"
        && !search
        && !web_search
        && !missing_price
        && matches!(tariff, Tariff::Responses { .. }))
    .then(|| {
        Box::new(ResponsePricing {
            regional_vertex,
            anthropic_ttl: model_price.anthropic_ttl,
            baseline: billed.to_owned(),
            configured: configured_price,
            account_long_context,
            pricing_at,
            effort: effective_effort.map(str::to_owned),
        })
    });
    let response_pricing = (!search
        && allow_response_price
        && channel
            .as_ref()
            .is_some_and(|c| c.source == crate::model_channels::BillingSource::ResponseModel))
    .then(|| {
        Box::new(ResponsePricing {
            regional_vertex,
            anthropic_ttl: model_price.anthropic_ttl,
            baseline: billed.to_owned(),
            configured: configured_price,
            account_long_context,
            pricing_at,
            effort: effective_effort.map(str::to_owned),
        })
    });
    let account_source = channel.as_ref().map(|c| {
        if c.use_customer_cost {
            "customer"
        } else {
            "catalog"
        }
    });
    let (input_limit, output_limit) = match tariff {
        Tariff::GrokSearch { .. } | Tariff::AlphaSearch { .. } => (0, 0),
        Tariff::ProviderText | Tariff::GeminiNative | Tariff::Embeddings => {
            (u64::from(u32::MAX), u64::from(u32::MAX))
        }
        Tariff::Messages if web_search => (0, 0),
        Tariff::Messages => {
            let limits = WireModel::parse(stored_model)
                .ok_or_else(unsupported)?
                .limits();
            (limits.input, limits.output)
        }
        _ => {
            let limits = Tariff::responses(target)
                .and_then(Tariff::limits)
                .ok_or_else(unsupported)?;
            (limits.input, limits.output)
        }
    };
    use super::grok_composer as composer;
    let probes = if platform == "grok"
        && chat_upstream == Some("/v1/chat/completions")
        && composer::model(target)
    {
        composer::image_count(payload) as u64
    } else {
        0
    };
    let probe_output = probes
        .checked_mul(composer::MAX_OUTPUT)
        .ok_or_else(unsupported)?;
    let output_limit = output_limit
        .checked_add(probe_output)
        .ok_or_else(unsupported)?;
    let input_limit = input_limit
        .checked_add(probes.checked_mul(256_000).ok_or_else(unsupported)?)
        .ok_or_else(unsupported)?;
    let account_tariff = if matches!(
        tariff,
        Tariff::GrokSearch { .. }
            | Tariff::Messages
            | Tariff::GeminiNative
            | Tariff::ProviderText
            | Tariff::Embeddings
            | Tariff::AlphaSearch { .. }
    ) {
        tariff
    } else {
        Tariff::responses(target)
            .ok_or_else(unsupported)?
            .with_long_context(true)
            .at_request_time(pricing_at, tier)
    };
    let account_catalog_quote = if !search && account_source == Some("catalog") {
        let outbound = if web_search
            || matches!(account_tariff, Tariff::Embeddings | Tariff::ProviderText)
                && price_catalog
                    .lookup(&target.trim().to_lowercase())
                    .is_none()
        {
            Quote::unmetered_tokens()?
        } else {
            group::TextModel {
                name: native_model
                    .filter(|name| price_catalog.lookup(name).is_some())
                    .or(profile_catalog_name)
                    .unwrap_or(target),
                tariff: account_tariff,
                long_context: true,
                ..model_price
            }
            .catalog_quote(tier, pricing_at, effective_effort)?
            .regional_catalog(regional_vertex)
        };
        if outbound
            .reserve(input_limit, output_limit, 100_000_000, false)?
            .units()
            >= 10i128.pow(18)
        {
            return Err(unsupported());
        }
        Some(serde_json::to_string(&outbound)?)
    } else {
        None
    };
    let hosted_image = if matches!(
        mode,
        MeterMode::Upstream { .. } | MeterMode::ResponsesWs { .. }
    ) && platform == "openai"
        && chat_upstream.is_none()
        && responses_upstream.is_none()
        && !provider_messages
        && compact.is_none()
        && !native_compaction_v2
    {
        super::responses_ws::image_intent::hosted(payload)
    } else {
        None
    };
    let stats_quote = channel
        .as_ref()
        .and_then(|c| c.account_price(account, group, native_model.unwrap_or(target)))
        .map(|rule| {
            super::tariff::account_stats::StatsQuote::resolve(
                rule,
                tariff,
                model_price.anthropic_ttl,
                profile_meter.or(native_model).unwrap_or(target),
                if tariff == Tariff::Messages {
                    output_limit
                } else {
                    max
                },
                effective_effort,
                antigravity_messages && image_input || hosted_image.is_some(),
            )
        })
        .transpose()?;
    let stored_stats = stats_quote
        .as_ref()
        .map(serde_json::to_string)
        .transpose()?;
    let responses_image = if let Some(tool) = hosted_image {
        fn field(v: Option<&Value>) -> Option<&str> {
            v.and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
        }
        let image_model = field(tool.get("model")).unwrap_or_else(|| {
            if model.to_ascii_lowercase().contains("image") {
                model
            } else {
                "gpt-image-2"
            }
        });
        let image_model = match channel.as_ref().map(|c| c.source) {
            Some(crate::model_channels::BillingSource::Requested) => model,
            Some(crate::model_channels::BillingSource::ChannelMapped) => {
                channel_model.filter(|m| *m != model).unwrap_or(image_model)
            }
            _ => image_model,
        };
        let size = super::responses_ws::image_intent::hosted_size(payload, tool);
        let image_target = group::TextModel {
            name: image_model,
            tariff: Tariff::Images,
            declared: true,
            image_rates: true,
            ..model_price
        };
        let customer = super::images::Schedule::resolve(
            image_target,
            pricing_at,
            &serde_json::from_str(auth.row.group_config.as_deref().unwrap_or("{}"))?,
            group::matched(group_rules, image_model),
            channel_price(image_model),
            super::images::ImagePricing::Responses {
                tier: tier.filter(|_| !priority_at_standard),
                effort: effective_effort,
            },
        )?;
        let catalog_stats = if account_source == Some("catalog")
            && price_catalog.lookup_at(target, Some(pricing_at)).is_some()
        {
            Some(
                group::TextModel {
                    name: target,
                    long_context: true,
                    ..image_target
                }
                .catalog_quote(tier, pricing_at, effective_effort)?,
            )
        } else {
            None
        };
        let quote = super::images::Quote {
            customer,
            account: None,
            custom_stats: stats_quote,
            catalog_stats,
        };
        Some(Box::new(super::images::ResponsesImagePrice {
            model: image_model.into(),
            size: size.into(),
            quote,
        }))
    } else {
        None
    };
    let stored_quote = serde_json::to_string(&quote)?;
    if account_source == Some("customer")
        && quote
            .reserve(input_limit, output_limit, 100_000_000, false)?
            .units()
            >= 10i128.pow(18)
    {
        return Err(unsupported());
    }
    // Verify the largest terminal meter as well as the request reservation before dispatch.
    let maximum = quote.reserve(input_limit, output_limit, rate, priority_at_standard)?;
    if subscription.is_some()
        && (maximum.units() >= 10i128.pow(18)
            || quote
                .reserve(input_limit, output_limit, 100_000_000, false)?
                .units()
                >= 10i128.pow(18))
    {
        return Err(unsupported());
    }
    let search_price = if platform == "grok" {
        match previous_price.and_then(|claim| claim.search_price.clone()) {
            Some(price) => Some(price),
            None => Some(super::grok_search::price(auth.row.group_config.as_deref())?),
        }
    } else {
        None
    };
    // As with tokens this is an estimate. Debit the actual number of completed searches.
    let declared_search = if provider_messages {
        responses_upstream.is_none() && super::grok_search::messages_declared(payload)
    } else {
        super::grok_search::declared(payload)
    };
    let search_reserve = if search_price.is_some() && (native_search || declared_search) {
        group::amount(
            super::grok_search::surcharge(search_price.as_deref(), 1)?
                * bigdecimal::BigDecimal::new(rate.into(), 8),
        )?
    } else {
        Amount::default()
    };
    let estimate = quote.estimate(
        estimated_input
            .checked_add(probe_output)
            .ok_or_else(unsupported)?,
        max.checked_add(probe_output).ok_or_else(unsupported)?,
        rate,
        priority_at_standard,
        image_input,
    )?;
    let estimate = if let Some(q) = gemini_image
        .as_ref()
        .and_then(|p| p.quote(p.count(0), estimated_input as i64))
    {
        estimate.max(
            q.cost(super::TextTokens::default(), rate, priority_at_standard)?
                .1,
        )
    } else {
        estimate
    };
    let estimate = if let Some(image) = &responses_image {
        estimate.max(image.estimate(rate, estimated_input, max)?)
    } else {
        estimate
    };
    let estimate =
        Amount::from_units(estimate.units() + search_reserve.units()).ok_or_else(unsupported)?;
    let (slots, account_rate): (i64, i64) = sqlx::query_as(
        "SELECT concurrency,rate_units FROM upstream_account_data WHERE account_id=?",
    )
    .bind(account)
    .fetch_one(&mut *db)
    .await?;
    check_capacity(
        db,
        owner,
        account,
        slots,
        (!simple && subscription.is_none()).then_some(estimate),
    )
    .await?;
    let meter_total = usage::limit(auth.policy.quota.as_ref())? > 0;
    let windows = [
        &auth.policy.rate_limit_5h,
        &auth.policy.rate_limit_1d,
        &auth.policy.rate_limit_7d,
    ]
    .into_iter()
    .map(|v| usage::limit(v.as_ref()))
    .collect::<Result<Vec<_>>>()?
    .into_iter()
    .any(|v| v > 0);
    let streaming = tariff == Tariff::Messages
        && (native_model.is_some() || payload.get("stream").and_then(Value::as_bool) == Some(true));
    let (group_quote, haiku_quote, catalog_quote) = match (tariff, configured_price) {
        (Tariff::Messages, _) => (None, Some(&stored_quote), None),
        (_, true) => (Some(&stored_quote), None, None),
        (_, false) => (None, None, Some(&stored_quote)),
    };
    sqlx::query(
        "INSERT INTO message_calls(
             ip_address,id, user_id, key_id, account_id, group_id, subscription_id, request_tag, payload_tag, explicit_id, model, vertex_upstream_model, bedrock_upstream_model,
             rate_e8, account_rate_e4, meter_total, meter_windows, timezone, estimate, created_us,
             state, requested_model, tariff, price_version, billing_model, responses_service_tier,
             priority_at_standard, meter_account, haiku_cache_version, anthropic_stream,
             responses_http_stream, native_compaction_v2, compact_suffix, compact_inbound, grok_compact,
             group_text_quote, requested_reasoning_effort, reasoning_effort, channel_id,
             account_stats_source, account_catalog_version, account_stats_quote, channel_mapped_model,
             haiku_text_quote, haiku_account_catalog_quote, responses_catalog_quote, responses_account_catalog_quote, dynamic_rule, chat_upstream, chat_platform, responses_upstream, provider_messages, grok_search_price_per_1k,grok_search_endpoint,gemini_upstream,gemini_simple,gemini_action,gemini_image_quote,gemini_stream,antigravity_messages,messages_simple,embeddings_simple,alpha_search_simple,grok_search_simple,chat_simple,responses_simple,ws_simple,search_quota_platform,responses_image_quote,responses_ws_bridge,ws_compaction
         ) VALUES (
             ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'sending', ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?,
             ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?
         )",
    )
    .bind(auth.client_ip.map(|ip| ip.to_string()))
    .bind(&id)
    .bind(owner)
    .bind(key)
    .bind(account)
    .bind(group)
    .bind(subscription)
    .bind(tag)
    .bind(payload_tag)
    .bind(token.is_some())
    .bind(stored_model)
    .bind(vertex_upstream_model)
    .bind(bedrock.then_some(target))
    .bind(rate)
    .bind(account_rate)
    .bind(meter_total && !simple)
    .bind(previous_windows.unwrap_or(windows && (!simple || store.8.simple_mode_key_rate_limit_enabled)))
    .bind(zone.name())
    .bind(estimate.text())
    .bind(created_us)
    .bind(model)
    .bind(tariff.receipt_kind())
    .bind(tariff.version())
    .bind(billing_model.filter(|_| tariff != Tariff::Messages))
    .bind(tier)
    .bind(priority_at_standard)
    .bind(meter_account && !simple)
    .bind(tariff==Tariff::Messages)
    .bind(streaming)
    .bind(upstream_stream)
    .bind(native_compaction_v2)
    .bind(upstream_compact.map(|c|c.suffix.as_str()))
    .bind(upstream_compact.is_some_and(|c|c.explicit))
    .bind(grok_compact)
    .bind(group_quote)
    .bind(requested_effort.or(effective_effort))
    .bind(effective_effort.filter(|level| !(generate && *level == "minimal")))
    .bind(channel.as_ref().map(|c|&c.id))
    .bind(account_source)
    .bind(account_tariff.version().filter(|_|account_source==Some("catalog")))
    .bind(stored_stats)
    .bind(channel_model)
    .bind(haiku_quote)
    .bind(account_catalog_quote.as_deref().filter(|_|tariff==Tariff::Messages))
    .bind(catalog_quote)
    .bind(account_catalog_quote.as_deref().filter(|_|tariff!=Tariff::Messages))
    .bind(dynamic_rule)
    .bind(chat_upstream)
    .bind(chat_platform)
    .bind(responses_upstream)
    .bind(provider_messages)
    .bind(&search_price).bind(grok_search_endpoint).bind(gemini_endpoint).bind(gemini_simple).bind(generate.then_some("generateContent")).bind(gemini_image.as_ref().map(serde_json::to_string).transpose()?).bind(gemini_stream).bind(antigravity_messages).bind(messages_simple).bind(embeddings_simple).bind(search_simple).bind(grok_search_simple).bind(chat_simple).bind(responses_simple).bind(ws_simple).bind(search_quota_platform).bind(responses_image.as_ref().map(serde_json::to_string).transpose()?).bind(ws_bridge).bind(ws_compaction)
    .execute(db)
    .await?;
    Ok(Claim {
        responses_image,
        gemini_image,
        platform,
        search_price,
        search_reserve,
        billing_group: group.map(str::to_owned),
        subscription_id: subscription.map(str::to_owned),
        response_pricing,
        tier_pricing,
        missing_price,
        price_catalog,
        account_catalog_quote,
        channel_model: channel_model.map(str::to_owned),
        channel,
        group_rules: group_rules.to_vec(),
        group_long_context,
        quote,
        priority_at_standard,
        tier,
        tariff,
        id,
        rate,
        max,
        estimated_input,
        image_input,
    })
}
pub(super) async fn check_capacity(
    db: &mut SqliteConnection,
    owner: &str,
    account: &str,
    slots: i64,
    wallet_estimate: Option<Amount>,
) -> Result<()> {
    let (cap, user_count, account_count, has_wallet): (i64, i64, i64, bool) = sqlx::query_as(
        "SELECT concurrency,
        (SELECT count(*) FROM native_dispatch_occupancy WHERE user_id=?1) +
        (SELECT count(DISTINCT slot) FROM live_concurrency_slots WHERE user_id=?1 AND until_ms>CAST(round(unixepoch('subsec')*1000) AS INTEGER)),
        (SELECT count(*) FROM native_dispatch_occupancy WHERE account_id=?2) +
        coalesce((SELECT occupied FROM live_bound_account_load WHERE account_id=?2),0),
        EXISTS(SELECT 1 FROM pending_wallet_estimates WHERE user_id=?1) FROM users WHERE id=?1",
    )
    .bind(owner)
    .bind(account)
    .fetch_one(&mut *db)
    .await?;
    if cap > 0 && user_count >= cap || slots > 0 && account_count >= slots {
        return Err(Error::new(
            429,
            "rate_limit_exceeded",
            "Concurrency limit reached",
        ));
    }
    if let Some(estimate) = wallet_estimate
        && has_wallet
        && !within_balance(db, owner, estimate).await?
    {
        return Err(Error::new(
            403,
            "billing_error",
            "Insufficient balance for concurrent requests",
        ));
    }
    Ok(())
}
async fn within_balance(db: &mut SqliteConnection, owner: &str, estimate: Amount) -> Result<bool> {
    use futures_util::TryStreamExt;
    let wallet = usage::wallet(db, owner).await?;
    let [mut available, bonus, ..] = wallet.amounts().ok_or_else(Error::storage)?;
    available.add(bonus).ok_or_else(Error::storage)?;
    let mut required = estimate;
    let mut rows = sqlx::query_scalar::<_, String>(
        "SELECT estimate FROM pending_wallet_estimates WHERE user_id=?1",
    )
    .bind(owner)
    .fetch(db);
    while let Some(value) = rows.try_next().await? {
        required
            .add(Amount::parse(&value).ok_or_else(Error::storage)?)
            .ok_or_else(Error::storage)?;
    }
    Ok(required <= available)
}
pub(super) async fn reserve_retry(g: &Gateway, claim: &mut Claim, max: u64) -> Result<bool> {
    if max == claim.max {
        return Ok(true);
    }
    let estimate = claim.quote.estimate(
        claim.estimated_input,
        max,
        claim.rate,
        claim.priority_at_standard,
        claim.image_input,
    )?;
    let estimate = if let Some(image) = &claim.responses_image {
        estimate.max(image.estimate(claim.rate, claim.estimated_input, max)?)
    } else {
        estimate
    };
    let estimate = Amount::from_units(estimate.units() + claim.search_reserve.units())
        .ok_or_else(unsupported)?;
    let mut tx = g.store.0.begin_with("BEGIN IMMEDIATE").await?;
    let (owner,reserves_wallet):(String,bool) = sqlx::query_as(
        "UPDATE message_calls SET estimate=? WHERE id=? AND state='sending' RETURNING user_id,subscription_id IS NULL AND messages_simple=0 AND gemini_simple=0 AND media_simple=0 AND embeddings_simple=0 AND alpha_search_simple=0 AND chat_simple=0 AND responses_simple=0 AND ws_simple=0 AND voice_simple=0 AND grok_search_simple=0",
    )
    .bind(estimate.text())
    .bind(&claim.id)
    .fetch_one(&mut *tx)
    .await?;
    if reserves_wallet && !within_balance(&mut tx, &owner, Amount::default()).await? {
        tx.rollback().await?;
        return Ok(false);
    }
    tx.commit().await?;
    claim.max = max;
    Ok(true)
}

// The normal Go forwarder decodes a struct of signed counters before it commits
// HTTP success. The passthrough forwarder only checks JSON syntax at this point.
fn typed_usage_response(value: &Value) -> bool {
    if value.is_null() {
        return true;
    }
    let Some(fields) = value.as_object() else {
        return false;
    };
    fields
        .iter()
        .filter(|(key, _)| key.eq_ignore_ascii_case("usage"))
        .all(|(_, usage)| {
            usage.is_null()
                || usage.as_object().is_some_and(|fields| {
                    fields.iter().all(|(name, value)| {
                        value.is_null()
                            || value.as_i64().is_some()
                            || ![
                                "input_tokens",
                                "output_tokens",
                                "cache_creation_input_tokens",
                                "cache_read_input_tokens",
                                "CacheCreation5mTokens",
                                "CacheCreation1hTokens",
                                "image_output_tokens",
                            ]
                            .iter()
                            .any(|key| name.eq_ignore_ascii_case(key))
                    })
                })
        })
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn forward(
    g: &Gateway,
    plan: &Plan,
    mut outbound: HeaderMap,
    mut payload: Map<String, Value>,
    claim: &mut Claim,
    head: &mut Option<tokio::sync::oneshot::Sender<Response>>,
    original_request: &super::count::Original,
    queue_lease: Option<&crate::load::message_queue::Lease>,
) -> Result<(Response, Option<u16>)> {
    let Plan {
        route, forwarded, ..
    } = plan;
    if !route.passthrough && !route.is_bedrock() {
        filter_signed_history(&mut payload, claim.wire_meter(route)?.model);
    }
    if route.antigravity_model.is_none() && !route.is_bedrock() {
        super::count::strip_empty_text_blocks(&mut payload);
    }
    let streaming = payload.get("stream").and_then(Value::as_bool) == Some(true);
    let original = if route.is_vertex() || route.is_bedrock() {
        payload.remove("model")
    } else {
        payload.insert("model".into(), Value::String(route.model.clone()))
    };
    if route.is_bedrock() {
        payload.remove("stream");
        payload.remove("output_config");
    }
    if route.is_vertex() {
        payload.insert(
            "anthropic_version".into(),
            Value::String("vertex-2023-10-16".into()),
        );
    }
    let requested = plan
        .channel_model
        .as_deref()
        .or(forwarded.as_deref())
        .or_else(|| original.as_ref().and_then(Value::as_str));
    let adapter_reply_model = plan
        .channel_model
        .as_deref()
        .or_else(|| original.as_ref().and_then(Value::as_str))
        .unwrap_or(&route.model);
    let started = std::time::Instant::now();
    let timing = g.store.8.stream_timing;
    let activity = || {
        g.store
            .2
            .ollama_activity
            .record(&route.account_id, &route.ollama_usage_group)
    };
    let sender = head.as_mut().ok_or_else(Error::storage)?;
    let transport = tokio::select! {
        biased;
        _ = sender.closed() => Err(Error::new(499,"api_error","Client disconnected")),
        transport = async {
            let client = g.dispatch.anthropic_client(route).await?;
            let url = route.messages_destination(&g.store, streaming, &mut outbound).await.map_err(|_| upstream())?;
            Ok((client, url))
        } => transport,
    };
    let (client, url) = match transport {
        Ok(client) => client,
        Err(error) => {
            claim.discard_rejected(&g.store).await?;
            return Err(error);
        }
    };
    if sender.is_closed() {
        claim.discard_rejected(&g.store).await?;
        return Err(Error::new(499, "api_error", "Client disconnected"));
    }
    let receipt_id = claim.id.clone();
    let send = async |bytes: Vec<u8>, head: Option<&tokio::sync::oneshot::Sender<Response>>| {
        let headers = if route.is_bedrock() {
            match route.sign_bedrock(&url, &bytes) {
                Ok(headers) => headers,
                Err(_) => {
                    Claim::release_reservation(&g.store, &receipt_id).await?;
                    return Err(upstream());
                }
            }
        } else {
            route
                .oauth_messages
                .as_ref()
                .map_or(&outbound, |o| &o.headers)
                .clone()
        };
        let mut request = client.post(url.clone()).headers(headers).body(bytes);
        let upstream_stream = streaming || route.oauth_messages.is_some();
        if !upstream_stream {
            request = request.timeout(std::time::Duration::from_secs(30));
        }
        let request = request.build().map_err(|_| upstream())?;
        let exchange = client.execute(request);
        let result = if upstream_stream && timing.response_header_timeout != 0 {
            tokio::time::timeout(
                std::time::Duration::from_secs(timing.response_header_timeout),
                exchange,
            )
            .await
            .ok()
            .and_then(|r| r.ok())
        } else {
            exchange.await.ok()
        };
        result.ok_or_else(|| {
            if head.is_some_and(|sender| !sender.is_closed()) {
                activity();
            }
            upstream()
        })
    };
    let (mut resp, mut buffered, paid) = if let Some(oauth) = &route.oauth_messages {
        let wire =
            match antigravity::request(oauth, &payload, super::count::REQUEST_LIMIT, claim.max) {
                Ok(wire) => wire,
                Err(error) => {
                    claim.discard_rejected(&g.store).await?;
                    return Err(error);
                }
            };
        antigravity::dispatch(
            g,
            route,
            claim,
            original_request,
            wire,
            head.as_ref(),
            |bytes| send(bytes, head.as_ref()),
        )
        .await?
    } else {
        (
            send(serde_json::to_vec(&payload)?, head.as_ref()).await?,
            None,
            false,
        )
    };
    let mut last_rejection = None;
    let mut retry_delays = [300, 600, 1200, 2400].into_iter();
    loop {
        let code = resp.status().as_u16();
        if route.is_bedrock() && matches!(code, 500 | 502 | 503 | 504) && buffered.is_none() {
            buffered = Some(
                super::error_events::Provider::read_body(
                    &mut resp,
                    512 * 1024,
                    std::time::Duration::from_secs(30),
                )
                .await,
            );
            if let Some((bytes, true)) = &buffered
                && let Some(message) = bedrock::content_filter(bytes)
            {
                claim.discard_rejected(&g.store).await?;
                let public = if route.can_return_error_body(message.as_bytes()) {
                    &message
                } else {
                    "Blocked by content filtering policy"
                };
                return Err(
                    Error::new(400, "invalid_request_error", public).with_upstream_status(code)
                );
            }
        }
        let Some(delay_ms) = retry_delays.next() else {
            break;
        };
        let delay = std::time::Duration::from_millis(delay_ms);
        if route.antigravity_model.is_some()
            || code <= 400
            || route.handles_error(code)
            || started.elapsed() + delay >= std::time::Duration::from_secs(10)
        {
            break;
        }
        if let Some(sender) = head.as_mut() {
            tokio::select! {
                biased;
                _ = sender.closed() => break,
                _ = tokio::time::sleep(delay) => {}
            }
        } else {
            break;
        }
        if started.elapsed() >= std::time::Duration::from_secs(10) {
            break;
        }
        last_rejection = Some(code);
        buffered = None;
        resp = send(serde_json::to_vec(&payload)?, head.as_ref()).await?;
    }
    for tool_retry in [false, true] {
        if route.is_bedrock() || route.passthrough || resp.status().as_u16() != 400 {
            break;
        }
        let (bytes, complete) = super::error_events::Provider::read_body(
            &mut resp,
            512 * 1024,
            std::time::Duration::from_secs(30),
        )
        .await;
        if complete
            && (if tool_retry {
                super::count::rectify::tool_signature(&g.store, &bytes).await
            } else {
                super::count::rectify::applies(&g.store, &route.model, &bytes).await
            })
            && started.elapsed() < std::time::Duration::from_secs(10)
        {
            let mut retry = payload.clone();
            super::count::rectify::filter_history(&mut retry, tool_retry);
            last_rejection = Some(400);
            resp = send(serde_json::to_vec(&retry)?, head.as_ref()).await?;
        } else if !tool_retry
            && complete
            && let Some(max) =
                super::count::rectify::budget(&g.store, &bytes, &mut payload, claim.max).await
            && started.elapsed() < std::time::Duration::from_secs(10)
            && reserve_retry(g, claim, max).await?
            && started.elapsed() < std::time::Duration::from_secs(10)
        {
            last_rejection = Some(400);
            resp = send(serde_json::to_vec(&payload)?, head.as_ref()).await?;
            break;
        } else {
            buffered = Some((bytes, complete));
            break;
        }
    }
    if route.is_bedrock()
        && let Some(id) = resp.headers().get("x-amzn-requestid").cloned()
    {
        resp.headers_mut().entry("x-request-id").or_insert(id);
    }
    let status = resp.status();
    if !status.is_success() {
        activity();
        let error = super::error_events::Provider::observe(
            &g.store,
            route,
            &mut resp,
            status.as_u16(),
            buffered,
        )
        .await?;
        if route.oauth_messages.is_some() && !paid && status.is_server_error() {
            // The free provider request returned an explicit rejection before client output.
            // Keep the reservation for the next account. Paid transport failures stay pending.
            return Err(error.retryable_rejection());
        }
        if !error.retry_before_output()
            && (route.antigravity_model.is_some()
                || matches!(status.as_u16(), 400 | 401 | 403 | 404 | 413 | 422 | 429))
        {
            claim.discard_rejected(&g.store).await?;
        }
        return Err(error);
    }
    if let Some(lease) = queue_lease {
        lease.release();
    }
    let weekly = crate::accounts::weekly::headers(resp.headers());
    if crate::accounts::session_window::observe(
        &g.store,
        &route.account_id,
        &route.credential_tag,
        resp.headers(),
        g.zone,
    )
    .await
    .is_err()
    {
        eprintln!("Failed to persist account session window");
    }
    let upstream_id = route.upstream_request_id(resp.headers());
    let mut completed = None;
    let mut native_observation = None;
    let (body, mut res) = if route.oauth_messages.is_some() && streaming {
        let mut terminal = antigravity::stream(
            &mut resp,
            head,
            route,
            adapter_reply_model,
            claim.wire_meter(route)?,
            &g.store,
            started,
        )
        .await
        .map_err(|e| {
            if paid && e.retry_before_output() {
                upstream()
            } else {
                e
            }
        })?;
        let message = terminal.message.take();
        completed = Some(terminal);
        (Vec::new(), message)
    } else if route.oauth_messages.is_some() {
        let (message, observation) = antigravity::response(
            &mut resp,
            route,
            g.store.8.sse_limits.line(),
            g.store.8.response_read_limit(),
            timing.stream_data_interval_timeout,
            started,
        )
        .await
        .map_err(|e| {
            if paid && e.retry_before_output() {
                upstream()
            } else {
                e
            }
        })?;
        native_observation = Some(observation);
        (Vec::new(), message)
    } else if streaming {
        let mut headers = if route.is_bedrock() {
            bedrock::response_headers(resp.headers(), true)
        } else {
            crate::accounts::dispatch::passthrough::filtered_response_headers(
                resp.headers(),
                &g.store.8.response_headers,
            )
        };
        crate::accounts::dispatch::passthrough::remove_private_headers(&mut headers, |s| {
            route.echoes_transport_secret(s)
                || ((route.antigravity_model.is_some()
                    || route.direct_oauth.is_some()
                    || route.is_vertex()
                    || route.is_bedrock())
                    && route.echoes_secret(s))
        });
        let models = stream::Models {
            meter: claim.wire_meter(route)?,
            keepalive: keepalive::Keepalive::new(
                original_request
                    .headers
                    .get(header::USER_AGENT)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or(""),
                route.passthrough,
            ),
            requested,
            route,
            store: &g.store,
        };
        let mut terminal =
            match stream::read(&mut resp, headers, head, models, started, timing).await {
                Ok(terminal) => terminal,
                Err(error) => {
                    // A named provider rejection is non-billable even when usage preceded it.
                    // A transport failure without verifiable usage still requires reconciliation.
                    if !error.retry_before_output()
                        && matches!(error.upstream_status(), Some(403 | 529))
                        && claim.discard_rejected(&g.store).await.is_err()
                    {
                        eprintln!("Failed to release rejected Messages receipt");
                    }
                    return Err(error.after_retry(last_rejection));
                }
            };
        let message = terminal.message.take();
        completed = Some(terminal);
        (Vec::new(), message)
    } else {
        let body = super::count::response::read(&mut resp, g.store.8.response_read_limit()).await?;
        let res = match serde_json::from_slice::<Value>(&body) {
            Ok(mut value) if route.is_bedrock() => {
                bedrock::invocation_usage(&mut value);
                if !typed_usage_response(&value) {
                    return Err(upstream());
                }
                value
            }
            Ok(value) if route.passthrough || typed_usage_response(&value) => value,
            // A syntactically valid response that exceeds the local JSON tree
            // decoder's depth limit is ambiguous and must go to reconciliation.
            Err(_) if serde_json::from_slice::<&serde_json::value::RawValue>(&body).is_ok() => {
                return Err(upstream());
            }
            _ => {
                return Err(super::error_events::Provider::observe(
                    &g.store,
                    route,
                    &mut resp,
                    502,
                    Some((body, true)),
                )
                .await?);
            }
        };
        (body, res)
    };
    if let Err(error) = settle_observed(
        &g.store,
        claim,
        &res,
        route,
        started,
        upstream_id,
        completed.as_ref(),
        native_observation.as_ref(),
    )
    .await
    {
        return Err(match completed {
            Some(terminal) => terminal
                .settlement_failed()
                .await
                .after_retry(last_rejection),
            None => error,
        });
    }
    let now =
        chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    if let Some(sample) = weekly
        && crate::accounts::weekly::observe(&g.store.0, &route.account_id, now, sample)
            .await
            .is_err()
    {
        eprintln!("Failed to persist weekly account observation");
    }
    // Capture the provider's actual model before restoring the client-facing alias.
    if let Some(terminal) = completed {
        terminal
            .finish()
            .await
            .map_err(|e| e.after_retry(last_rejection))?;
        let mut reply = Response::default();
        *reply.status_mut() = status;
        return Ok((reply, last_rejection));
    }
    if (route.direct_oauth.is_some() || route.is_vertex() || route.is_bedrock())
        && !route.can_return_error_body(&body)
    {
        return Err(upstream());
    }
    let ttl_rewritten = route
        .direct_oauth
        .as_ref()
        .and_then(|o| o.usage_ttl)
        .is_some_and(|ttl| {
            res.get_mut("usage")
                .is_some_and(|usage| ttl.rewrite(usage, true))
        });
    let rewritten = !route.is_bedrock()
        && restore_response(&mut res, requested, &route.model, route.passthrough);
    use crate::accounts::dispatch::passthrough::{filtered_response_headers, response_headers};
    let mut headers = if route.is_bedrock() {
        bedrock::response_headers(resp.headers(), false)
    } else if route.oauth_messages.is_some() {
        HeaderMap::new()
    } else if route.passthrough {
        response_headers(resp.headers(), &g.store.8.response_headers)
    } else {
        let mut headers = filtered_response_headers(resp.headers(), &g.store.8.response_headers);
        headers
            .entry(header::CONTENT_TYPE)
            .or_insert(axum::http::HeaderValue::from_static("application/json"));
        headers
    };
    crate::accounts::dispatch::passthrough::remove_private_headers(&mut headers, |s| {
        route.echoes_transport_secret(s)
            || ((route.antigravity_model.is_some()
                || route.direct_oauth.is_some()
                || route.is_vertex()
                || route.is_bedrock())
                && route.echoes_secret(s))
    });
    if route.oauth_messages.is_some() {
        res["model"] = adapter_reply_model.into();
        headers.insert(
            header::CONTENT_TYPE,
            axum::http::HeaderValue::from_static("application/json"),
        );
    }
    let bytes =
        if route.is_bedrock() || rewritten || ttl_rewritten || route.oauth_messages.is_some() {
            for name in [
                "etag",
                "content-md5",
                "digest",
                "content-digest",
                "repr-digest",
            ] {
                headers.remove(name);
            }
            serde_json::to_vec(&res)?
        } else {
            body
        };
    let mut reply = Response::new(bytes.into());
    *reply.status_mut() = status;
    *reply.headers_mut() = headers;
    Ok((reply, last_rejection))
}

#[allow(clippy::too_many_arguments)]
async fn settle_observed(
    store: &crate::Store,
    claim: &Claim,
    res: &Value,
    route: &crate::accounts::dispatch::Route,
    started: std::time::Instant,
    upstream_id: Option<String>,
    stream: Option<&stream::Completed<'_>>,
    native_observation: Option<&antigravity::Observed>,
) -> Result<()> {
    let now =
        chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    let mut unary = super::response_model::Observation::default();
    let observed = if let Some(s) = stream {
        &s.observed
    } else if let Some(observed) = native_observation {
        &observed.model
    } else {
        unary.anthropic(res, |name| route.echoes_secret(name));
        &unary
    };
    let first_ms = stream
        .and_then(|s| s.first_ms)
        .or_else(|| native_observation.and_then(|o| o.first_ms));
    let meter = claim.wire_meter(route)?;
    let (input, output, mut cache) = if stream.is_some() {
        stream_counters(res, meter)?
    } else {
        counters(res, meter)?
    };
    let ttl_overridden = route
        .direct_oauth
        .as_ref()
        .and_then(|account| account.usage_ttl)
        .is_some_and(|ttl| ttl.classify(&mut cache));
    let mut tokens = cache.text_tokens(input, output);
    tokens.images.generated = res["usage"]["image_output_tokens"]
        .as_u64()
        .unwrap_or(0)
        .try_into()
        .map_err(|_| upstream())?;
    let adopted = claim.response_quote(observed, tokens, None);
    let (base, actual) = claim.receipt_cost(adopted.as_ref().unwrap_or(&claim.quote), tokens, 0)?;
    let snapshot = adopted.as_ref().map(serde_json::to_string).transpose()?;
    let duration = i64::try_from(started.elapsed().as_millis()).map_err(|_| Error::storage())?;
    let mut tx = store.0.begin().await?;
    let written = sqlx::query(
        "UPDATE message_calls SET state='metered',measured_us=?,input_tokens=?,output_tokens=?,antigravity_image_output=?,
         haiku_read=?,haiku_create=?,haiku_5m=?,haiku_1h=?,cache_ttl_overridden=?,base_cost=?,actual_cost=?,duration_ms=?,
         response_price_quote=?,metered_response_model=?,response_model=?,response_model_conflict=?,response_model_mismatch=?,upstream_request_id=?,first_token_ms=? WHERE id=? AND state='sending' AND haiku_cache_version=1"
    )
        .bind(now).bind(input as i64).bind(output as i64).bind(tokens.images.generated)
        .bind(cache.haiku_read).bind(cache.haiku_create).bind(cache.haiku_5m).bind(cache.haiku_1h).bind(ttl_overridden)
        .bind(base).bind(actual).bind(duration)
        .bind(snapshot).bind(res["model"].as_str().filter(|s| meter.verified_name(s)).map(|s| meter.native_name(s))).bind(observed.model()).bind(observed.conflict).bind(observed.mismatch(&route.model)).bind(upstream_id).bind(first_ms).bind(&claim.id)
        .execute(&mut *tx).await?;
    if written.rows_affected() != 1 {
        return Err(Error::storage());
    }
    if stream.is_none_or(|s| s.failure.is_none()) {
        route.record_success(&mut tx).await?;
    }
    tx.commit().await?;
    settlement::settle(store, &claim.id)
        .await
        .map_err(|_| Error::storage())
}

fn filter_signed_history(payload: &mut Map<String, Value>, model: WireModel) {
    let signed_by_default = model.signed_history_by_default();
    let enabled = signed_by_default
        || payload
            .get("thinking")
            .is_some_and(|v| matches!(v["type"].as_str(), Some("enabled" | "adaptive")));
    if let Some(messages) = payload.get_mut("messages").and_then(Value::as_array_mut) {
        for message in messages {
            let keep_signed = enabled && message["role"] == "assistant";
            if let Some(blocks) = message.get_mut("content").and_then(Value::as_array_mut) {
                blocks.retain(|b| match b["type"].as_str() {
                    Some("redacted_thinking")
                        if signed_by_default
                            && b["data"].as_str().is_some_and(|s| !s.is_empty()) =>
                    {
                        keep_signed
                    }
                    Some("thinking" | "redacted_thinking") => {
                        keep_signed && b["signature"].as_str().is_some_and(|s| !s.is_empty())
                    }
                    _ => true,
                });
            }
        }
    }
}

fn restore_response(
    res: &mut Value,
    requested: Option<&str>,
    mapped: &str,
    passthrough: bool,
) -> bool {
    let alias = requested.filter(|_| !passthrough && res["model"] == mapped);
    let mut changed = false;
    if let Some(alias) = alias
        && res["model"] != alias
    {
        res["model"] = alias.into();
        changed = true;
    }
    let usage = &mut res["usage"];
    if !passthrough
        && usage["cache_read_input_tokens"].as_u64().unwrap_or(0) == 0
        && let Some(cached) = usage["cached_tokens"].as_u64().filter(|n| *n > 0)
    {
        usage["cache_read_input_tokens"] = cached.into();
        changed = true;
    }
    changed
}
fn counters(v: &Value, meter: WireMeter) -> Result<(u64, u64, HaikuCache)> {
    if v["type"] != "message"
        || v["role"] != "assistant"
        || v["id"].as_str().is_none_or(str::is_empty)
        || (!meter.response_pricing && !v["model"].as_str().is_some_and(|s| meter.verified_name(s)))
        || !v["content"].is_array()
    {
        return Err(upstream());
    }
    usage_counters(v, meter, false)
}

// A message_start can contain only message.usage. The selected route already
// establishes the usage limits. A response-priced channel evaluates the model separately.
fn stream_counters(v: &Value, meter: WireMeter) -> Result<(u64, u64, HaikuCache)> {
    if !meter.response_pricing
        && v.get("model")
            .is_some_and(|m| !m.as_str().is_some_and(|s| meter.verified_name(s)))
        || v.get("role").is_some_and(|r| r != "assistant")
        || v.get("type").is_some_and(|t| t != "message")
    {
        return Err(upstream());
    }
    usage_counters(v, meter, true)
}

pub(super) fn validate_text_usage(
    usage: &Map<String, Value>,
    input_limit: u64,
    image_limit: Option<u64>,
) -> Result<()> {
    for (key, value) in usage {
        let supported = match key.as_str() {
            "input_tokens" | "output_tokens" => true,
            "output_tokens_details" => {
                value.is_null()
                    || value.as_object().is_some_and(|details| {
                        details
                            .iter()
                            .all(|(k, v)| k == "thinking_tokens" && v.is_i64())
                    })
            }
            "image_output_tokens" => {
                image_limit.is_some_and(|max| value.as_u64().is_some_and(|n| n <= max))
            }
            "cache_creation_input_tokens" | "cache_read_input_tokens" | "cached_tokens" => {
                value.as_u64().is_some_and(|n| n <= input_limit)
            }
            "service_tier" => value == "standard" || value.is_null(),
            "cache_creation" => {
                value.is_null()
                    || value.as_object().is_some_and(|obj| {
                        obj.iter().all(|(k, v)| match k.as_str() {
                            "ephemeral_1h_input_tokens" | "ephemeral_5m_input_tokens" => {
                                v.as_u64().is_some_and(|n| n <= input_limit)
                            }
                            _ => v.as_u64() == Some(0),
                        })
                    })
            }
            "server_tool_use" => {
                value.is_null()
                    || value
                        .as_object()
                        .is_some_and(|o| o.values().all(|n| n.as_u64() == Some(0)))
            }
            "inference_geo" => value == "global" || value.is_null(),
            _ => false,
        };
        if !supported {
            return Err(upstream());
        }
    }
    Ok(())
}

fn usage_counters(v: &Value, meter: WireMeter, sparse: bool) -> Result<(u64, u64, HaikuCache)> {
    let limits = meter.model.limits();
    let usage = v["usage"].as_object().ok_or_else(upstream)?;
    validate_text_usage(usage, limits.input, meter.image_output.then_some(meter.max))?;
    let tokens = |key: &str, limit| match usage.get(key) {
        None if sparse => Ok(0),
        value => value
            .and_then(Value::as_u64)
            .filter(|n| *n <= limit)
            .ok_or_else(upstream),
    };
    let input = tokens("input_tokens", limits.input)?;
    let output = tokens("output_tokens", meter.max)?;
    let usage = &v["usage"];
    let short = usage["cache_creation"]["ephemeral_5m_input_tokens"]
        .as_i64()
        .unwrap_or(0);
    let long = usage["cache_creation"]["ephemeral_1h_input_tokens"]
        .as_i64()
        .unwrap_or(0);
    let cache = HaikuCache {
        haiku_create: usage["cache_creation_input_tokens"]
            .as_i64()
            .filter(|n| *n > 0)
            .unwrap_or(short + long),
        haiku_read: usage["cache_read_input_tokens"]
            .as_i64()
            .filter(|n| *n > 0)
            .or_else(|| usage["cached_tokens"].as_i64())
            .unwrap_or(0),
        haiku_5m: short,
        haiku_1h: long,
    };
    if !limits.contains(
        input + (cache.haiku_read + cache.haiku_create) as u64,
        output,
    ) {
        return Err(upstream());
    }
    Ok((input, output, cache))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ordinary_response_rejects_only_incompatible_wire_types_before_accounting() {
        for (reply, valid) in [
            (json!(null), true),
            (json!(42), false),
            (json!({}), true),
            (json!({"usage":null}), true),
            (json!({"usage":[]}), false),
            (json!({"usage":{"Input_Tokens":3}}), true),
            (json!({"usage":{"input_tokens":"3"}}), false),
            (
                json!({"usage":{"output_tokens":null,"image_output_tokens":1.1}}),
                false,
            ),
            (
                json!({"usage":{"output_tokens":-1,"unknown":"opaque"}}),
                true,
            ),
        ] {
            assert_eq!(typed_usage_response(&reply), valid);
        }
    }

    #[test]
    fn ordinary_response_reconciles_legacy_cache_and_restores_only_the_mapped_model() {
        let mut res = json!({"model":MODEL,"usage":{"cached_tokens":7}});
        assert!(restore_response(&mut res, Some(ALIAS), MODEL, false));
        assert_eq!(res["model"], ALIAS);
        assert_eq!(res["usage"]["cache_read_input_tokens"], 7);
        assert_eq!(res["usage"]["cached_tokens"], 7);
        let mut other =
            json!({"model":"another","usage":{"cached_tokens":7,"cache_read_input_tokens":3}});
        assert!(!restore_response(&mut other, Some(ALIAS), MODEL, false));
        assert_eq!(other["model"], "another");
        assert_eq!(other["usage"]["cache_read_input_tokens"], 3);
        let mut passthrough = json!({"model":MODEL,"usage":{"cached_tokens":7}});
        assert!(!restore_response(
            &mut passthrough,
            Some(ALIAS),
            MODEL,
            true
        ));
        assert!(
            passthrough["usage"]
                .get("cache_read_input_tokens")
                .is_none()
        );
    }

    #[test]
    fn round_the_request_cost_once_at_eight_decimals() {
        for (input, rate, expected) in [
            (1, 499_999, "0.00000000"),
            (1, 500_000, "0.00000001"),
            (2, 500_000, "0.00000001"),
        ] {
            assert_eq!(cost_v1(input, 0, rate).ok().unwrap().1.text(), expected);
        }
    }

    #[test]
    fn fable_meter_checks_the_shared_context_on_complete_and_partial_usage() {
        let meter = WireMeter {
            image_output: false,
            vertex: false,
            bedrock: false,
            model: WireModel::parse(FABLE).unwrap(),
            max: 128_000,
            response_pricing: false,
        };
        let mut reply = json!({"id":"f","role":"assistant","type":"message","model":FABLE,"content":[],
            "usage":{"input_tokens":20_576,"output_tokens":128_000,"cache_read_input_tokens":900_000}});
        assert!(counters(&reply, meter).is_ok());
        assert!(stream_counters(&reply, meter).is_ok());
        reply["usage"]["input_tokens"] = json!(20_577);
        assert!(counters(&reply, meter).is_err());
        assert!(stream_counters(&reply, meter).is_err());
        reply["usage"]["input_tokens"] = json!(1);
        reply["model"] = json!(ALIAS);
        assert!(counters(&reply, meter).is_err());
        assert!(stream_counters(&reply, meter).is_err());
        let response_priced = WireMeter {
            response_pricing: true,
            ..meter
        };
        assert!(counters(&reply, response_priced).is_ok());
        reply["usage"]["output_tokens"] = json!(128_001);
        assert!(counters(&reply, response_priced).is_err());
    }

    #[test]
    fn unpriced_dimensions_and_untrusted_counts_are_not_billed() {
        let meter = WireMeter {
            image_output: false,
            vertex: false,
            bedrock: false,
            model: WireModel::HAIKU_45,
            max: 2,
            response_pricing: false,
        };
        let reply = json!({"id":"fixture", "model":MODEL, "type":"message", "role":"assistant", "content":[], "usage":{"input_tokens":1,"output_tokens":1}});
        assert_eq!(
            counters(&reply, meter).ok(),
            Some((1, 1, HaikuCache::default()))
        );
        for (field, value) in [
            ("cache_read_input_tokens", json!(200001)),
            ("cache_creation", json!({"unpriced_ttl":2})),
            ("service_tier", json!("priority")),
            ("inference_geo", json!("us")),
            ("extra_charge", json!(1)),
            ("input_tokens", json!(-1)),
            ("output_tokens", json!(3)),
        ] {
            let mut changed = reply.clone();
            changed["usage"][field] = value;
            assert!(counters(&changed, meter).is_err(), "{field}");
        }
    }
}
