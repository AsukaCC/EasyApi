//! Rebuild each attempt from the client payload and transfer the same receipt under a write lock.
use super::super::{Account, RequestAdmission, Turn, select_turn};
use super::super::{codex_adapter, lite};
use super::*;
use crate::accounts::openai_ws::Protocol;
use crate::personal_keys::gateway::error_events::Provider;
use crate::personal_keys::gateway::profit::RequestPricing;
use crate::personal_keys::gateway::{ServiceTier, grok_composer};
use axum::body::Bytes;
use gateway_core::engine::{self, Action, Execution, Failure, Outcome};
use messages::stream::Output;
use std::net::IpAddr;

pub(super) struct Call {
    pub retry_after_cap: Option<i64>,
    pub needs_lite: bool,
    pub schemas: super::super::tool_schema::Repairs,
    pub grok_search: Option<grok_standalone::Search>,
    pub search_query: Option<String>,
    pub messages_identity: Option<messages_session::Identity>,
    pub continuation: Option<messages_session::Turn>,
    pub inbound: Inbound,
    pub admission: RequestAdmission,
    pub pricing: RequestPricing,
    pub key: String,
    pub peer: Option<IpAddr>,
    pub model: String,
    pub original: Map<String, Value>,
    pub original_wire_bytes: Option<Bytes>,
    pub normalize_limits: bool,
    pub requires_grok: bool,
    pub sanitized_input: Option<Value>,
    pub streaming: bool,
    pub native_compaction_v2: bool,
    pub compact: Option<Compact>,
    pub semantic_ttft: bool,
    pub headers: HeaderMap,
    pub max: Option<u64>,
    pub estimate: u64,
}

pub(super) struct Dispatch {
    omit_lite_header: bool,
    codex_context: Option<codex_adapter::Context>,
    account_slot: Option<crate::load::Lease>,
    continuation: Option<messages_session::Turn>,
    full_replay: Option<Bytes>,
    tools: response_input::ToolNames,
    pub claim: Claim,
    account: Account,
    body: Bytes,
    session_header: Option<header::HeaderValue>,
    session: Option<encrypted::Session>,
    first_output: Option<Duration>,
    model_output_limit: u64,
}

pub(super) struct Scheduling<'a> {
    pub key: &'a str,
    pub peer: Option<IpAddr>,
    pub model: &'a str,
    pub admission: &'a mut RequestAdmission,
    pub pricing: &'a mut RequestPricing,
    pub inbound: Inbound,
    pub explicit_image: bool,
    pub hosted_size: Option<&'a str>,
    pub responses_bridge: bool,
    pub compact: bool,
}
impl Scheduling<'_> {
    pub(super) async fn acquire(
        self,
        g: &Gateway,
        excluded: &[String],
        previous: Option<&Claim>,
        mut last: Option<Error>,
        mut output: Option<&mut Output<'_>>,
    ) -> Result<(
        super::super::Selection,
        usage::Authorized,
        crate::load::Lease,
    )> {
        let mut tried_refresh = std::collections::HashSet::new();
        let mut tried_expired = std::collections::HashSet::new();
        let mut unavailable_ids = excluded.to_vec();
        unavailable_ids.extend_from_slice(&self.pricing.vetoes);
        let mut wait = crate::personal_keys::gateway::slots::AccountWait::new();
        wait.deadline = self.admission.wait_deadline;
        let mut queued_gate = None;
        let billing = !(self.inbound.supports_simple_billing() && g.store.8.simple_mode);
        loop {
            let mut auth = usage::authorize(g, self.key, self.peer, billing, true).await?;
            if let Some(gate) = queued_gate.take()
                && let Some(id) = wait.release_overpriced(&mut auth.tx, &gate).await?
            {
                crate::personal_keys::gateway::profit::record_veto(
                    &mut self.pricing.vetoes,
                    id.clone(),
                )?;
                unavailable_ids.push(id);
            }
            match select_turn(
                g,
                &mut auth,
                self.model,
                Turn::Http {
                    held_slot: wait.held_id(),
                    inbound: self.inbound,
                    explicit_image: self.explicit_image,
                    hosted_size: self.hosted_size,
                    responses_bridge: self.responses_bridge,
                    previous,
                    excluded: &unavailable_ids,
                    compact: self.compact,
                    last: &mut last,
                },
                self.admission,
                self.inbound != Inbound::VoiceHttp,
                self.pricing,
            )
            .await
            {
                Ok(std::ops::ControlFlow::Break(mut selected)) => {
                    use crate::accounts::openai_ws::{
                        TokenState, resolve_selected_token, resolve_token,
                    };
                    let account = &mut selected.account;
                    let state = if account.search_needs_metadata {
                        TokenState::Renew
                    } else {
                        account.oauth.unwrap_or(TokenState::Ready)
                    };
                    let needs_resolution = match state {
                        TokenState::Ready => false,
                        TokenState::Expired if account.platform == "grok" => {
                            tried_refresh.insert(account.id.clone())
                        }
                        TokenState::Renew => tried_refresh.insert(account.id.clone()),
                        TokenState::Expired => tried_expired
                            .insert((account.id.clone(), account.credential_owner().1.to_vec())),
                    };
                    if needs_resolution {
                        drop(account.scheduled_slot.take());
                        let resolution = if matches!(
                            self.inbound,
                            Inbound::Chat
                                | Inbound::Messages
                                | Inbound::AlphaSearch
                                | Inbound::Responses
                                | Inbound::VoiceHttp
                                | Inbound::GrokSearch(_)
                        ) {
                            // The writer snapshot already verified the Key, its binding, and the selected pool.
                            resolve_selected_token(
                                &g.store,
                                account,
                                auth.tx,
                                selected.account_pool,
                            )
                            .await
                        } else {
                            let group = auth.row.group_id;
                            auth.tx.rollback().await?;
                            resolve_token(&g.store, account, group.as_deref()).await
                        };
                        match resolution {
                            Ok(()) => (),
                            Err(crate::proxies::Error::ProxyFailure(_, _, _))
                                if account.platform == "grok" =>
                            {
                                if matches!(
                                    self.inbound,
                                    Inbound::GrokSearch(_) | Inbound::VoiceHttp
                                ) {
                                    unavailable_ids.push(account.id.clone());
                                    continue;
                                }
                                return Err(unavailable());
                            }
                            // The OpenAI provider permits an existing token after a refresh failure.
                            Err(crate::proxies::Error::ProxyFailure(
                                StatusCode::BAD_GATEWAY,
                                _,
                                _,
                            )) if state == TokenState::Renew => (),
                            Err(crate::proxies::Error::ProxyFailure(
                                StatusCode::CONFLICT,
                                _,
                                _,
                            )) => (),
                            Err(_) => return Err(Error::storage()),
                        }
                        continue;
                    }
                    if account.search_needs_metadata {
                        return Err(upstream());
                    }
                    if state == TokenState::Expired || account.token.is_none() {
                        unavailable_ids.push(account.id.clone());
                        auth.tx.rollback().await?;
                        continue;
                    }
                    // Selection and immediate acquisition share the SQLite writer lock.
                    // A queued acquisition always repeats selection in a fresh transaction.
                    match wait.select_routed(g, &mut auth.tx, account).await? {
                        Ok(slot) => {
                            let slot = if account.platform == "openai" {
                                slot.openai_owner(&mut auth.tx, &auth.row.id).await?
                            } else {
                                slot
                            };
                            self.admission.wait_deadline = wait.deadline;
                            return Ok((selected, auth, slot));
                        }
                        Err(capacity) => {
                            queued_gate = selected.profit_gate;
                            auth.tx.rollback().await?;
                            let waiting =
                                wait.wait(g, &account.id, capacity, account.session_bound);
                            if let Some(out) = output.as_deref_mut() {
                                tokio::select! {
                                    biased;
                                    _ = out.closed() => return Err(Error::new(499, "api_error", "Client disconnected")),
                                    result = waiting => result?,
                                }
                            } else {
                                waiting.await?;
                            }
                            continue;
                        }
                    }
                }
                Ok(std::ops::ControlFlow::Continue(restart)) => restart.apply(g, auth).await?,
                Err(e) => {
                    if e.1 != "INTERNAL_ERROR" {
                        auth.finish(g).await?;
                    }
                    return Err(e);
                }
            }
        }
    }
}

impl Call {
    pub(super) fn reply_model<'a>(&'a self, claim: &'a Claim) -> &'a str {
        if (claim.platform == "grok"
            || crate::accounts::is_cn_or_opencode(claim.platform)
            || (self.inbound == Inbound::Messages && claim.platform == "openai"))
            && let Some(model) = claim.channel_model.as_deref()
        {
            return model;
        }
        &self.model
    }

    pub(super) fn remap_response(&self, claim: &Claim, account: &Account, reported: &str) -> bool {
        let model = self.reply_model(claim);
        reported != model
            && (claim.platform != "grok" || claim.channel_model.is_none() || model != account.model)
    }

    pub(super) async fn prepare(
        &mut self,
        g: &Gateway,
        excluded: &[String],
        previous: Option<&Claim>,
        last: Option<Error>,
        output: Option<&mut Output<'_>>,
    ) -> Result<(Dispatch, usage::Authorized)> {
        let explicit_image = self.inbound == Inbound::Responses
            && super::super::image_intent::routed(
                &self.original,
                self.admission
                    .audited_model
                    .as_deref()
                    .unwrap_or(&self.model),
            );
        let hosted_size = super::super::image_intent::hosted(&self.original)
            .filter(|_| self.inbound == Inbound::Responses)
            .map(|tool| super::super::image_intent::hosted_size(&self.original, tool));
        let hosted_image = hosted_size.is_some();
        let vision = match self.inbound {
            Inbound::Chat => chat::images(&self.original),
            Inbound::Responses => self
                .sanitized_input
                .as_ref()
                .or_else(|| self.original.get("input"))
                .and_then(Value::as_array)
                .is_some_and(|items| items.iter().any(paid::vision_input)),
            _ => false,
        };
        let token = if self.grok_search.is_some() {
            None
        } else {
            messages::request_identity(&self.headers)?
        };
        let (mut selected, mut auth, account_slot) = Scheduling {
            key: &self.key,
            peer: self.peer,
            model: &self.model,
            admission: &mut self.admission,
            pricing: &mut self.pricing,
            inbound: self.inbound,
            explicit_image,
            hosted_size,
            responses_bridge: self.inbound == Inbound::Responses
                && self.compact.is_none()
                && !self.native_compaction_v2
                && !hosted_image,
            compact: self.compact.is_some(),
        }
        .acquire(g, excluded, previous, last, output)
        .await?;
        if selected.account.platform != "openai"
            || self.requires_grok
            || explicit_image && !hosted_image && lite::native_image(&self.original)
            || hosted_image
                && (selected.account.protocol != Protocol::Responses
                    || self.compact.is_some()
                    || self.native_compaction_v2)
        {
            return Err(Error::new(
                503,
                "billing_service_error",
                "No verified billing policy for this request",
            ));
        }
        let grok_chat = self.inbound == Inbound::Chat && selected.account.platform == "grok";
        let grok_session = if grok_chat {
            let account = &mut selected.account;
            let identity =
                grok::chat_identity(&self.original, &account.model, &self.headers, &auth.row.id);
            if account.oauth.is_none()
                || !grok::bridge_chat(&self.original, &account.model, &identity)
            {
                let url = &mut account.destination.url;
                let base = url.path().strip_suffix("/responses").ok_or_else(upstream)?;
                url.set_path(&format!("{base}/chat/completions"));
                account.protocol = Protocol::Chat;
            }
            identity
        } else {
            None
        };
        let account = &selected.account;
        if account.platform == "openai" {
            if !account.upstream_settings.client_allowed(&self.headers) {
                return Err(Error::new(403, "client_version", "Please update the Codex client"));
            }
            super::super::astra::validate(&self.original, &account.model).map_err(invalid)?;
        }
        let mut attempt_body = self.schemas.apply(&self.original, account.platform);
        if let Some(clean) = &self.sanitized_input {
            let clean = attempt_body
                .as_ref()
                .and_then(|b| b.get("input"))
                .and_then(repair::strip_empty_images)
                .unwrap_or_else(|| clean.clone());
            attempt_body
                .get_or_insert_with(|| self.original.clone())
                .insert("input".into(), clean);
        }
        let original = attempt_body.as_ref().unwrap_or(&self.original);
        let filtered_policy = if self.inbound == Inbound::Responses
            && super::super::image_intent::strip_for(account, !self.normalize_limits, false)
        {
            super::super::image_intent::filtered_request(original, None)
        } else {
            None
        };
        let original = filtered_policy.as_ref().unwrap_or(original);
        let openai_responses = self.inbound == Inbound::Responses
            && account.platform == "openai"
            && account.protocol == Protocol::Responses;
        let requested_lite = lite::header(&self.headers) || lite::marked(original);
        let final_header_lite = if account.overrides.contains_key(lite::HEADER) {
            lite::header(&account.overrides)
        } else {
            lite::header(&self.headers)
        };
        let native_image = lite::native_image(original);
        let mapped_full = account.oauth.is_some() && account.model.trim() == "gpt-5.5";
        let omit_lite_header = openai_responses && (native_image || mapped_full);
        let early_lite = openai_responses && account.oauth.is_some() && lite::header(&self.headers);
        let final_lite =
            openai_responses && !omit_lite_header && (final_header_lite || lite::marked(original));
        if self.needs_lite && !(early_lite || final_lite) {
            return Err(invalid("This request requires Responses Lite"));
        }
        let normalized = if early_lite || final_lite || omit_lite_header && lite::marked(original) {
            let mut fields = original.clone();
            if early_lite || final_lite {
                lite::normalize(&mut fields)
                    .map_err(|reason| lite::http_error(&reason, requested_lite))?;
            }
            if omit_lite_header {
                lite::remove_marker(&mut fields);
            }
            Some(fields)
        } else {
            None
        };
        let original = normalized.as_ref().unwrap_or(original);
        let mut tools = response_input::ToolNames::default();
        let flatten_namespaces = self.inbound == Inbound::Responses
            && account.platform == "openai"
            && account.oauth.is_some()
            && account.protocol == Protocol::Responses
            && (self.compact.is_some() || account.flatten_namespaces);
        let native_tools = self.inbound == Inbound::Responses
            && self.compact.is_none()
            && selected.account.platform == "openai"
            && !final_lite
            && selected.account.passthrough
            && selected.account.oauth.is_none()
            && selected.account.protocol == Protocol::Responses
            && response_input::needs_adaptation(original);
        if !native_tools
            && selected.account.platform != "grok"
            && self.inbound == Inbound::Responses
            && self
                .original
                .get("input")
                .and_then(Value::as_array)
                .is_some_and(|items| {
                    items
                        .iter()
                        .any(|v| v["type"] == "custom_tool_call_output" && !v["output"].is_string())
                })
        {
            return Err(Error::new(
                503,
                "billing_service_error",
                "No verified billing policy for this request",
            ));
        }
        let messages_chat =
            self.inbound == Inbound::Messages && selected.account.protocol == Protocol::Chat;
        let messages_responses =
            self.inbound == Inbound::Messages && selected.account.protocol == Protocol::Responses;
        let converted = if let Some(route) = selected.messages_selection_model.as_deref() {
            Some(provider_messages::openai_request(
                &selected,
                route,
                original,
                &self.headers,
                g.store.8.min_output_tokens(),
            )?)
        } else if messages_responses {
            Some(provider_messages::to_responses(
                &selected.account,
                original,
                &self.headers,
                g.store.8.min_output_tokens(),
            )?)
        } else if messages_chat {
            Some(provider_messages::to_chat(
                &selected.account,
                original,
                &self.headers,
                g.store.8.min_output_tokens(),
            )?)
        } else if flatten_namespaces
            && original
                .get("tools")
                .and_then(Value::as_array)
                .is_some_and(|ts| ts.iter().any(|t| t["type"] == "namespace"))
        {
            let mut source = original.clone();
            tools.lower_oauth_namespaces(&mut source)?;
            Some(source)
        } else if native_tools {
            let mut source = original.clone();
            tools.lower_declarations(&mut source)?;
            Some(source)
        } else if (self.inbound == Inbound::Responses || selected.account.platform == "opencode_go")
            && selected.account.protocol == Protocol::Chat
            && !self.original.contains_key("messages")
        {
            Some(response_input::to_chat(original, &mut tools)?)
        } else {
            None
        };
        let source = converted.as_ref().unwrap_or(original);
        if self.inbound == Inbound::Responses
            && selected.account.protocol == Protocol::Responses
            && selected.account.platform != "grok"
            && response_input::hosted_search(source)
        {
            return Err(Error::new(
                503,
                "billing_service_error",
                "No verified billing policy for this request",
            ));
        }
        let mut reasoning = source.get("reasoning").and_then(Value::as_object).cloned();
        let legacy = source
            .get("reasoning_effort")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let embeddings = self.inbound == Inbound::Embeddings;
        let search = self.inbound == Inbound::AlphaSearch;
        let grok_kind = match self.inbound {
            Inbound::GrokSearch(kind) => Some(kind),
            _ => None,
        };
        let systemone = self.inbound == Inbound::SystemOne;
        let standalone = systemone || search || embeddings || grok_kind.is_some();
        let hosted = search && alpha_search::hosted(&selected.account);
        let requested = if standalone {
            None
        } else if self.inbound == Inbound::Messages {
            messages::output_effort(&self.original)
        } else {
            paid::apply_effort(&self.model, &mut reasoning, legacy.as_deref(), &selected)
        };
        let billing_tariff = if let Some(kind) = grok_kind {
            super::super::Tariff::GrokSearch {
                x: kind == grok_standalone::Kind::X,
            }
        } else if search {
            super::super::Tariff::AlphaSearch { hosted }
        } else if embeddings {
            super::super::Tariff::Embeddings
        } else {
            selected
                .billing_tariff()
                .ok_or_else(super::super::invalid)?
        };
        let account_long_context = selected.account_long_context();
        let mut account = selected.account;
        let tier = (!standalone
            && (self.inbound != Inbound::Messages || messages_chat || messages_responses))
            .then(|| {
                selected
                    .group_tiers
                    .forced(
                        &account.model,
                        account.platform == "openai"
                            && account.oauth.is_some()
                            && !account.transform_oauth,
                    )
                    .or_else(|| {
                        source
                            .get("service_tier")
                            .and_then(Value::as_str)
                            .and_then(ServiceTier::normalize)
                    })
            });
        let tier = tier.flatten();
        let effective_tier = if let Some(tier) = tier {
            let policy = crate::settings::fast_policy::Policy::load(&mut auth.tx).await?;
            match policy.direct(
                &auth.row.user_id,
                &account.model,
                tier,
                account.platform == "openai" && account.oauth.is_some(),
            ) {
                Ok(t) => t,
                Err(reason) => {
                    if previous.is_none() {
                        auth.finish(g).await?;
                    }
                    return Err(Error::new(403, "permission_error", &reason));
                }
            }
        } else {
            None
        };
        if let Some(compact) = &self.compact
            && account.platform != "grok"
        {
            let url = &mut account.destination.url;
            let path = format!("{}{}", url.path().trim_end_matches('/'), compact.suffix);
            url.set_path(&path);
        }
        let shared_responses =
            codex_adapter::uses_adapter(&account) && !embeddings && !search && !systemone;
        let mut codex_context = (shared_responses && account.oauth.is_some())
            .then(|| codex_adapter::Context::new(&account, &self.headers, !excluded.is_empty()));
        let mut body: std::collections::BTreeMap<&str, &Value> =
            source.iter().map(|(k, v)| (k.as_str(), v)).collect();
        let wire_tier = effective_tier.map(|v| json!(v));
        if tier.is_some() {
            body.remove("service_tier");
            if let Some(tier) = &wire_tier {
                body.insert("service_tier", tier);
            }
        }
        let reasoning = reasoning.map(Value::Object);
        let legacy = legacy.map(Value::String);
        if let Some(r) = &reasoning {
            body.insert("reasoning", r);
        }
        if let Some(r) = &legacy {
            body.insert("reasoning_effort", r);
        }
        let target = Value::String(account.model.clone());
        body.insert("model", &target);
        if self.inbound == Inbound::Chat || account.protocol == Protocol::Chat {
            chat_bridge::validate_model(&body, &self.model, false)?;
            chat_bridge::validate_model(&body, &account.model, account.protocol == Protocol::Chat)?;
        }
        let session;
        let chat_options;
        let chat_messages;
        let chat_max;
        let text;
        let filtered;
        let namespaced;
        if standalone || self.inbound == Inbound::Messages && !messages_chat {
            session = None;
        } else if self.inbound == Inbound::Responses && account.protocol == Protocol::Messages {
            session = None;
            if let Some(max) = self.max {
                chat_max = json!(max);
                body.insert("max_output_tokens", &chat_max);
            }
        } else if self.inbound == Inbound::Chat || account.protocol == Protocol::Chat {
            session = None;
            if self.inbound == Inbound::Responses
                && let Some(max) = self.max
            {
                chat_max = json!(max);
                body.insert("max_completion_tokens", &chat_max);
            }
            if self.inbound == Inbound::Responses
                && let Some(effort) = body.remove("reasoning").and_then(|r| r.get("effort"))
            {
                body.insert("reasoning_effort", effort);
            }
            if account.protocol == Protocol::Chat && self.streaming {
                chat_options = chat::stream_options(self.original.get("stream_options"))?;
                body.insert("stream_options", &chat_options);
            }
            chat_messages = if account.protocol == Protocol::Chat {
                source
                    .get("messages")
                    .and_then(|m| chat::messages(m, &account, self.inbound == Inbound::Chat))
            } else {
                None
            };
            if let Some(messages) = &chat_messages {
                body.insert("messages", messages);
            }
        } else {
            body.remove("previous_response_id");
            if account.stateless_responses {
                body.insert("store", &Value::Bool(false));
            }
            if self.normalize_limits && !shared_responses && !account.transform_oauth {
                parameters::normalize(&mut body);
            }
            text = if shared_responses {
                None
            } else {
                parameters::filtered_text(&account.model, self.original.get("text"))
            };
            if let Some(text) = &text {
                body.insert("text", text);
            }
            if self.compact.is_some() {
                body.remove("prompt_cache_key");
            }
            session = encrypted::Session::from_request(
                &self.headers,
                &auth.row.id,
                auth.row.group_id.as_deref(),
                &self.model,
                &self.original,
            );
            let input = source.get("input").unwrap_or(&Value::Null);
            filtered = session
                .as_ref()
                .filter(|_| account.platform != "grok")
                .and_then(|session| {
                    g.openai
                        .ws
                        .history
                        .filter(session, input, g.store.gateway_session_ttl())
                });
            let input = filtered.as_ref().unwrap_or(input);
            namespaced = repair::strip_input_namespaces(
                input,
                !flatten_namespaces && self.compact.is_none(),
            );
            if input.is_null() {
                body.remove("input");
            } else {
                body.insert("input", namespaced.as_ref().unwrap_or(input));
            }
        }
        let compact = self.compact.is_some();
        let limits = if standalone {
            billing_tariff.limits().ok_or_else(upstream)?
        } else {
            model_limits(&account)?
        };
        if self.inbound != Inbound::Messages
            && !shared_responses
            && limits.output_cap(self.max).is_none()
        {
            return Err(invalid("Invalid max_output_tokens"));
        }
        let models = [
            account.model.as_str(),
            account.billing_model.as_deref().unwrap_or(&account.model),
            self.model.as_str(),
        ];
        let mut continuation = None;
        let mut full_replay = None;
        let mut replay_estimate = 0;
        let mut image_input = embeddings || vision;
        let cache_seed;
        let previous_id;
        let latest_input;
        let full_input;
        let mut session_header = None;
        let mut wire_cache_key = None;
        let original_bytes = self
            .original_wire_bytes
            .as_ref()
            .filter(|_| systemone || account.model == self.model);
        let (mut wire, max, mut effective) = if let (Some(kind), Some(search)) =
            (grok_kind, &self.grok_search)
        {
            (
                serde_json::to_vec(&search.wire(kind, &self.model))?,
                Some(1),
                None,
            )
        } else if search {
            if !hosted && let Some(query) = &self.search_query {
                let url = &mut account.destination.url;
                url.query_pairs_mut()
                    .extend_pairs(form_urlencoded::parse(query.as_bytes()));
            }
            (
                alpha_search::wire(&self.original, &account.model, hosted)?,
                Some(1),
                None,
            )
        } else if systemone {
            if original_bytes.is_none() {
                return Err(upstream());
            }
            (Vec::new(), self.max, None)
        } else if embeddings {
            (
                if original_bytes.is_some() {
                    Vec::new()
                } else {
                    serde_json::to_vec(&body)?
                },
                Some(1),
                None,
            )
        } else if account.platform == "grok"
            && (messages_responses || self.inbound == Inbound::Responses)
        {
            let mut wire = serde_json::to_value(&body)?;
            grok::tools::adapt(&mut wire, &mut tools)?;
            // Strip previously rejected ciphertext after separating xAI's visible summary.
            if let Some(filtered) = session.as_ref().and_then(|session| {
                g.openai
                    .ws
                    .history
                    .filter(session, &wire["input"], g.store.gateway_session_ttl())
            }) {
                if filtered.is_null() {
                    wire.as_object_mut()
                        .expect("Responses body")
                        .remove("input");
                } else {
                    wire["input"] = filtered;
                }
            }
            image_input |= grok::message_images(wire.get("input"));
            let (effective, session) = if compact {
                (grok::compact::prepare(&mut wire)?, None)
            } else {
                grok::prepare(&mut wire, &self.original, &self.headers, &auth.row.id)
            };
            session_header = session;
            let max = body
                .get("max_output_tokens")
                .and_then(|v| v.as_u64())
                .or(self.max);
            (serde_json::to_vec(&wire)?, max, effective)
        } else if messages_chat && account.platform == "grok" {
            let mut wire = serde_json::to_value(&body)?;
            image_input = chat::images(source);
            let effective = grok::raw_chat(&mut wire, &account.model);
            let max = source.get("max_completion_tokens").and_then(Value::as_u64);
            (serde_json::to_vec(&wire)?, max, effective)
        } else if messages_responses && let Some(namespace) = &account.messages_namespace {
            if let Some(identity) = &self.messages_identity {
                let scope = format!("oauth/{}/{namespace}", account.id);
                if let Some((seed, mut turn)) = g.openai.ws.messages_sessions.session(
                    identity,
                    &scope,
                    &account.model,
                    &auth.row.id,
                    g.store.8.response_id_ttl(),
                ) {
                    let upstream = format!(
                        "sub2api:codex-account-identity:v1:account:{namespace}:kind:session:value:{seed}"
                    );
                    session_header = Some(chat_bridge::cache::session_header(&upstream));
                    if let Some(turn) = turn.as_mut() {
                        turn.oauth();
                    }
                    continuation = turn;
                }
            }
            oauth::messages_body(body, &models)?
        } else if messages_chat || messages_responses {
            let key = if messages_chat {
                "max_completion_tokens"
            } else {
                "max_output_tokens"
            };
            if messages_responses
                && account.platform == "openai"
                && account.oauth.is_none()
                && let Some(identity) = &self.messages_identity
                && let Some((seed, turn)) = g.openai.ws.messages_sessions.session(
                    identity,
                    &account.id,
                    &account.model,
                    &auth.row.id,
                    g.store.8.response_id_ttl(),
                )
            {
                session_header = Some(chat_bridge::cache::session_header(
                    &chat_bridge::cache::isolate(&auth.row.id, &seed),
                ));
                cache_seed = Value::String(seed);
                body.insert("prompt_cache_key", &cache_seed);
                if let Some(turn) = turn
                    && let Some(items) = body.get("input").and_then(|v| v.as_array())
                {
                    latest_input = messages_session::replay::input(items, &self.original, &turn);
                    if let Some(id) = &turn.previous {
                        let allowance;
                        (full_input, allowance) =
                            messages_session::replay::full(items, &self.original);
                        body.insert("input", &full_input);
                        let bytes = Bytes::from(serde_json::to_vec(&body)?);
                        replay_estimate = bytes.len() + allowance;
                        full_replay = Some(bytes);
                        previous_id = Value::String(id.clone());
                        body.insert("previous_response_id", &previous_id);
                    }
                    body.insert("input", &latest_input);
                    continuation = Some(turn);
                }
            }
            let max = body.get(key).and_then(|v| v.as_u64());
            (
                serde_json::to_vec(&body)?,
                max,
                super::super::effort::http(&body, &models),
            )
        } else if self.inbound == Inbound::Messages {
            provider_messages::wire(&account, original, &self.headers)?
        } else if grok_chat {
            session_header = grok_session;
            image_input = chat::images(&self.original);
            if account.protocol == Protocol::Chat {
                let mut wire = serde_json::to_value(&body)?;
                let effective = grok::raw_chat(&mut wire, &account.model);
                (serde_json::to_vec(&wire)?, self.max, effective)
            } else {
                let max = self.max.map(|n| n.max(g.store.8.min_output_tokens()));
                let mut wire = chat_bridge::body(&body, &self.model, max)?;
                if effective_tier.is_none() {
                    wire.as_object_mut()
                        .expect("Responses body")
                        .remove("service_tier");
                }
                grok::tools::adapt(&mut wire, &mut tools)?;
                let effective = grok::prepare_chat_bridge(&mut wire, session_header.as_ref());
                (serde_json::to_vec(&wire)?, max, effective)
            }
        } else if self.inbound == Inbound::Chat && account.protocol != Protocol::Chat
            || account.protocol == Protocol::Messages
        {
            let cursor = !self.original.contains_key("messages");
            // The public endpoint still accepts legacy function messages. All standard
            // Chat requests use the fixed upstream's direct Chat -> Responses converter.
            let direct_chat = shared_responses
                && !cursor
                && self.inbound == Inbound::Chat
                && !body.contains_key("functions")
                && !body.contains_key("function_call")
                && !body
                    .get("messages")
                    .and_then(|m| m.as_array())
                    .is_some_and(|messages| {
                        messages
                            .iter()
                            .any(|m| m["role"] == "function" || !m["function_call"].is_null())
                    });
            let (mut wire, max) = if direct_chat {
                (codex_adapter::translate_chat(&body).map_err(invalid)?, None)
            } else if cursor {
                for key in [
                    "metadata",
                    "stream_options",
                    "prompt_cache_retention",
                    "safety_identifier",
                ] {
                    body.remove(key);
                }
                (serde_json::to_value(&body)?, self.max)
            } else {
                let max = self.max.map(|v| v.max(g.store.8.min_output_tokens()));
                (chat_bridge::body(&body, &self.model, max)?, max)
            };
            if account.protocol == Protocol::Responses && account.stateless_responses {
                wire["store"] = false.into();
                wire.as_object_mut()
                    .expect("Responses object")
                    .remove("previous_response_id");
            }
            if account.protocol != Protocol::Messages {
                session_header = chat_bridge::cache::apply(
                    &mut wire,
                    &self.original,
                    &self.headers,
                    &auth.row.id,
                    account.transform_oauth,
                );
                wire_cache_key = wire["prompt_cache_key"].as_str().map(str::to_owned);
            }
            if account.protocol == Protocol::Messages {
                if self.inbound == Inbound::Responses {
                    tools.adapt_native(&mut wire)?;
                }
                let mut wire = anthropic_chat::request(&wire)?;
                if let Some(id) =
                    crate::personal_keys::gateway::claude_client::metadata_user_id(&self.original)
                {
                    wire["metadata"] = json!({"user_id":id});
                }
                let limit = wire["max_tokens"].as_u64();
                let effective = messages::output_effort(wire.as_object().expect("Messages object"))
                    .or_else(|| {
                        (wire["thinking"]["type"] == "enabled"
                            && (account.model.starts_with("minimax-m")
                                || account.model.starts_with("glm-")))
                        .then_some("high")
                    });
                (serde_json::to_vec(&wire)?, limit, effective)
            } else if direct_chat {
                let fields = wire
                    .as_object()
                    .expect("converted chat request")
                    .iter()
                    .map(|(key, value)| (key.as_str(), value))
                    .collect();
                (
                    serde_json::to_vec(&wire)?,
                    None,
                    super::super::effort::http(&fields, &models),
                )
            } else if account.transform_oauth && cursor {
                let fields = wire
                    .as_object()
                    .expect("Responses object")
                    .iter()
                    .map(|(k, v)| (k.as_str(), v))
                    .collect();
                oauth::body(fields, &self.model, false, false, &models)?
            } else if account.transform_oauth {
                oauth::chat_body(&wire, &models)?
            } else {
                (
                    serde_json::to_vec(&wire)?,
                    max,
                    super::super::effort::http(&body, &models),
                )
            }
        } else if shared_responses
            && !body.contains_key("functions")
            && !body.contains_key("function_call")
        {
            // Native Responses already has the upstream shape. Avoid rewriting replay IDs or
            // copying system messages into instructions before the Codex projection.
            (
                serde_json::to_vec(&body)?,
                None,
                super::super::effort::http(&body, &models),
            )
        } else if account.transform_oauth {
            let routed = selected
                .channel_model
                .as_ref()
                .or(selected.forwarded_model.as_ref())
                .unwrap_or(&self.model);
            oauth::body(body, routed, compact, self.normalize_limits, &models)?
        } else {
            (
                serde_json::to_vec(&body)?,
                self.max,
                super::super::effort::http(&body, &models),
            )
        };
        if final_lite {
            // OAuth may also synthesize tools from legacy functions.
            let mut fields: Map<String, Value> = serde_json::from_slice(&wire)?;
            if account.transform_oauth
                && original.get("functions").is_some_and(Value::is_array)
                && let Some(repaired) = super::super::tool_schema::Repairs::read(&wire, &fields)
                    .apply(&fields, account.platform)
            {
                fields = repaired;
            }
            lite::normalize(&mut fields)
                .map_err(|reason| lite::http_error(&reason, requested_lite))?;
            wire = serde_json::to_vec(&fields)?;
        }
        if !standalone
            && account.platform == "openai"
            && crate::accounts::model_names::astra63(&account.model)
        {
            let normalize = |bytes: &[u8]| -> Result<Vec<u8>> {
                let mut fields = serde_json::from_slice(bytes)?;
                super::super::astra::prepare(&mut fields, &account.model).map_err(invalid)?;
                Ok(serde_json::to_vec(&fields)?)
            };
            wire = normalize(&wire)?;
            let fields: Map<String, Value> = serde_json::from_slice(&wire)?;
            let view = fields.iter().map(|(k, v)| (k.as_str(), v)).collect();
            effective = super::super::effort::http(&view, &[&account.model]).or(effective);
            if let Some(replay) = &mut full_replay {
                *replay = Bytes::from(normalize(replay)?);
            }
        }
        if account.protocol == Protocol::Chat
            && account.platform == "openai"
            && account.destination.url.host_str() == Some("generativelanguage.googleapis.com")
        {
            let mut doc: Value = serde_json::from_slice(&wire)?;
            if ensure_chat_signatures(&mut doc) {
                wire = serde_json::to_vec(&doc)?;
            }
        }
        // Apply the selected account to both projections. Privacy rules run after the
        // protocol supplied its defaults, so a removed field cannot be put back.
        if account.platform == "openai"
            && account.protocol == Protocol::Responses
            && !embeddings
            && !search
            && !systemone
        {
            let settings = &account.upstream_settings;
            let review = settings.guardian_review
                && codex_context.is_some()
                && self
                    .headers
                    .get("x-codex-guardian")
                    .is_some_and(|v| v == "reviewer");
            if shared_responses || settings.modifies_body() {
                let mut project = |bytes: &[u8]| -> Result<_> {
                    let mut fields: Map<String, Value> = serde_json::from_slice(bytes)?;
                    if review {
                        fields.insert("model".into(), Value::String("codex-auto-review".into()));
                    }
                    let aliases = if let Some(context) = &mut codex_context {
                        context.project(&mut fields);
                        codex_adapter::http_body(
                            &mut fields,
                            final_lite,
                            compact,
                            self.inbound == Inbound::Chat,
                        )
                    } else if shared_responses {
                        codex_adapter::public_http_body(
                            &mut fields,
                            compact,
                            self.inbound == Inbound::Chat,
                        )
                    } else {
                        Default::default()
                    };
                    settings.apply_body(&mut fields).map_err(invalid)?;
                    Ok((serde_json::to_vec(&fields)?, aliases))
                };
                (wire, tools.aliases) = project(&wire)?;
                if let Some(replay) = &mut full_replay {
                    let (bytes, aliases) = project(replay)?;
                    *replay = Bytes::from(bytes);
                    replay_estimate = replay_estimate.max(replay.len());
                    tools.aliases.extend(aliases);
                }
            }
        }
        // Codex drops the requested limit, so the reservation must use the model ceiling.
        let max = if shared_responses { None } else { max };
        let max = limits
            .output_cap(max)
            .ok_or_else(|| invalid("Invalid max_output_tokens"))?;
        let estimated_input = if shared_responses
            || attempt_body.is_some()
            || compact && account.platform == "grok"
            || final_lite
            || account.transform_oauth
            || self.inbound != Inbound::Responses
            || native_tools
            || tools.active()
            || image_input
            || account.protocol != Protocol::Responses
        {
            self.estimate.max(wire.len().max(replay_estimate) as u64)
        } else {
            self.estimate
        }
        .min(limits.input);
        if !standalone
            && (self.inbound != Inbound::Responses
                || account.protocol == Protocol::Messages
                || opencode_session::official(&account)
                || account.chat_session_id && account.protocol == Protocol::Chat)
        {
            opencode_session::apply(
                &mut account,
                &self.headers,
                &self.original,
                wire_cache_key.as_deref(),
                &auth.row.id,
            );
        }
        crate::settings::ops::system_logs::access::selected(
            &account.id,
            account.platform,
            &self.model,
            &account.model,
            if search {
                if hosted {
                    "/v1/responses"
                } else {
                    "/v1/alpha/search"
                }
            } else if systemone {
                "/v1/systemone"
            } else if embeddings {
                "/v1/embeddings"
            } else if self.compact.is_some() && account.platform != "grok" {
                "/v1/responses/compact"
            } else {
                account.protocol.endpoint()
            },
        );
        let mode = if self.inbound == Inbound::AlphaSearch {
            messages::MeterMode::AlphaSearch {
                quota_platform: self
                    .admission
                    .principal
                    .resolved_platform
                    .ok_or_else(Error::storage)?,
            }
        } else {
            messages::MeterMode::Upstream {
                responses_http: self.inbound == Inbound::Responses,
            }
        };
        let claim = match messages::admit_request(
            &g.store,
            g.zone,
            &mut auth,
            mode,
            Admission {
                grok_search_endpoint: self.grok_search.as_ref().map(|s| s.endpoint),
                search_query: self.search_query.as_deref(),
                image_input,
                allow_response_price: systemone
                    || !standalone
                        && account.forward_billing
                            != crate::accounts::openai_ws::ForwardBilling::OutboundOnly,
                price_catalog: selected.price_catalog.clone(),
                account_long_context,
                pricing_at: self.pricing.at.timestamp(),
                frozen_price: selected.ranked_price.as_ref(),
                previous,
                requested_effort: requested,
                effective_effort: effective,
                group_long_context: selected.group_long_context,
                group_rules: &[],
                tier: effective_tier,
                free_openai_fast: selected.group_tiers.free_openai_fast,
                channel: selected.channel.clone(),
                missing_price: selected.missing_price,
                quote_model: selected.quote_model.as_deref(),
                billing_model: account
                    .billing_model
                    .as_deref()
                    .filter(|_| grok_kind.is_none()),
                channel_model: selected.channel_model.as_deref(),
                tariff: billing_tariff.at_request_time(self.pricing.at.timestamp(), effective_tier),
                responses_http: Some(self.streaming),
                chat_platform: (account.platform != "openai").then_some(account.platform),
                provider_messages: self.inbound == Inbound::Messages,
                chat_upstream: (self.inbound == Inbound::Chat)
                    .then_some(account.protocol.endpoint()),
                responses_upstream: (self.inbound != Inbound::Chat
                    && account.protocol != Protocol::Responses)
                    .then_some(account.protocol.endpoint()),
                native_compaction_v2: self.native_compaction_v2,
                compact: self.compact.as_ref(),
                token,
                payload: &self.original,
                requested: grok_kind.map_or(self.model.as_str(), |k| k.model()),
                target: grok_kind.map_or(account.model.as_str(), |k| k.model()),
                account: &account.id,
                meter_account: account.meter_quota,
                estimated_input,
                max: if grok_kind.is_some() { 0 } else { max },
            },
        )
        .await
        {
            Ok(claim) => claim,
            Err(e) => {
                // A failed transfer must roll back the removal of the old receipt.
                if previous.is_none() && e.1 != "INTERNAL_ERROR" {
                    auth.finish(g).await?;
                }
                return Err(e);
            }
        };
        if account.platform == "openai"
            && !account.preserve_session_binding
            && let Some(tag) = &self.admission.openai_session
            && let Some(group) = auth.row.group_id.clone()
        {
            tag.bind(
                g,
                &mut auth,
                &group,
                &account.id,
                selected.profit_gate.as_ref(),
            )
            .await?;
        }
        Ok((
            Dispatch {
                omit_lite_header,
                codex_context,
                account_slot: Some(account_slot),
                continuation,
                full_replay,
                tools,
                claim,
                account,
                session,
                model_output_limit: limits.output,
                first_output: g.store.8.stream_timing.first_output(effective),
                body: original_bytes.cloned().unwrap_or_else(|| wire.into()),
                session_header,
            },
            auth,
        ))
    }

    pub(super) async fn forward(
        mut self,
        g: &Gateway,
        selected: Dispatch,
        head: oneshot::Sender<Response>,
        observer: Option<&Attempt>,
    ) -> Result<Response> {
        let mut head = Some(head);
        let mut out = Output::new(
            StatusCode::OK,
            HeaderMap::new(),
            &mut head,
            g.store.8.sse_limits.queue(),
        );
        let id = selected.claim.id.clone();
        let ping = Duration::from_secs(g.store.8.stream_timing.stream_keepalive_interval);
        let ticks =
            (self.compact.as_ref().is_some_and(Compact::bridge) && !ping.is_zero()).then(|| {
                let mut ticks = tokio::time::interval_at(tokio::time::Instant::now() + ping, ping);
                ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                ticks
            });
        let provider = OpenAiHttp {
            gateway: g,
            call: &mut self,
            out: &mut out,
            observer,
            start: Instant::now(),
            ticks,
        };
        let result = engine::execute(&g.store.gateway_policy(), provider, selected).await;
        match result {
            Err(mut error) if out.started() => {
                if !out.finished() && self.inbound == Inbound::Chat {
                    let body = error.responses_body();
                    let prefix =
                        if crate::personal_keys::gateway::stream_read::Failure::is_code(error.1) {
                            "event: error\n"
                        } else {
                            ""
                        };
                    out.send(format!("{prefix}data: {body}\n\n").into_bytes(), true)
                        .await;
                } else if !out.finished() && self.inbound == Inbound::Messages {
                    out.send(
                        format!("event: error\ndata: {}\n\n", error.http_body()).into_bytes(),
                        true,
                    )
                    .await;
                } else if !out.finished() {
                    let response_id = format!("resp_{}", id.replace('-', ""));
                    stream::write_failure(&mut out, &response_id, &self.model, &error, None, None)
                        .await;
                }
                error.0 = out.status().as_u16();
                Err(error)
            }
            result => result,
        }
    }
}

struct OpenAiHttp<'a, 'head> {
    gateway: &'a Gateway,
    call: &'a mut Call,
    out: &'a mut Output<'head>,
    observer: Option<&'a Attempt>,
    start: Instant,
    ticks: Option<tokio::time::Interval>,
}

impl engine::Provider for OpenAiHttp<'_, '_> {
    type Dispatch = Dispatch;
    type Response = Response;
    type Rejection = (Claim, Error);
    type Error = Error;

    async fn attempt(
        &mut self,
        mut selected: Dispatch,
        last_status: Option<u16>,
    ) -> Result<Outcome<Response, Self::Rejection>> {
        let g = self.gateway;
        let observer = self.observer;
        let out = &mut *self.out;
        let load = selected.account_slot.take();
        timings::begin_forward();
        let metric = g.realtime.begin();
        let outcome = selected
            .exchange(g, self.call, out, self.start, &mut self.ticks, observer)
            .await;
        let accepted = matches!(
            &outcome,
            Ok(Reply::Accepted(_) | Reply::Bridge { .. } | Reply::Streamed(_))
        );
        metric.finish(accepted);
        timings::forward_finished(accepted);
        let outcome = outcome.inspect_err(|error| {
            if crate::personal_keys::gateway::stream_read::Failure::is_code(error.1)
                && let Some(observer) = observer
            {
                observer.observe_rejection(
                    error,
                    &selected.account.id,
                    selected.account.platform,
                    selected.account.proxy.as_ref(),
                    selected.account.passthrough,
                    None,
                );
            }
        })?;
        let Dispatch { account, claim, .. } = selected;
        let rejection = match outcome {
            Reply::Accepted(reply) => {
                self.call.original.clear();
                let status = reply.status().as_u16();
                if let (Some(observer), Some(last)) = (observer, last_status) {
                    observer.recovered(&g.store, status, last).await;
                }
                return Ok(Outcome::Complete(reply));
            }
            Reply::Bridge {
                status,
                headers,
                value,
            } => {
                out.configure(status, headers);
                compact::send_bridge(value, out).await;
                if let (Some(observer), Some(last)) = (observer, last_status) {
                    observer
                        .recovered(&g.store, out.status().as_u16(), last)
                        .await;
                }
                return Ok(Outcome::Complete(Response::default()));
            }
            Reply::Streamed(status) => {
                if let (Some(observer), Some(last)) = (observer, last_status) {
                    observer.recovered(&g.store, status, last).await;
                }
                return Ok(Outcome::Complete(Response::default()));
            }
            Reply::UpstreamError(response, error, trace) => {
                claim.discard_rejected(&g.store).await?;
                if let Some(observer) = observer {
                    observer.observe_rejection(
                        &error,
                        &account.id,
                        account.platform,
                        account.proxy.as_ref(),
                        account.passthrough,
                        trace.as_deref(),
                    );
                    observer.failed(&g.store, &error).await;
                }
                return Ok(Outcome::Complete(response));
            }
            Reply::Rejected(rejection) => rejection,
        };
        drop(load);
        let status = rejection.error.upstream_status();
        if let Some(observer) = observer {
            observer.observe_rejection(
                &rejection.error,
                &account.id,
                account.platform,
                account.proxy.as_ref(),
                account.passthrough,
                None,
            );
        }

        let concentrated = self.call.inbound == Inbound::AlphaSearch
            && status == Some(429)
            && account.oauth.is_some()
            && g.store
                .2
                .openai_oauth_rate_limits
                .concentrated(std::time::Instant::now());
        let failure = Failure {
            account: account.id,
            status,
            advice: rejection.error.6,
            same_account: rejection.same_account,
            replay_safe: rejection.switch && out.connected(),
            delivered: out.business_output,
            may_rotate: !concentrated
                && !self
                    .call
                    .original
                    .get("previous_response_id")
                    .is_some_and(Value::is_string),
        };
        Ok(Outcome::Rejected(failure, (claim, rejection.error)))
    }

    async fn replace(
        &mut self,
        (claim, error): Self::Rejection,
        failure: Failure,
        action: Action,
        execution: &mut Execution,
    ) -> Result<Dispatch> {
        let g = self.gateway;
        let out = &mut *self.out;
        let next = async {
            self.call.admission.retry_account = None;
            match action {
                Action::Return => return Err(error),
                Action::Wait(delay) => {
                    self.call.admission.retry_account = Some(failure.account);
                    tokio::select! {
                        biased;
                        _ = out.closed() => return Err(Error::new(499, "api_error", "Client disconnected")),
                        _ = tokio::time::sleep(delay) => (),
                    }
                }
                Action::Rotate => {
                    if let Some(observer) = self.observer {
                        observer.observe_switch();
                    }
                }
            }
            let (next, auth) = self.call
                .prepare(g, execution.excluded(), Some(&claim), Some(error), Some(out))
                .await?;
            auth.finish(g).await?;
            Ok(next)
        }.await;
        match next {
            Ok(next) if out.connected() => Ok(next),
            Ok(next) => {
                next.claim.discard_rejected(&g.store).await?;
                Err(Error::new(499, "api_error", "Client disconnected"))
            }
            Err(error) => {
                claim.discard_rejected(&g.store).await?;
                Err(error)
            }
        }
    }
}

pub(super) enum Reply {
    Accepted(Response),
    Bridge {
        status: StatusCode,
        headers: HeaderMap,
        value: Value,
    },
    Streamed(u16),
    Rejected(rejection::Rejection),
    UpstreamError(Response, Error, Option<String>),
}

impl Dispatch {
    async fn exchange(
        &mut self,
        g: &Gateway,
        call: &mut Call,
        out: &mut Output<'_>,
        start: Instant,
        ticks: &mut Option<tokio::time::Interval>,
        observer: Option<&Attempt>,
    ) -> Result<Reply> {
        let destination = &self.account.destination;
        let client = tokio::select! {
            biased;
            _ = out.closed() => Err(Error::new(499, "api_error", "Client disconnected")),
            addresses = destination.addresses() => match addresses {
                Ok(addresses) => g.openai.dispatch.account_client(
                    &self.account.id, self.account.proxy.as_ref(), &destination.url, addresses, (self.account.platform=="openai").then_some(&g.store.8.openai_http2),
                ),
                Err(()) => Err(upstream()),
            },
        };
        let client = match client {
            Ok(client) => client,
            Err(error) => {
                // No transport has seen this request; release the unused reservation.
                self.claim.discard_rejected(&g.store).await?;
                return Err(error);
            }
        };
        let timeout = g.store.8.stream_timing.response_header_timeout;
        let deadline = self
            .first_output
            .filter(|_| call.streaming)
            .map(|d| tokio::time::Instant::now() + d);
        let mut auxiliary = crate::personal_keys::gateway::TextTokens::default();
        if call.inbound == Inbound::Chat
            && self.account.platform == "grok"
            && grok_composer::model(&self.account.model)
            && grok_composer::image_count(&call.original) > 0
        {
            let probe = grok::composer::prepare(
                g,
                &client.client,
                &self.claim.id,
                &mut self.account,
                call,
                &self.body,
            );
            let result = tokio::select! {
                biased;
                _ = out.closed() => return Err(Error::new(499,"api_error","Client disconnected")),
                _ = async { if let Some(at)=deadline {tokio::time::sleep_until(at).await} else {std::future::pending().await} } => return Err(upstream()),
                result = probe => result,
            };
            match result {
                Ok((wire, tokens)) => {
                    self.body = wire.into();
                    auxiliary = tokens;
                }
                Err(grok::composer::Failure::Rejected(rejection)) => {
                    return Ok(Reply::Rejected(rejection));
                }
                Err(grok::composer::Failure::Other(error)) => return Err(error),
            }
        }
        let destination = &self.account.destination;
        let mut repairs = 0;
        let mut retried_encrypted = false;
        let session_call = self.continuation.is_some()
            || call.inbound == Inbound::Messages && self.account.messages_namespace.is_some();
        loop {
            let mut headers = if call.inbound == Inbound::SystemOne {
                let mut h = HeaderMap::new();
                h.insert(
                    header::CONTENT_TYPE,
                    header::HeaderValue::from_static("application/json"),
                );
                h.insert(
                    header::AUTHORIZATION,
                    self.account.token.clone().ok_or_else(upstream)?,
                );
                h
            } else if call.grok_search.is_some() {
                grok::headers(&HeaderMap::new(), &self.account, Some(false))
            } else if call.inbound == Inbound::AlphaSearch {
                alpha_search::headers(call, &self.account, g.store.8.force_codex_cli)
            } else if call.inbound == Inbound::Embeddings {
                chat::headers(&call.headers, &self.account, false)
            } else if self.account.platform == "grok" {
                grok::headers(
                    &call.headers,
                    &self.account,
                    (self.account.protocol == Protocol::Chat).then_some(call.streaming),
                )
            } else if self.account.protocol == Protocol::Messages {
                anthropic_chat::headers(&call.headers, &self.account)
            } else if self.account.protocol == Protocol::Chat {
                chat::headers(&call.headers, &self.account, call.streaming)
            } else {
                request_headers(
                    &call.headers,
                    &self.account,
                    &call.key,
                    call.native_compaction_v2,
                    call.compact.is_some(),
                )
            };
            if self.codex_context.is_none()
                && self.account.platform == "openai"
                && self.account.oauth.is_some()
            {
                self.account
                    .upstream_settings
                    .apply_headers(&mut headers, Some(&call.headers));
            }
            if let Some(context) = &self.codex_context {
                context.headers(&mut headers, &self.claim.id);
            }
            if call.inbound == Inbound::Responses
                && self.account.protocol == Protocol::Responses
                && self.account.platform == "openai"
            {
                if self.omit_lite_header {
                    headers.remove(lite::HEADER);
                } else if !codex_adapter::uses_adapter(&self.account)
                    && !self.account.overrides.contains_key(lite::HEADER)
                    && let Some(value) = call.headers.get(lite::HEADER)
                {
                    headers.insert(lite::HEADER, value.clone());
                }
            }
            if let Some(session) = &self.session_header {
                if call.inbound == Inbound::Messages
                    && self.account.platform == "openai"
                    && (headers
                        .get("conversation_id")
                        .or_else(|| call.headers.get("conversation_id"))
                        .is_some_and(|v| !v.is_empty()))
                {
                    headers.insert("conversation_id", session.clone());
                }
                headers.insert(
                    if self.account.platform == "grok" {
                        "x-grok-conv-id"
                    } else if self.account.oauth.is_some() {
                        "session-id"
                    } else {
                        "session_id"
                    },
                    session.clone(),
                );
            }
            if self.account.messages_namespace.is_some()
                && let Some(state) = self
                    .continuation
                    .as_ref()
                    .and_then(messages_session::Turn::request_state)
            {
                headers.insert("x-codex-turn-state", state.clone());
            }
            let body = if self.codex_context.is_some() {
                codex_adapter::encode(&destination.url, &mut headers, self.body.clone())
                    .await
                    .map_err(|_| upstream())?
            } else {
                self.body.clone()
            };
            let request = client
                .client
                .post(destination.url.clone())
                .headers(headers)
                .body(body)
                .build()
                .map_err(|_| upstream())?;
            let upstream_start = Instant::now();
            let send = async {
                if timeout == 0 {
                    client
                        .execute(&g.store, request)
                        .await
                        .map_err(|_| upstream())
                } else {
                    tokio::time::timeout(
                        Duration::from_secs(timeout),
                        client.execute(&g.store, request),
                    )
                    .await
                    .map_err(|_| upstream())?
                    .map_err(|_| upstream())
                }
            };
            let resp = if let Some(at) = deadline {
                match tokio::time::timeout_at(at, send).await {
                    Ok(resp) => resp,
                    Err(_) => {
                        timings::upstream_finished(upstream_start);
                        let timeout = stream::first_output_timeout(g, &self.account).await?;
                        return Err(timeout.error);
                    }
                }
            } else {
                compact::while_waiting(send, ticks, out).await
            };
            timings::upstream_finished(upstream_start);
            if call.grok_search.is_some() && resp.is_err() && out.connected() {
                return Ok(grok_standalone::failure(502, true));
            }
            if resp.is_ok() {
                self.account.started(&g.openai.ws.transient);
            }
            let mut resp = match resp {
                Ok(resp) => resp,
                Err(error) => {
                    if out.connected()
                        && matches!(call.inbound, Inbound::AlphaSearch | Inbound::Embeddings)
                    {
                        if self.account.platform == "openai" {
                            g.openai
                                .ws
                                .transient
                                .report(&g.store, &self.account.id, false, None)
                                .await;
                        }
                        if let Some(observer) = observer {
                            observer.transport_failure(&self.account);
                        }
                    }
                    if out.connected() {
                        g.store
                            .2
                            .ollama_activity
                            .record(&self.account.id, &self.account.ollama_usage_group);
                    }
                    return Err(error);
                }
            };
            if self.account.platform == "grok"
                && resp.status().is_success()
                && crate::accounts::grok_quota::passive::observe(
                    &g.store,
                    &self.account,
                    resp.headers(),
                    resp.status().as_u16(),
                    &call.key,
                )
                .await
                .is_err()
            {
                g.store
                    .log_warning("gateway.grok", "Grok quota observation could not be saved");
            }
            if call.inbound == Inbound::SystemOne {
                return systemone::finish(g, &self.claim, &self.account, start, resp, &call.key)
                    .await;
            }
            if let Some(search) = &call.grok_search {
                let status = resp.status().as_u16();
                if (200..400).contains(&status) {
                    return grok_standalone::finish(
                        search,
                        g,
                        &self.claim,
                        &self.account,
                        start,
                        resp,
                        &call.key,
                    )
                    .await;
                }
                return Ok(grok_standalone::failure(
                    status,
                    matches!(status, 401 | 402 | 403 | 429 | 500..=599),
                ));
            }
            if resp.status().is_success()
                || call.inbound == Inbound::Embeddings && resp.status().is_redirection()
            {
                if self.account.platform == "openai"
                    && self.account.oauth.is_some()
                    && call.inbound != Inbound::AlphaSearch
                {
                    crate::accounts::openai_health::observe_codex_quota(
                        &g.store,
                        &self.account,
                        resp.headers(),
                    );
                }
                if self.account.messages_namespace.is_some()
                    && let Some(turn) = &mut self.continuation
                    && let Some(state) = resp.headers().get("x-codex-turn-state")
                    && state
                        .to_str()
                        .is_ok_and(|s| !self.account.echoes_credential(s) && !s.contains(&call.key))
                {
                    turn.response_state(state);
                }
                call.continuation = self.continuation.take();
                self.full_replay = None;
                let trace = self.account.forwarded_request_id(resp.headers(), &call.key);
                if call.inbound == Inbound::AlphaSearch {
                    return alpha_search::finish(
                        g,
                        &self.claim,
                        &self.account,
                        start,
                        resp,
                        &call.key,
                    )
                    .await;
                }
                if call.inbound == Inbound::Embeddings {
                    return embeddings::finish(
                        g,
                        &self.claim,
                        &self.account,
                        start,
                        resp,
                        &call.key,
                    )
                    .await;
                }
                if self.account.protocol == Protocol::Messages {
                    self.body = Bytes::new();
                    let receipt = chat::Receipt::new(g, &self.claim, &self.account, start, trace);
                    return receipt
                        .anthropic(resp, call, out, deadline, &self.tools)
                        .await;
                }
                if self.account.protocol == Protocol::Chat {
                    self.body = Bytes::new();
                    let mut receipt =
                        chat::Receipt::new(g, &self.claim, &self.account, start, trace);
                    receipt.auxiliary = auxiliary;
                    return if call.streaming {
                        receipt.stream(resp, out, deadline, call, &self.tools).await
                    } else {
                        receipt.sync(resp, call, &self.tools).await
                    };
                }
                if !call.streaming {
                    self.body = Bytes::new();
                    let finish = finish_response(
                        g,
                        resp,
                        &self.account,
                        &self.claim,
                        call,
                        start,
                        &self.tools,
                    );
                    return compact::while_waiting(finish, ticks, out).await;
                }
                self.body = Bytes::new();
                let events = stream::Events::new(
                    g,
                    &self.claim,
                    &self.account,
                    call,
                    start,
                    trace,
                    &self.tools,
                );
                return Ok(match stream::forward(events, resp, out, deadline).await? {
                    Some(rejection) => Reply::Rejected(rejection),
                    None => Reply::Streamed(out.status().as_u16()),
                });
            }
            let observed_at = std::time::SystemTime::now().into();
            let search = call.inbound == Inbound::AlphaSearch;
            let (limit, timeout) = if search {
                (g.store.8.response_read_limit(), Duration::from_secs(120))
            } else {
                (512 << 10, Duration::from_secs(30))
            };
            let (raw, complete) =
                compact::while_waiting(Provider::read_body(&mut resp, limit, timeout), ticks, out)
                    .await;
            if search && !complete {
                if out.connected() {
                    g.openai
                        .ws
                        .transient
                        .report(&g.store, &self.account.id, false, None)
                        .await;
                }
                // A non-2xx search has no charge, even when its diagnostic body is truncated.
                return Ok(Reply::Rejected(rejection::Rejection {
                    switch: false,
                    same_account: 0,
                    error: upstream().with_upstream_status(resp.status().as_u16()),
                }));
            }
            if search && resp.status().is_redirection() {
                g.openai
                    .ws
                    .transient
                    .report(&g.store, &self.account.id, true, None)
                    .await;
                if !alpha_search::hosted(&self.account) {
                    crate::accounts::openai_health::observe_codex_quota(
                        &g.store,
                        &self.account,
                        resp.headers(),
                    );
                }
                return Ok(standalone_error(
                    g,
                    &self.account,
                    &resp,
                    raw,
                    &call.key,
                    upstream(),
                    "Upstream redirected the search request",
                ));
            }
            if self.account.platform == "grok"
                && resp.status() == StatusCode::FORBIDDEN
                && !complete
            {
                // A truncated diagnostic cannot distinguish an entitlement error from a policy refusal.
                return Ok(Reply::Rejected(rejection::Rejection {
                    switch: false,
                    same_account: 0,
                    error: Error::new(
                        403,
                        "invalid_request_error",
                        "Upstream rejected the request",
                    )
                    .with_upstream_status(403),
                }));
            }
            let grok = if self.account.platform == "grok" {
                Some(
                    crate::accounts::grok_quota::rejection::observe(
                        &g.store,
                        &self.account,
                        resp.headers(),
                        resp.status().as_u16(),
                        &raw,
                        &call.key,
                        observed_at,
                    )
                    .await,
                )
            } else {
                None
            };
            if (session_call || self.account.platform == "openai")
                && (!complete || messages_session::activity(&raw))
            {
                // A partial diagnostic or evidence of generation keeps the receipt pending.
                return Err(upstream());
            }
            let replay_rejection = self
                .full_replay
                .as_ref()
                .and_then(|_| messages_session::rejected(resp.status(), &raw));
            if let (Some(turn), Some(disabled)) = (self.continuation.as_mut(), replay_rejection) {
                turn.reject(disabled);
            }
            // Only the confirmed rejection is disposable. A failed send above needs reconciliation.
            let decision: Result<_> = async {
                if !out.connected() {
                    return Err(Error::new(499, "api_error", "Client disconnected"));
                }
                if let Some(disabled) = replay_rejection {
                    let next = messages_session::replay::retry(
                        self.full_replay.take().expect("saved full request"),
                        &call.original,
                        disabled,
                    )?;
                    self.body = next;
                    return Ok(None);
                }
                if call.inbound == Inbound::Responses
                    && resp.status() == StatusCode::BAD_REQUEST
                    && grok.as_ref().is_none_or(|r| {
                        r.class == crate::accounts::grok_quota::rejection::Class::Status
                    })
                    && complete
                    && let Some(field) = repair::Field::rejected(&raw, grok.is_some())
                {
                    let next = match field {
                        repair::Field::Encrypted if !retried_encrypted => {
                            retried_encrypted = true;
                            if grok.is_some() {
                                encrypted::grok_retry_body(&self.body)?
                            } else {
                                match &self.session {
                                    Some(session) => g.openai.ws.history.repair(
                                        session,
                                        &self.body,
                                        g.store.gateway_session_ttl(),
                                    )?,
                                    None => None,
                                }
                            }
                        }
                        repair::Field::Encrypted => None,
                        _ if repairs < 6 => field.remove(&self.body)?,
                        _ => None,
                    };
                    if let Some(next) = next {
                        if field != repair::Field::MaxOutput
                            || messages::reserve_retry(g, &mut self.claim, self.model_output_limit)
                                .await?
                        {
                            if field != repair::Field::Encrypted {
                                repairs += 1;
                            }
                            self.body = next.into();
                            return Ok(None);
                        }
                    }
                }
                rejection::classify(
                    g,
                    &resp,
                    &raw,
                    complete,
                    &self.account,
                    &call.key,
                    match call.inbound {
                        Inbound::AlphaSearch => rejection::Protocol::AlphaSearch,
                        Inbound::Embeddings => rejection::Protocol::Embeddings,
                        _ => rejection::Protocol::Responses(grok.as_ref()),
                    },
                )
                .await
                .map(Some)
            }
            .await;
            match decision {
                Ok(None) => {
                    if !out.connected() {
                        self.claim.discard_rejected(&g.store).await?;
                        return Err(Error::new(499, "api_error", "Client disconnected"));
                    }
                }
                Ok(Some(rejection)) => {
                    if matches!(call.inbound, Inbound::Embeddings | Inbound::AlphaSearch)
                        && !rejection.switch
                        && complete
                    {
                        if call.inbound == Inbound::AlphaSearch
                            && !alpha_search::hosted(&self.account)
                        {
                            crate::accounts::openai_health::observe_codex_quota(
                                &g.store,
                                &self.account,
                                resp.headers(),
                            );
                        }
                        return Ok(standalone_error(
                            g,
                            &self.account,
                            &resp,
                            raw,
                            &call.key,
                            rejection.error,
                            if call.inbound == Inbound::AlphaSearch {
                                "Upstream rejected the search request"
                            } else {
                                "Upstream rejected the embeddings request"
                            },
                        ));
                    }
                    return Ok(Reply::Rejected(rejection));
                }
                Err(e) => {
                    self.claim.discard_rejected(&g.store).await?;
                    return Err(e);
                }
            }
        }
    }
}

// AI Studio expects a signature on replayed calls. Preserve the provider's
// signature when available. The historical call ID is opaque.
fn ensure_chat_signatures(doc: &mut Value) -> bool {
    let mut changed = false;
    for turn in doc
        .get_mut("messages")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
        .filter(|v| v["role"] == "assistant")
    {
        for call in turn
            .get_mut("tool_calls")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            if !call.is_object()
                || call["extra_content"]["google"]["thought_signature"]
                    .as_str()
                    .is_some_and(|v| !v.is_empty())
            {
                continue;
            }
            if [&call["extra_content"], &call["extra_content"]["google"]]
                .iter()
                .any(|v| !v.is_null() && !v.is_object())
            {
                continue;
            }
            call["extra_content"]["google"]["thought_signature"] =
                "skip_thought_signature_validator".into();
            changed = true;
        }
    }
    changed
}
#[test]
fn chat_replay_preserves_existing_signature_and_call_id() {
    let mut doc = serde_json::json!({"messages":[{"role":"assistant","tool_calls":[{"id":"a__thought__opaque"},{"extra_content":{"google":{"thought_signature":"known"}}}]},{"role":"user","tool_calls":[{}]}]});
    assert!(ensure_chat_signatures(&mut doc));
    assert!(!ensure_chat_signatures(&mut doc));
    let calls = &doc["messages"][0]["tool_calls"];
    assert_eq!(calls[0]["id"], "a__thought__opaque");
    assert_eq!(
        calls[0]["extra_content"]["google"]["thought_signature"],
        "skip_thought_signature_validator"
    );
    assert_eq!(
        calls[1]["extra_content"]["google"]["thought_signature"],
        "known"
    );
    assert!(
        doc["messages"][1]["tool_calls"][0]
            .get("extra_content")
            .is_none()
    );
}
