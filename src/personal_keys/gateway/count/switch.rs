use super::{
    Error, Gateway, Outbound, Plan, Result, build_outbound, plan_with_slot, usage, warmup,
};
use crate::personal_keys::gateway::messages::{self, Claim};
use axum::{body::Bytes, http::HeaderMap, response::Response};
use serde_json::{Map, Value};
use tokio::sync::oneshot;

pub(in crate::personal_keys::gateway) struct Original {
    pub(super) client_lifetime: tokio::sync::watch::Sender<()>,
    pub(super) user_message: bool,
    pub(super) session_tag: Option<Vec<u8>>,
    pub(super) platform: super::MessagesPlatform,
    pub headers: HeaderMap,
    pub bytes: Bytes,
    pub client: super::RequestKey,
    pub cli: bool,
    pub pricing_at: chrono::DateTime<chrono::Utc>,
}

enum Next {
    Forward(Box<Plan>, Outbound, Claim),
    Local(Response),
}

#[derive(Default)]
struct Retries {
    excluded: Vec<String>,
    same_account: std::collections::BTreeMap<String, u8>,
    switches: usize,
}

fn disconnected() -> Error {
    Error::new(499, "api_error", "Client disconnected")
}

async fn delay(
    sender: &mut oneshot::Sender<Response>,
    duration: std::time::Duration,
) -> Result<()> {
    tokio::select! {
        biased;
        _ = sender.closed() => Err(disconnected()),
        _ = tokio::time::sleep(duration) => Ok(()),
    }
}

impl Retries {
    async fn advance(
        &mut self,
        g: &Gateway,
        route: &crate::accounts::dispatch::Route,
        error: Error,
        sender: &mut oneshot::Sender<Response>,
        observer: Option<&super::super::error_events::Attempt>,
    ) -> Result<Option<Error>> {
        if sender.is_closed() {
            return Err(disconnected());
        }
        if let Some(limit) = error.pool_retries() {
            let used = self
                .same_account
                .entry(route.account_id.clone())
                .or_default();
            if *used < limit {
                *used += 1;
                delay(sender, std::time::Duration::from_millis(500)).await?;
                // Pool retries leave selection open, including the previous account.
                return Ok((!self.excluded.is_empty()).then_some(error));
            }
            crate::accounts::dispatch::pool::exhausted(&g.store, route, error.upstream_status())
                .await
                .map_err(|_| Error::storage())?;
        }
        if self.switches >= g.store.8.max_account_switches() {
            return Err(error);
        }
        if let Some(observer) = observer {
            observer.observe_switch();
        }
        self.excluded.push(route.account_id.clone());
        self.switches += 1;
        Ok(Some(error))
    }
}

impl Original {
    pub(in crate::personal_keys::gateway) async fn credit_route(
        &self,
        g: &Gateway,
        auth: &mut usage::Authorized,
        route: &crate::accounts::dispatch::Route,
        claim: &Claim,
    ) -> Result<Option<Box<Plan>>> {
        let super::MessagesPlatform::Antigravity { target, oauth_mode } = &self.platform else {
            return Ok(None);
        };
        #[derive(serde::Deserialize)]
        struct Model {
            model: String,
        }
        let inbound: Model = serde_json::from_slice(&self.bytes)?;
        let mut pricing = super::MessagesPricing::at(self.pricing_at, g.zone);
        pricing.requested_model = inbound.model.clone();
        let mut rejection = None;
        let retry = super::antigravity::AccountRetry {
            previous_account: &route.account_id,
            excluded: &[],
            claim,
            last_rejection: &mut rejection,
            same_account_only: true,
        };
        let selected = super::antigravity::messages_plan(
            g,
            auth,
            &inbound.model,
            target.as_ref(),
            self.cli,
            *oauth_mode,
            false,
            false,
            &mut pricing,
            Some(retry),
            Some(&route.account_id),
        )
        .await;
        match selected {
            Err(e) if matches!((e.0, e.1), (503, "api_error") | (404, "model_not_found")) => {
                Ok(None)
            }
            Err(e) => Err(e),
            Ok(super::Selection::Ready(p))
                if p.route.credential_tag == route.credential_tag
                    && p.route.model == route.model
                    && p.route.antigravity_model == route.antigravity_model
                    && p.route.proxy.as_ref().map(|p| &p.id)
                        == route.proxy.as_ref().map(|p| &p.id) =>
            {
                Ok(Some(p))
            }
            _ => Ok(None),
        }
    }

    pub(super) async fn forward(
        &self,
        g: &Gateway,
        mut selected: Plan,
        mut outbound: Outbound,
        mut claim: Claim,
        sender: oneshot::Sender<Response>,
        observer: Option<&super::super::error_events::Attempt>,
        mut pricing: super::MessagesPricing,
    ) -> Result<(Response, Option<u16>)> {
        let mut head = Some(sender);
        let mut retries = Retries::default();
        let mut last = None;
        loop {
            let outcome = {
                let _load = selected.account_slot.take();
                let lease = if self.user_message && selected.route.direct_oauth.is_some() {
                    let sender = head.as_mut().ok_or_else(disconnected)?;
                    tokio::select! {
                        biased;
                        _ = sender.closed() => {
                            claim.discard_rejected(&g.store).await?;
                            return Err(disconnected());
                        }
                        lease = super::super::slots::stream::ping_while(super::queue::wait(g, &selected.route)) => lease,
                    }
                } else {
                    None
                };
                let exchange = async {
                    if outbound.web_search {
                        messages::web_search::forward(
                            g,
                            &selected,
                            &outbound.payload,
                            &claim,
                            &mut head,
                        )
                        .await
                    } else {
                        messages::forward(
                            g,
                            &selected,
                            outbound.headers,
                            outbound.payload,
                            &mut claim,
                            &mut head,
                            self,
                            lease.as_ref(),
                        )
                        .await
                    }
                };
                tokio::pin!(exchange);
                if let Some(lease) = &lease {
                    tokio::select! {
                        result = &mut exchange => result,
                        _ = self.client_lifetime.closed() => {
                            lease.release();
                            exchange.await
                        }
                    }
                } else {
                    exchange.await
                }
            };
            if outcome.is_err()
                && let Some(binding) = &selected.route.session_binding
            {
                binding.release_unserved(&g.store, &claim.id).await?;
            }
            if let (Some(observer), Err(error)) = (observer, &outcome) {
                observer.observe_rejection(
                    error,
                    &selected.route.account_id,
                    observer.http_platform.as_deref().unwrap_or("anthropic"),
                    selected.route.proxy.as_ref(),
                    selected.route.passthrough,
                    None,
                );
            }
            let rejection = match outcome {
                Ok((response, retried)) => return Ok((response, retried.or(last))),
                Err(e) if e.retry_before_output() => e,
                Err(e) => return Err(e.after_retry(last)),
            };
            last = rejection.upstream_status();
            let next = async {
                let sender = head.as_mut().ok_or_else(disconnected)?;
                let error = retries
                    .advance(g, &selected.route, rejection, sender, observer)
                    .await?;
                let next = self
                    .next(
                        g,
                        &retries.excluded,
                        &selected.route.account_id,
                        &claim,
                        error,
                        sender,
                        &mut pricing,
                    )
                    .await;
                match next {
                    Err(e) if e.retry_before_output() && e.upstream_status() == Some(503) => {
                        delay(sender, std::time::Duration::from_secs(2)).await?;
                        retries.excluded.clear();
                        self.next(
                            g,
                            &[],
                            &selected.route.account_id,
                            &claim,
                            None,
                            sender,
                            &mut pricing,
                        )
                        .await
                    }
                    other => other,
                }
            }
            .await;
            match next {
                Ok(Next::Forward(p, o, c)) => {
                    selected = *p;
                    outbound = o;
                    claim = c;
                    if head.as_ref().is_none_or(|s| s.is_closed()) {
                        claim.discard_rejected(&g.store).await?;
                        return Err(disconnected());
                    }
                }
                Ok(Next::Local(response)) => {
                    claim.discard_rejected(&g.store).await?;
                    return Ok((response, last));
                }
                Err(error) => {
                    claim.discard_rejected(&g.store).await?;
                    return Err(error);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn next(
        &self,
        g: &Gateway,
        excluded: &[String],
        previous_account: &str,
        claim: &Claim,
        mut rejection: Option<Error>,
        sender: &mut oneshot::Sender<Response>,
        pricing: &mut super::MessagesPricing,
    ) -> Result<Next> {
        let payload: Map<String, Value> = serde_json::from_slice(&self.bytes)?;
        let model = payload["model"].as_str().ok_or_else(Error::storage)?;
        let (selected, mut auth) = plan_with_slot(
            g,
            &self.client,
            &self.bytes,
            &payload,
            true,
            self.cli,
            &self.platform,
            self.session_tag.as_deref(),
            pricing,
            Some(super::RetrySelection {
                previous_account,
                excluded,
                claim,
                last_rejection: &mut rejection,
                sender,
            }),
        )
        .await?;
        if let Some(reply) = warmup(&selected, &self.bytes, &payload, model, self.cli) {
            auth.finish(g).await?;
            return Ok(Next::Local(reply));
        }
        let outbound = build_outbound(&selected, &mut auth, &self.headers, payload, true).await?;
        let replacement = messages::prepare(
            g,
            &mut auth,
            &selected,
            &self.headers,
            &outbound,
            self.bytes.len(),
            pricing,
            Some(claim),
        )
        .await?;
        auth.finish(g).await?;
        Ok(Next::Forward(Box::new(selected), outbound, replacement))
    }
}
