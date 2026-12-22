use super::{
    billing::{Job, Pricing},
    content::{self, Resource},
    *,
};
use crate::accounts::openai_ws::{self, MediaTarget, Target, TokenState, Transport};
use axum::extract::Path;

const STATUS: &str = "/v1/videos/{request_id}";
const CONTENT: &str = "/v1/videos/{request_id}/content";
pub(super) fn missing() -> Error {
    Error::new(404, "not_found_error", "Video request not found")
}

pub(in crate::personal_keys::gateway) async fn status(
    State(g): State<Gateway>,
    Path(task): Path<String>,
    req: Request,
) -> Response {
    ingress(g, task, req, STATUS).await
}
pub(in crate::personal_keys::gateway) async fn download(
    State(g): State<Gateway>,
    Path(task): Path<String>,
    req: Request,
) -> Response {
    ingress(g, task, req, CONTENT).await
}
async fn ingress(g: Gateway, task: String, req: Request, endpoint: &'static str) -> Response {
    let mut attempt = None;
    match process(&g, task, req, endpoint, &mut attempt).await {
        Ok(resp) => resp,
        Err(e) => {
            if let Some(observer) = attempt {
                observer.failed(&g.store, &e).await;
            }
            crate::personal_keys::gateway::responses_ws::http::reply(e)
        }
    }
}
async fn process(
    g: &Gateway,
    task: String,
    req: Request,
    endpoint: &'static str,
    attempt: &mut Option<Attempt>,
) -> Result<Response> {
    let (parts, _) = req.into_parts();
    let usage_endpoint = match parts
        .uri
        .path()
        .trim_start_matches("/v1")
        .strip_prefix("/videos/")
        .and_then(|p| p.split_once('/'))
        .map(|(head, _)| head)
    {
        Some("generations") => "/v1/videos/generations",
        Some("edits") => "/v1/videos/edits",
        Some("extensions") => "/v1/videos/extensions",
        _ => "/v1/videos",
    };
    let (key, peer, auth) = g
        .authenticate(
            &parts,
            !g.store.8.simple_mode,
            Some((attempt, LogEndpoint::Media(endpoint))),
        )
        .await?;
    if task.trim().is_empty() {
        return Err(invalid("request_id is required"));
    }
    if !matches!(auth.row.group_platform.as_deref(), Some("grok")) {
        return Err(unsupported());
    }
    let owner = auth.row.user_id.clone();
    let key_id = auth.row.id.clone();
    let initial_group = auth.row.group_id.clone();
    let cap = auth.row.owner_concurrency;
    auth.finish(g).await?;
    let permit = g.openai
        .dispatch
        .slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| grok_unavailable())?;
    let user_slot = slots::user(g, &owner, &key_id, cap).await?;
    let mut wait = slots::AccountWait::new();
    let mut renewed = std::collections::HashSet::new();
    let mut rpm_counted = false;
    let (account, pricing, account_slot) = loop {
        let auth = usage::authorize(g, key, peer, !g.store.8.simple_mode, true).await?;
        if auth.row.user_id != owner || auth.row.id != key_id || auth.row.group_id != initial_group
        {
            return Err(Error::new(
                409,
                "request_conflict",
                "API key routing changed during admission",
            ));
        }
        if !matches!(auth.row.group_platform.as_deref(), Some("grok")) {
            return Err(unsupported());
        }
        let Some(mut auth) =
            eligibility::before_selection_for_mode(g, auth, "grok", !rpm_counted).await?
        else {
            rpm_counted = true;
            continue;
        };
        let job = Job::find(g, &mut auth, &task).await?;
        let group = initial_group.as_deref().ok_or_else(missing)?;
        let mut selected = None;
        for candidate in ranked::candidates(&mut auth, "grok").await? {
            let pool = crate::accounts::scheduling_pool::Pool::for_mode(
                Some(&candidate.id),
                g.store.8.simple_mode,
            );
            let target = Target {
                oauth_only: false,
                require_privacy: false,
                image: Some(MediaTarget::VideoLookup(&task)),
                standalone: None,
                profit_gate: None,
                count_tokens: false,
                platform: "grok",
                channel: &Default::default(),
                scheduling: None,
                held_slot: None,
                session_preference: None,
                connected_account: Some(&job.account_id),
                model: &job.upstream_model,
                owner_alias: None,
                http_selection_model: None,
                messages_default_model: None,
                channel_billing_model: None,
                require_forwarding: false,
                use_result_price: false,
                priced_model: None,
                group_forwarded: false,
                chat: false,
                messages_ingress: false,
                responses_bridge: false,
                compact: false,
            };
            crate::accounts::scheduling_threshold::apply_to_pool(
                &mut auth.tx,
                &g.store,
                &pool,
                "grok",
                auth.now,
            )
            .await
            .map_err(|_| Error::storage())?;
            let (account, _) = openai_ws::select(
                &mut auth.tx,
                &g.store,
                &pool,
                target,
                Transport::Http(g.openai.ws.config.http_origin(), &[]),
                &g.openai.ws.transient,
            )
            .await?;
            if let Some(account) = account {
                selected = Some((account, candidate.id));
                break;
            }
        }
        let (account, selected_group) = selected.ok_or_else(missing)?;
        if account.echoes_credential(&task) || task.contains(key) {
            return Err(missing());
        }
        if let Some(state) = account.oauth
            && state != TokenState::Ready
        {
            if renewed.insert(account.credential_owner().1.to_vec()) {
                auth.tx.rollback().await?;
                match openai_ws::resolve_bound_token(
                    &g.store,
                    &account,
                    group,
                    &selected_group,
                    &key_id,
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
                    Err(_) => return Err(content::failure()),
                }
                continue;
            }
            if state == TokenState::Expired || account.token.is_none() {
                return Err(missing());
            }
        }
        match wait.select(g, &mut auth.tx, &account.id).await? {
            Ok(slot) => {
                let pricing = Pricing::snapshot(g, &mut auth, job, &account).await?;
                auth.finish(g).await?;
                break (account, pricing, slot);
            }
            Err(limit) => {
                auth.tx.rollback().await?;
                wait.wait(g, &account.id, limit, false).await?;
            }
        }
    };
    let observer = attempt.as_mut().ok_or_else(Error::storage)?;
    observer.identify(&account.model, false);
    observer.http_platform = Some("grok".into());
    crate::settings::ops::system_logs::access::selected(
        &account.id,
        account.platform,
        &account.model,
        &account.model,
        endpoint,
    );
    let mut resp = Resource::Status
        .fetch(g, &account, key, None, observer)
        .await?;
    let raw = content::read_status(g, &mut resp).await?;
    let mut doc: Value = serde_json::from_slice(&raw).unwrap_or_default();
    // The status object may be forwarded or may supply a signed URL. Reject
    // reflected secrets before either can leave the authenticated hop.
    let text = String::from_utf8_lossy(&raw);
    if account.echoes_credential(&text) || text.contains(key) {
        return Err(content::failure());
    }
    if let Some(url) = doc["video"]["url"].as_str() {
        let decoded = percent_encoding::percent_decode_str(url).decode_utf8_lossy();
        if account.echoes_credential(&decoded) || decoded.contains(key) {
            return Err(content::failure());
        }
    }
    if endpoint == CONTENT {
        let resource = match content::signed_url(&doc, &task)? {
            Some(url) => Resource::Signed(url),
            None => Resource::Relay,
        };
        let resp = resource
            .fetch(g, &account, key, parts.headers.get(header::RANGE), observer)
            .await?;
        let done = content::Completion {
            g: g.clone(),
            pricing,
            doc,
            task,
            endpoint: usage_endpoint,
        };
        return content::stream(resp, &account, key, done, (permit, user_slot, account_slot)).await;
    }
    pricing.complete(g, &task, &doc, usage_endpoint).await?;
    let path = content::proxy_path(parts.uri.path().starts_with("/v1/"), &task);
    let bytes = if content::rewrite(&mut doc, &task, &path) {
        serde_json::to_vec(&doc)?.into()
    } else {
        raw
    };
    let mut headers = crate::personal_keys::gateway::responses_ws::http::response_headers(
        resp.headers(),
        &g.store.8.response_headers,
        &account,
    );
    headers.remove(header::CONTENT_LENGTH);
    headers
        .entry(header::CONTENT_TYPE)
        .or_insert(header::HeaderValue::from_static("application/json"));
    Ok((resp.status(), headers, bytes).into_response())
}
