//! Route Messages clients through the protocol configured on the selected provider account.
mod chat_request;
mod token_count;
pub(in crate::personal_keys::gateway) use token_count::{CountBody, local_count};
mod openai;
pub(super) use openai::convert as openai_request;
pub(super) mod responses_reply;
mod responses_request;
pub(in crate::personal_keys::gateway) use super::messages_session::Identity;
use super::*;
use crate::accounts::openai_ws::Account;
use crate::personal_keys::gateway::count;
pub(super) use chat_request::to_chat;
pub(super) use responses_request::history as responses_history;
pub(super) use responses_request::to_responses;
use std::net::IpAddr;
use tokio::sync::OwnedSemaphorePermit;

pub(in crate::personal_keys::gateway) use crate::accounts::is_cn_or_opencode as provider;

pub(in crate::personal_keys::gateway) async fn routes(
    _g: &Gateway,
    auth: &mut usage::Authorized,
    _model: &str,
    attempt: Option<&mut Attempt>,
    resolved_platform: &mut String,
) -> Result<bool> {
    let platform = auth.row.group_platform.as_deref().unwrap_or_default();
    let target = platform.to_owned();
    resolved_platform.clone_from(&target);
    let compatible = provider(&target) || matches!(target.as_str(), "openai" | "grok");
    if compatible {
        if let Some(attempt) = attempt {
            attempt.http_platform = Some(target.clone());
        }
        let config = serde_json::from_str(
            auth.row
                .group_config
                .as_deref()
                .ok_or_else(Error::storage)?,
        )?;
        permission(platform, &config)?;
    }
    Ok(compatible)
}
pub(in crate::personal_keys::gateway) fn permission(
    platform: &str,
    config: &Map<String, Value>,
) -> Result<()> {
    if provider(platform)
        || platform == "grok"
        || config.get("allow_messages_dispatch") == Some(&Value::Bool(true))
    {
        return Ok(());
    }
    Err(Error::new(
        403,
        "permission_error",
        "This group does not allow /v1/messages dispatch",
    ))
}

pub(in crate::personal_keys::gateway) struct Request {
    pub principal: crate::personal_keys::gateway::ingress::ModerationPrincipal,
    pub platform: String,
    pub key: String,
    pub peer: Option<IpAddr>,
    pub headers: HeaderMap,
    pub estimate: u64,
    pub schemas: super::super::tool_schema::Repairs,
    pub identity: Option<Identity>,
    pub openai_session: Option<crate::personal_keys::gateway::openai_session::Session>,
    pub payload: Map<String, Value>,
}
impl Request {
    pub(in crate::personal_keys::gateway) async fn launch(
        self,
        g: Gateway,
        slot: OwnedSemaphorePermit,
        user_slot: crate::personal_keys::gateway::slots::UserSlot,
        attempt: &mut Option<Attempt>,
    ) -> Result<Response> {
        let streaming = self
            .payload
            .get("stream")
            .map(|v| {
                v.as_bool()
                    .ok_or_else(|| invalid("invalid stream field type"))
            })
            .transpose()?
            .unwrap_or(false);
        let model = self.payload["model"]
            .as_str()
            .ok_or_else(|| invalid("model is required"))?
            .to_owned();
        let call = dispatch::Call {
            retry_after_cap: g.store.8.retry_after_max_seconds,
            needs_lite: false,
            schemas: self.schemas,
            admission: super::super::RequestAdmission {
                messages_platform: Some(self.platform),
                openai_session: self.openai_session,
                ..self.principal.into()
            },
            grok_search: None,
            search_query: None,
            original_wire_bytes: None,
            continuation: None,
            messages_identity: self.identity,
            inbound: Inbound::Messages,
            pricing: crate::personal_keys::gateway::profit::RequestPricing::now(),
            key: self.key,
            peer: self.peer,
            headers: self.headers,
            model,
            max: self.payload.get("max_tokens").and_then(Value::as_u64),
            original: self.payload,
            normalize_limits: false,
            requires_grok: false,
            sanitized_input: None,
            streaming,
            native_compaction_v2: false,
            compact: None,
            semantic_ttft: streaming && crate::settings::read_semantic_ttft(&g.store).await?,
            estimate: self.estimate,
        };
        super::launch(g, call, slot, user_slot, None, attempt).await
    }
}

fn filter_search(body: &mut Map<String, Value>, model: &str) {
    let model = model.to_ascii_lowercase();
    let strip_all = ["deepseek-", "kimi-", "moonshot-", "glm-", "minimax-m"]
        .iter()
        .any(|p| model.starts_with(p))
        || matches!(model.as_str(), "k3" | "k3-256k")
        || model.contains("-thinking")
            && ["qwen-", "qwen2-", "qwen3-", "qwen4-"]
                .iter()
                .any(|p| model.starts_with(p));
    let Some(history) = body.get_mut("messages").and_then(Value::as_array_mut) else {
        return;
    };
    for message in history {
        let assistant = message["role"] == "assistant";
        let Some(blocks) = message.get_mut("content").and_then(Value::as_array_mut) else {
            continue;
        };
        let before = blocks.len();
        blocks.retain(|b| {
            let id = match b["type"].as_str() {
                Some("server_tool_use") => &b["id"],
                Some("web_search_tool_result") => &b["tool_use_id"],
                _ => return true,
            };
            !(strip_all || id.as_str().is_some_and(|s| s.starts_with("srvtoolu_ws_")))
        });
        if before > 0 && blocks.is_empty() {
            blocks.push(json!({"type":"text","text":if assistant {"(assistant content removed)"}else{"(content removed)"}}));
        }
    }
}

fn glm_effort(body: &mut Map<String, Value>) -> Result<()> {
    let effort = body
        .get("output_config")
        .and_then(|v| v["effort"].as_str())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| body.get("thinking").and_then(|v| v["type"].as_str()))
        .unwrap_or_default();
    let level = match effort
        .trim()
        .to_ascii_lowercase()
        .replace(['-', '_', ' '], "")
        .as_str()
    {
        "disabled" | "off" | "none" | "minimal" | "low" => "low",
        "enabled" | "adaptive" | "medium" | "high" => "high",
        "xhigh" | "max" | "ultra" => "max",
        _ => return Ok(()),
    };
    for (key, field, value) in [
        ("thinking", "type", "enabled"),
        ("output_config", "effort", level),
    ] {
        body.entry(key)
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .ok_or_else(|| invalid("Invalid thinking configuration"))?
            .insert(field.into(), value.into());
    }
    Ok(())
}

pub(super) fn wire(
    account: &Account,
    source: &Map<String, Value>,
    client_headers: &HeaderMap,
) -> Result<(Vec<u8>, Option<u64>, Option<&'static str>)> {
    let mut body = source.clone();
    body.insert("model".into(), account.model.clone().into());
    if account.model.eq_ignore_ascii_case("glm-5.3") {
        glm_effort(&mut body)?;
    }
    if let Some(cap) = account.messages_output_cap
        && body
            .get("max_tokens")
            .and_then(Value::as_u64)
            .is_some_and(|n| n > cap)
    {
        body.insert("max_tokens".into(), cap.into());
    }
    count::strip_empty_text_blocks(&mut body);
    filter_search(&mut body, &account.model);
    let headers = anthropic_chat::headers(client_headers, account);
    count::sanitize_beta_fields(&headers, &mut body);
    let max = messages::validate_payload(
        &body,
        &headers,
        model_limits(account)?,
        messages::PayloadPolicy::Messages {
            direct_oauth: false,
            vertex: false,
            between_tools: false,
        },
        false,
    )?;
    Ok((
        serde_json::to_vec(&body)?,
        Some(max),
        messages::output_effort(&body),
    ))
}
