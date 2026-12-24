//! Retry a definitive upstream rejection under the original idempotency key.
use super::{repo::Receipt, *};
use crate::{load::Lease, personal_keys::gateway::responses_ws::http::rejection::Rejection};
use gateway_core::engine::{self, Action, Execution, Failure, Outcome};
use std::{net::IpAddr, sync::Arc};

pub(super) struct Call {
    pub principal: super::super::ingress::ModerationPrincipal,
    pub key: zeroize::Zeroizing<String>,
    pub peer: Option<IpAddr>,
    pub identity: Option<String>,
    pub session: Option<super::super::openai_session::Session>,
    pub request: ImageRequest,
    pub headers: axum::http::HeaderMap,
    pub digest: Vec<u8>,
}
struct Selected {
    account: Account,
    slot: Lease,
    receipt: Admission,
}
#[derive(Clone)]
pub(super) enum Admission {
    Image(Arc<Receipt>),
    Video(Arc<video::Draft>),
}
impl Admission {
    pub(super) async fn discard(&self, g: &Gateway) -> Result<()> {
        self.discard_on(&mut *g.store.0.acquire().await?).await
    }
    async fn discard_on(&self, db: &mut sqlx::SqliteConnection) -> Result<()> {
        match self {
            Self::Image(r) => r.discard_on(db).await,
            Self::Video(r) => r.discard_on(db).await,
        }
    }
}
pub(super) enum Reply {
    Complete(Response),
    Stream(Response),
    Rejected(Rejection),
}

impl Call {
    async fn prepare(
        &self,
        g: &Gateway,
        excluded: &[String],
        previous: Option<&Admission>,
        retry_account: Option<&str>,
        routing: &mut ImageRouting,
    ) -> Result<Selected> {
        use crate::accounts::openai_ws::{TokenState, resolve_bound_token};
        let mut wait = slots::AccountWait::new();
        wait.deadline = routing.deadline;
        let mut excluded = excluded.to_vec();
        let mut renewed = std::collections::HashSet::new();
        let mut probed = std::collections::HashSet::new();
        let mut count_request = previous.is_none();
        loop {
            let mut auth =
                usage::authorize(g, &self.key, self.peer, !g.store.8.simple_mode, true).await?;
            if !self.principal.matches_binding(&auth.row) {
                return Err(Error::new(
                    409,
                    "request_conflict",
                    "API key routing changed during admission",
                ));
            }
            let route = repo::route(g, &mut auth, &self.request).await?;
            let checked =
                eligibility::before_selection_for_mode(g, auth, route.provider, count_request)
                    .await?;
            count_request = false;
            let Some(mut auth) = checked else { continue };
            if let Some(receipt) = previous {
                receipt.discard_on(&mut auth.tx).await?;
            }
            let (mut account, mapped, candidate) = repo::select(
                g,
                &mut auth,
                self,
                route,
                &excluded,
                retry_account,
                wait.held_id(),
            )
            .await?;
            let snapshot = gateway_core::engine::RouteSnapshot {
                key: auth.row.id.clone(),
                primary_group: auth.row.group_id.clone(),
                ordered_groups: auth.row.ordered_groups.clone(),
                routed_model: self.request.model.clone(),
                selection_model: mapped.clone(),
                upstream_model: mapped.clone(),
            };
            if !snapshot.matches_or_freeze(&mut routing.snapshot) {
                return Err(Error::new(
                    409,
                    "request_conflict",
                    "Image routing changed during the request",
                ));
            }
            if let Some(state) = account.oauth
                && state != TokenState::Ready
            {
                if renewed.insert((account.id.clone(), account.credential_owner().1.to_vec())) {
                    drop(account.scheduled_slot.take());
                    let group = auth.row.group_id.as_deref().ok_or_else(platform_error)?;
                    auth.tx.rollback().await?;
                    match resolve_bound_token(
                        &g.store,
                        &account,
                        group,
                        &candidate.id,
                        &self.principal.key,
                    )
                    .await
                    {
                        Ok(()) => (),
                        Err(crate::proxies::Error::ProxyFailure(status, _, _))
                            if status == axum::http::StatusCode::CONFLICT
                                || state == TokenState::Renew
                                    && status == axum::http::StatusCode::BAD_GATEWAY =>
                        {
                            ()
                        }
                        Err(_) => return Err(Error::storage()),
                    }
                    continue;
                }
                if state == TokenState::Expired || account.token.is_none() {
                    excluded.push(account.id.clone());
                    auth.tx.rollback().await?;
                    continue;
                }
            }
            if account.grok_image_probe {
                let group = auth.row.group_id.clone().ok_or_else(platform_error)?;
                auth.tx.rollback().await?;
                if !probed.insert((account.id.clone(), account.credential_tag.clone())) {
                    excluded.push(account.id);
                } else {
                    if probed.len() > g.store.8.max_account_switches() + 1 {
                        return Err(grok_unavailable());
                    }
                    // Partial billing observations may determine eligibility after a probe error.
                    let _ = crate::accounts::grok_quota::billing::probe_media(
                        &g.store,
                        &account,
                        &group,
                        &candidate.id,
                        &self.principal.key,
                    )
                    .await;
                }
                continue;
            }
            match wait.select_routed(g, &mut auth.tx, &mut account).await? {
                Ok(slot) => {
                    routing.deadline = wait.deadline;
                    let slot = if account.platform == "openai" {
                        slot.openai_owner(&mut auth.tx, &auth.row.id).await?
                    } else {
                        slot
                    };
                    if account.platform == "openai"
                        && !account.preserve_session_binding
                        && let Some(session) = &self.session
                    {
                        session
                            .bind(g, &mut auth, &candidate.id, &account.id, None)
                            .await?;
                    }
                    let receipt = if let Some(video) = &self.request.video {
                        Admission::Video(Arc::new(
                            video::Draft::reserve(g, &mut auth, self, &account, &mapped, video)
                                .await?,
                        ))
                    } else {
                        Admission::Image(Arc::new(
                            repo::reserve(g, &mut auth, self, &account, &mapped, candidate).await?,
                        ))
                    };
                    auth.finish(g).await?;
                    return Ok(Selected {
                        account,
                        slot,
                        receipt,
                    });
                }
                Err(limit) => {
                    auth.tx.rollback().await?;
                    wait.wait(g, &account.id, limit, account.session_bound)
                        .await?;
                }
            }
        }
    }

    pub(super) async fn run(
        &self,
        g: &Gateway,
        watcher: tokio::sync::watch::Sender<()>,
        slots: impl Send + Sync + 'static,
        observer: &mut Attempt,
        admitted: Option<tokio::sync::oneshot::Sender<tokio::time::Instant>>,
    ) -> Result<Response> {
        let mut routing = ImageRouting::default();
        let selected = self.prepare(g, &[], None, None, &mut routing).await?;
        if watcher.is_closed() {
            selected.receipt.discard(g).await?;
            return Err(Error::new(499, "api_error", "Client disconnected"));
        }
        if let Some(admitted) = admitted {
            let _ = admitted.send(tokio::time::Instant::now());
        }
        let provider = OpenAiImages {
            gateway: g,
            call: self,
            watcher,
            slots: Arc::new(slots),
            observer,
            routing,
        };
        engine::execute(&g.store.gateway_policy(), provider, selected).await
    }
}

struct OpenAiImages<'a, S> {
    gateway: &'a Gateway,
    call: &'a Call,
    watcher: tokio::sync::watch::Sender<()>,
    slots: Arc<S>,
    observer: &'a mut Attempt,
    routing: ImageRouting,
}

#[derive(Default)]
struct ImageRouting {
    snapshot: Option<gateway_core::engine::RouteSnapshot>,
    deadline: Option<tokio::time::Instant>,
}

impl<S: Send + Sync + 'static> engine::Provider for OpenAiImages<'_, S> {
    type Dispatch = Selected;
    type Response = Response;
    type Rejection = (Admission, Error);
    type Error = Error;

    async fn attempt(
        &mut self,
        selected: Selected,
        last: Option<u16>,
    ) -> Result<Outcome<Response, Self::Rejection>> {
        let g = self.gateway;
        let observer = &mut *self.observer;
        let slots = &self.slots;
        let watcher = &self.watcher;
        let Selected {
            account,
            slot,
            receipt,
        } = selected;
        let id = account.id.clone();
        observer.http_platform = Some(account.platform.into());
        crate::settings::ops::system_logs::access::selected(
            &id,
            account.platform,
            &self.call.request.model,
            &account.model,
            if account.oauth.is_some() && account.platform == "openai" {
                self.call.request.endpoint.codex_path()
            } else {
                self.call.request.media_path()
            },
        );
        crate::settings::ops::system_logs::access::timings::begin_forward();
        let metric = g.realtime.begin();
        let sending = forward(
            g,
            account,
            receipt.clone(),
            self.call,
            watcher,
            observer,
            (slots.clone(), slot),
        );
        let reply = match &receipt {
            Admission::Image(_) => sending.await,
            Admission::Video(draft) => draft.forward(g, sending).await,
        };
        metric.finish(matches!(&reply, Ok(Reply::Complete(_) | Reply::Stream(_))));
        if !matches!(&reply, Ok(Reply::Stream(_))) {
            crate::settings::ops::system_logs::access::timings::forward_finished(false);
        }
        let reply = reply?;
        let rejection = match reply {
            Reply::Complete(response) | Reply::Stream(response) => {
                if let Some(status) = last {
                    observer
                        .recovered(&g.store, response.status().as_u16(), status)
                        .await;
                }
                return Ok(Outcome::Complete(response));
            }
            Reply::Rejected(r) => r,
        };

        let failure = Failure {
            account: id,
            status: rejection.error.upstream_status(),
            advice: rejection.error.6,
            same_account: rejection.same_account,
            replay_safe: rejection.switch && !watcher.is_closed(),
            delivered: false,
            may_rotate: true,
        };
        Ok(Outcome::Rejected(failure, (receipt, rejection.error)))
    }

    async fn replace(
        &mut self,
        (receipt, error): Self::Rejection,
        failure: Failure,
        action: Action,
        execution: &mut Execution,
    ) -> Result<Selected> {
        let g = self.gateway;
        let mut retry_same = match action {
            Action::Return => {
                receipt.discard(g).await?;
                return Err(error);
            }
            Action::Wait(delay) => {
                tokio::select! {
                    _ = self.watcher.closed() => {
                        receipt.discard(g).await?;
                        return Err(error);
                    }
                    _ = tokio::time::sleep(delay) => ()
                }
                true
            }
            Action::Rotate => false,
        };
        loop {
            if self.watcher.is_closed() {
                receipt.discard(g).await?;
                return Err(error);
            }
            if !retry_same {
                self.observer.observe_switch();
            }
            let next = self
                .call
                .prepare(
                    g,
                    execution.excluded(),
                    Some(&receipt),
                    retry_same.then_some(failure.account.as_str()),
                    &mut self.routing,
                )
                .await;
            match next {
                Ok(next) if !self.watcher.is_closed() => return Ok(next),
                Ok(next) => {
                    next.receipt.discard(g).await?;
                    return Err(error);
                }
                Err(e) if e.0 == 503 && e.no_image_accounts() => {
                    // A revoked account may disappear while the same-account delay elapses.
                    if retry_same && execution.unavailable(&g.store.gateway_policy(), &failure) {
                        retry_same = false;
                        continue;
                    }
                    receipt.discard(g).await?;
                    return Err(error);
                }
                Err(e) => {
                    receipt.discard(g).await?;
                    return Err(e);
                }
            }
        }
    }
}
