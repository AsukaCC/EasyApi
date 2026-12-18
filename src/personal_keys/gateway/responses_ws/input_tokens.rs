//! Count requests share account selection and credentials with model calls, without a generation receipt.
use super::super::count::{
    RequestKey,
    routing::{Route, Target},
};
use super::*;
use crate::settings::ops::system_logs::access;
use axum::{
    Json,
    body::Bytes,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use http::provider_messages::{CountBody, local_count};
use serde_json::{Map, Value, json};
use std::{collections::HashSet, time::Duration};
use tokio::sync::OwnedSemaphorePermit;

async fn selected(
    g: &Gateway,
    request_key: &RequestKey,
    source: &str,
    target: &Target,
    session: Option<&Session>,
) -> Result<(Account, String, Option<crate::load::Lease>)> {
    let mut refreshed = HashSet::new();
    let mut excluded = Vec::new();
    let mut count_request = true;
    loop {
        let mut auth = request_key.authorize(g, true).await?;
        let route = Route::for_key(&auth.row, "count_tokens")?.ok_or_else(http::unavailable)?;
        if route
            .resolve(g, &mut auth.tx, source, "count_tokens", None)
            .await?
            .as_ref()
            != Some(target)
        {
            return Err(http::unavailable());
        }
        let config = serde_json::from_str(
            auth.row
                .group_config
                .as_deref()
                .ok_or_else(Error::storage)?,
        )?;
        http::provider_messages::permission(
            auth.row.group_platform.as_deref().unwrap_or_default(),
            &config,
        )?;
        let checked =
            eligibility::before_selection_for_mode(g, auth, target.platform, count_request).await?;
        count_request = false;
        let Some(mut auth) = checked else { continue };
        let policy = crate::model_channels::routing(&mut auth.tx, Some(&target.group)).await?;
        let mapped = policy
            .mapped(target.platform, &target.model)
            .unwrap_or(&target.model);
        let provider = target.platform != "openai";
        let preferred = if provider {
            None
        } else {
            auth.row.messages_dispatch_model(&target.model)?
        };
        let normalized = crate::accounts::model_names::compat_requested_model(&target.model);
        let select_model = preferred.as_deref().unwrap_or(&normalized);
        let forward = if provider {
            mapped.into()
        } else {
            crate::accounts::model_names::compat_requested_model(mapped)
        };
        if dispatch::retired(&forward) || dispatch::retired(select_model) {
            return Err(Error::new(
                400,
                "invalid_request_error",
                "Requested model has been retired",
            ));
        }
        let start = std::time::Instant::now();
        let checked_at = auth.now;
        let ranking_model = source;
        let groups = super::super::ranked_groups::candidates_at(
            &mut auth,
            target.platform,
            checked_at,
            ranking_model,
        )
        .await?;
        let mut candidate = None;
        for group in groups {
            let secondary;
            let channel = if group.id == target.group {
                &policy
            } else {
                secondary = crate::model_channels::routing(&mut auth.tx, Some(&group.id)).await?;
                &secondary
            };
            if channel.restricted(target.platform, select_model) {
                continue;
            }
            let pool = crate::accounts::scheduling_pool::Pool::for_mode(
                Some(&group.id),
                g.store.8.simple_mode,
            );
            scheduling_threshold::apply_to_pool(
                &mut auth.tx,
                &g.store,
                &pool,
                target.platform,
                auth.now,
            )
            .await
            .map_err(|_| Error::storage())?;
            let preference = match session {
                Some(session) => {
                    session
                        .preference(&mut auth, &group.id, g.store.8.simple_mode, &excluded)
                        .await?
                }
                None => None,
            };
            let account = openai_ws::select(
                &mut auth.tx,
                &g.store,
                &pool,
                openai_ws::Target {
                    oauth_only: !provider && group.config["require_oauth_only"] == true,
                    require_privacy: group.config["require_privacy_set"] == true,
                    image: None,
                    standalone: None,
                    profit_gate: None,
                    count_tokens: true,
                    platform: target.platform,
                    channel,
                    scheduling: (!provider).then(|| openai_ws::Scheduling {
                        previous_account: None,
                        key_id: &auth.row.id,
                    }),
                    held_slot: None,
                    session_preference: preference.as_ref(),
                    connected_account: None,
                    model: &forward,
                    owner_alias: target.exact_owner.then_some(target.model.as_str()),
                    http_selection_model: Some(select_model),
                    messages_default_model: preferred.as_deref(),
                    channel_billing_model: None,
                    require_forwarding: false,
                    use_result_price: false,
                    priced_model: None,
                    group_forwarded: target.forwarded,
                    chat: true,
                    messages_ingress: true,
                    responses_bridge: false,
                    compact: false,
                },
                openai_ws::Transport::Http(
                    g.ws.config
                        .explicit_origin
                        .then_some(g.ws.config.origin.as_str()),
                    &excluded,
                ),
                &g.ws.transient,
            )
            .await?
            .0;
            if let Some(account) = account {
                candidate = Some((account, group.id));
                break;
            }
        }
        access::timings::begin_routing(start);
        let Some((mut account, selected_group)) = candidate else {
            let diagnosis = crate::accounts::availability::diagnose(
                &mut auth.tx,
                &g.store.1,
                &crate::accounts::scheduling_pool::Pool::for_mode(
                    Some(&target.group),
                    g.store.8.simple_mode,
                ),
                target.platform,
                select_model,
                None,
            )
            .await;
            auth.finish(g).await?;
            return Err(if diagnosis.unsupported {
                Error::model_not_found(&target.model)
            } else {
                Error::new(503, "api_error", "Service temporarily unavailable")
                    .with_cooldown(&diagnosis, g)
            });
        };
        let body_model = mapped.to_string();
        if let Some(state @ (openai_ws::TokenState::Renew | openai_ws::TokenState::Expired)) =
            account.oauth
        {
            if refreshed.insert((account.id.clone(), account.credential_owner().1.to_vec())) {
                drop(account.scheduled_slot.take());
                auth.tx.rollback().await?;
                match openai_ws::resolve_bound_token(
                    &g.store,
                    &account,
                    &target.group,
                    &selected_group,
                    &auth.row.id,
                )
                .await
                {
                    Ok(()) => (),
                    Err(crate::proxies::Error::ProxyFailure(StatusCode::CONFLICT, _, _)) => (),
                    Err(crate::proxies::Error::ProxyFailure(StatusCode::BAD_GATEWAY, _, _))
                        if state == openai_ws::TokenState::Renew =>
                    {
                        ()
                    }
                    Err(_) => {
                        return Err(Error::new(
                            502,
                            "upstream_error",
                            "Failed to get access token",
                        ));
                    }
                }
                continue;
            }
            if state == openai_ws::TokenState::Expired || account.token.is_none() {
                excluded.push(account.id);
                auth.tx.rollback().await?;
                continue;
            }
        }
        // The fixed scheduler can return an acquired slot or a wait plan. Counting never queues.
        let lease = super::super::slots::AccountWait::new()
            .select_routed(g, &mut auth.tx, &mut account)
            .await?
            .ok();
        let lease = match lease {
            Some(lease) if !provider => {
                let lease = lease.openai_owner(&mut auth.tx, &auth.row.id).await?;
                if !account.preserve_session_binding
                    && let Some(session) = session
                {
                    session
                        .bind(g, &mut auth, &selected_group, &account.id, None)
                        .await?;
                }
                Some(lease)
            }
            other => other,
        };
        auth.finish(g).await?;
        return Ok((account, body_model, lease));
    }
}

pub(in crate::personal_keys::gateway) struct Request {
    pub headers: HeaderMap,
    pub bytes: Bytes,
    pub payload: Map<String, Value>,
    pub target: Target,
}

impl Request {
    pub(in crate::personal_keys::gateway) async fn forward(
        self,
        g: &Gateway,
        request_key: &RequestKey,
        slot: OwnedSemaphorePermit,
    ) -> Result<Response> {
        let Self {
            headers,
            bytes,
            payload,
            target,
        } = self;
        let source = payload
            .get("model")
            .and_then(Value::as_str)
            .ok_or_else(Error::storage)?;
        let session = (target.platform == "openai")
            .then(|| Session::from_request(g, &headers, std::str::from_utf8(&bytes).ok()?))
            .flatten();
        let (account, model, _lease) =
            selected(g, request_key, source, &target, session.as_ref()).await?;
        if dispatch::retired(&account.model) || dispatch::retired(&model) {
            return Err(Error::new(
                400,
                "invalid_request_error",
                "Requested model has been retired",
            ));
        }
        if account.platform != "openai" {
            access::selected_route(&account.id, account.platform, &target.model, None);
            let count = tokio::task::spawn_blocking(move || {
                let _slot = slot;
                local_count(&bytes, payload, &model)
            })
            .await
            .map_err(|_| Error::storage())??;
            return Ok(Json(json!({"input_tokens":count})).into_response());
        }
        access::selected(
            &account.id,
            account.platform,
            &target.model,
            &account.model,
            "/v1/responses/input_tokens",
        );
        let upstream_model = account.model.clone();
        let (request, slot) = tokio::task::spawn_blocking(move || {
            CountBody::prepare(&bytes, payload, &upstream_model, false).map(|b| (b, slot))
        })
        .await
        .map_err(|_| Error::storage())??;
        let failure = || Error::new(502, "upstream_error", "Upstream request failed");
        let destination = &account.destination;
        let addresses = destination.addresses().await.map_err(|_| failure())?;
        let client = g.dispatch.account_client(
            &account.id,
            account.proxy.as_ref(),
            &destination.url,
            addresses,
            Some(&g.store.8.openai_http2),
        )?;
        let mut out = HeaderMap::new();
        for name in [header::USER_AGENT, header::ACCEPT_LANGUAGE] {
            for value in headers.get_all(&name) {
                out.append(name.clone(), value.clone());
            }
        }
        out.insert(header::ACCEPT, "application/json".parse().unwrap());
        out.insert(header::CONTENT_TYPE, "application/json".parse().unwrap());
        out.insert(
            header::AUTHORIZATION,
            account.token.clone().ok_or_else(failure)?,
        );
        if account.oauth.is_none() {
            out.extend(account.overrides.clone());
        }
        let upstream = client
            .client
            .post(destination.url.clone())
            .headers(out)
            .body(serde_json::to_vec(&request)?)
            .build()
            .map_err(|_| failure())?;
        account.started(&g.ws.transient);
        let send = client.execute(&g.store, upstream);
        let timeout = g.store.8.stream_timing.response_header_timeout;
        let mut response = if timeout == 0 {
            send.await
        } else {
            tokio::time::timeout(Duration::from_secs(timeout), send)
                .await
                .map_err(|_| failure())?
        }
        .map_err(|_| failure())?;
        let status = response.status().as_u16();
        let (bytes, complete) = super::super::error_events::Provider::read_body(
            &mut response,
            g.store.8.response_read_limit(),
            Duration::from_secs(30),
        )
        .await;
        if !complete {
            return Err(Error::new(502, "upstream_error", "Failed to read response"));
        }
        let mut doc = serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null);
        if status >= 400 {
            let message = super::super::count::response::upstream_message(&bytes)
                .unwrap_or_default()
                .to_lowercase();
            let unsupported =
                status == 404 && message.contains("input_tokens") && message.contains("not found");
            if account.oauth.is_some()
                && oauth_fallback(status, &bytes, &doc, &message, unsupported)
            {
                let count = tokio::task::spawn_blocking(move || {
                    let _slot = slot;
                    request.estimate()
                })
                .await
                .map_err(|_| Error::storage())?;
                return Ok(Json(json!({"input_tokens":count})).into_response());
            }
            if let Some(e) = doc.get_mut("error").and_then(Value::as_object_mut)
                && e.get("plan_type")
                    .and_then(Value::as_str)
                    .is_some_and(|s| s.contains(request_key.key.as_str()))
            {
                e.remove("plan_type");
            }
            signals::Signals::new(&bytes, &doc)
                .observe(g, &account, status, response.headers())
                .await?;
            if unsupported {
                return Err(Error::new(
                    404,
                    "not_found_error",
                    "Token counting is not supported by upstream",
                )
                .with_upstream_status(status));
            }
            let message = match status {
                429 => "Rate limit exceeded",
                500 | 502 | 503 | 504 | 529 => "Upstream service temporarily unavailable",
                _ => "Upstream request failed",
            };
            return Err(Error::new(status, "upstream_error", message).with_upstream_status(status));
        }
        let Some(value) = doc.get("input_tokens") else {
            return Err(Error::new(
                502,
                "upstream_error",
                "Upstream response missing input_tokens",
            ));
        };
        let count = value
            .as_i64()
            .or_else(|| value.as_u64().map(|v| v as i64))
            .or_else(|| value.as_f64().map(|v| v as i64))
            .or_else(|| value.as_str()?.parse().ok())
            .unwrap_or(i64::from(value == true));
        Ok(Json(json!({"input_tokens":count})).into_response())
    }
}

fn oauth_fallback(status: u16, raw: &[u8], doc: &Value, message: &str, unsupported: bool) -> bool {
    if !matches!(status, 401 | 403 | 404) {
        return false;
    }
    let body = String::from_utf8_lossy(raw).to_ascii_lowercase();
    unsupported
        || crate::accounts::openai_health::error_code(doc)
            .is_some_and(|s| s.eq_ignore_ascii_case("missing_scope"))
        || [
            "api.responses.write",
            "missing scopes",
            "insufficient_scope",
        ]
        .iter()
        .any(|s| body.contains(s))
        || status == 403
            && ["<!doctype html", "<html"]
                .iter()
                .any(|p| body.trim_start().starts_with(p))
        || message.contains("input_tokens")
            && ["not found", "not supported", "unsupported"]
                .iter()
                .any(|s| message.contains(s))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn oauth_estimates_only_on_endpoint_or_scope_failures() {
        let missing = json!({"error":{"code":"missing_scope"}});
        assert!(oauth_fallback(401, b"", &missing, "", false));
        assert!(oauth_fallback(
            403,
            b"  <!DOCTYPE HTML>",
            &Value::Null,
            "",
            false
        ));
        assert!(oauth_fallback(
            404,
            b"",
            &Value::Null,
            "endpoint input_tokens not supported",
            false
        ));
        assert!(!oauth_fallback(429, b"missing scopes", &missing, "", false));
        assert!(!oauth_fallback(
            403,
            b"",
            &Value::Null,
            "access denied",
            false
        ));
        assert!(!oauth_fallback(
            404,
            b"",
            &Value::Null,
            "model not found",
            false
        ));
    }
}
