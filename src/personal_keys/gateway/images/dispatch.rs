//! Retry a definitive upstream rejection under the original idempotency key.
use super::{repo::Receipt, *};
use crate::{load::Lease, personal_keys::gateway::responses_ws::http::rejection::Rejection};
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
        deadline: &mut Option<tokio::time::Instant>,
    ) -> Result<Selected> {
        use crate::accounts::openai_ws::{TokenState, resolve_bound_token};
        let mut wait = slots::AccountWait::new();
        wait.deadline = *deadline;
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
                    *deadline = wait.deadline;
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
        let mut deadline = None;
        let mut selected = self.prepare(g, &[], None, None, &mut deadline).await?;
        if watcher.is_closed() {
            selected.receipt.discard(g).await?;
            return Err(Error::new(499, "api_error", "Client disconnected"));
        }
        if let Some(admitted) = admitted {
            let _ = admitted.send(tokio::time::Instant::now());
        }
        let slots = Arc::new(slots);
        let mut excluded = Vec::new();
        use super::super::recovery::{Action, Budget};
        let mut budget = Budget::default();
        let mut last = None;
        loop {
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
                &self.request.model,
                &account.model,
                if account.oauth.is_some() && account.platform == "openai" {
                    self.request.endpoint.codex_path()
                } else {
                    self.request.media_path()
                },
            );
            crate::settings::ops::system_logs::access::timings::begin_forward();
            let metric = g.realtime.begin();
            let sending = forward(
                g,
                account,
                receipt.clone(),
                self,
                &watcher,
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
                    return Ok(response);
                }
                Reply::Rejected(r) => r,
            };
            if !rejection.switch || watcher.is_closed() {
                receipt.discard(g).await?;
                return Err(rejection.error);
            }
            let mut retry_same = match budget.next(
                &g.store.8.openai_gateway,
                &id,
                rejection.error.6,
                rejection.same_account,
            ) {
                Action::Return => {
                    receipt.discard(g).await?;
                    return Err(rejection.error);
                }
                Action::Wait(delay) => {
                    tokio::select! {
                        _=watcher.closed()=>{receipt.discard(g).await?;return Err(rejection.error);}
                        _=tokio::time::sleep(delay)=>()
                    }
                    true
                }
                Action::Rotate => false,
            };
            last = rejection.error.upstream_status();
            // A definitively rejected receipt remains visible until the replacement
            // commits. Account revocation during a same-account delay falls back
            // to the normal switch budget.
            let next = loop {
                if watcher.is_closed() {
                    receipt.discard(g).await?;
                    return Err(rejection.error);
                }
                if !retry_same {
                    if excluded.len() >= 31 {
                        receipt.discard(g).await?;
                        return Err(rejection.error);
                    }
                    excluded.push(id.clone());
                    observer.observe_switch();
                }
                let next = self
                    .prepare(
                        g,
                        &excluded,
                        Some(&receipt),
                        retry_same.then_some(id.as_str()),
                        &mut deadline,
                    )
                    .await;
                if retry_same && matches!(&next,Err(e) if e.0==503 && e.no_image_accounts()) {
                    if !matches!(
                        budget.next(&g.store.8.openai_gateway, &id, Default::default(), 0),
                        Action::Rotate
                    ) {
                        receipt.discard(g).await?;
                        return Err(rejection.error);
                    }
                    retry_same = false;
                    continue;
                }
                break next;
            };
            match next {
                Ok(next) if !watcher.is_closed() => selected = next,
                Ok(next) => {
                    next.receipt.discard(g).await?;
                    return Err(rejection.error);
                }
                Err(e) => {
                    receipt.discard(g).await?;
                    return Err(if e.0 == 503 && e.no_image_accounts() {
                        rejection.error
                    } else {
                        e
                    });
                }
            }
        }
    }
}
