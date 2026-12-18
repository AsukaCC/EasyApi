//! Admission for the OpenAI Live WebRTC offer, shared by both downstream paths.
#[cfg(feature = "legacy-postgres")]
mod billing_archive;
pub(super) mod control;
mod identity;
mod origins;
pub(super) use origins::Origins;
#[cfg(feature = "legacy-postgres")]
mod price_preview;
mod request;
mod source_controller;

use super::{
    Error, Gateway, Result, eligibility,
    error_events::{Attempt, Endpoint},
    images,
    ingress::ModerationPrincipal,
    responses_ws, usage,
};
use axum::{
    extract::{Request, State},
    http::header,
    response::Response,
};
use serde_json::Value;

pub(super) const CREATE: &str = "/v1/live";
pub(super) const DIRECT_CREATE: &str = "/backend-api/codex/realtime/calls";

fn disabled() -> Error {
    Error::new(
        403,
        "permission_error",
        "Live is not enabled for this group",
    )
}

fn enabled(row: &usage::Record) -> Result<()> {
    if row.group_platform.as_deref() != Some("openai") {
        return Err(Error::new(
            404,
            "not_found_error",
            "Live is not supported for this platform",
        ));
    }
    let config: Value =
        serde_json::from_str(row.group_config.as_deref().ok_or_else(Error::storage)?)?;
    if config["allow_live"] != true {
        return Err(disabled());
    }
    Ok(())
}

// Successful API-key middleware records last use even when the Live handler
// rejects the group. Keep the authorization snapshot for sideband ownership.
async fn admit_sideband(g: &Gateway, auth: usage::Authorized) -> Result<usage::Authorized> {
    let access = if auth.row.group_platform.as_deref() != Some("openai") {
        Err(disabled())
    } else {
        enabled(&auth.row)
    };
    if let Err(error) = access {
        auth.finish(g).await?;
        return Err(error);
    }
    Ok(auth)
}

pub(super) async fn create(State(g): State<Gateway>, req: Request) -> Response {
    let mut attempt = None;
    match admit(&g, req, &mut attempt).await {
        Ok(response) => response,
        Err(error) => {
            if let Some(a) = attempt {
                a.failed(&g.store, &error).await;
            }
            responses_ws::http::reply(error)
        }
    }
}

async fn admit(g: &Gateway, req: Request, attempt: &mut Option<Attempt>) -> Result<Response> {
    let (parts, body) = req.into_parts();
    let path = if parts.uri.path() == CREATE {
        CREATE
    } else {
        DIRECT_CREATE
    };
    let billing = !g.store.8.simple_mode;
    let (key, peer, auth) = g
        .authenticate(&parts, billing, Some((attempt, Endpoint::Media(path))))
        .await?;
    let principal = ModerationPrincipal::from(&auth.row);
    let rules = if auth.row.group_id.is_some() {
        auth.row.forwarding_rules()?
    } else {
        Default::default()
    };
    let groups = auth.row.bound_groups()?;
    let route_envelope = groups.len() > 1 || !rules.is_empty();
    let group_error = enabled(&auth.row).err();
    auth.finish(g).await?;
    if !route_envelope && let Some(error) = group_error {
        return Err(error);
    }

    let body_slot = g
        .dispatch
        .slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| Error::new(503, "api_error", "Live concurrency unavailable"))?;
    let content_type = parts
        .headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let (body, _body_slot) = if route_envelope {
        super::encoded_body::read(
            body,
            parts.headers.get(header::CONTENT_ENCODING),
            g.store.8.max_body_size.unwrap_or(256 << 20),
            usize::MAX,
            body_slot,
        )
        .await?
    } else {
        (images::read_body(g, body).await?, body_slot)
    };
    let quota_platform = "openai";
    if route_envelope {
        let model = request::routing_model(content_type, &body, &rules).await?;
        let effective = crate::groups::forwarded_model(&rules, &model).unwrap_or(&model);
        if crate::accounts::dispatch::retired(effective) {
            return Err(Error::new(
                400,
                "model_retired",
                "Requested model has been retired",
            ));
        }
    }
    if let Some(error) = group_error {
        return Err(error);
    }
    let mut offer = request::offer(content_type, body).await?;
    let session = offer.prepare(&rules)?;
    let model = session.model.as_str();
    if let Some(a) = attempt {
        a.identify(model, false);
    }
    principal
        .check(
            g,
            path,
            "http",
            model,
            crate::settings::risk_control::Body::Responses(&session.body),
        )
        .await?;
    let mut count_rpm = true;
    let _slot = loop {
        let auth = usage::authorize(g, key, peer, billing, true).await?;
        enabled(&auth.row)?;
        if !principal.matches_binding(&auth.row)
            || auth.row.forwarding_rules()? != rules
            || auth.row.bound_groups()? != groups
        {
            return Err(Error::new(
                409,
                "request_conflict",
                "API key routing changed during admission",
            ));
        }
        let Some(mut auth) =
            eligibility::before_selection_for_mode(g, auth, quota_platform, count_rpm).await?
        else {
            // The minute counter committed. Re-read permissions and capacity
            // on the writer snapshot used to take the slot, without another increment.
            count_rpm = false;
            continue;
        };
        let remaining = auth
            .remaining_user_capacity()
            .await
            .map_err(|_| Error::new(503, "api_error", "Live concurrency unavailable"))?;
        let slot = g
            .store
            .2
            .users
            .try_enter_remaining(&auth.row.user_id, remaining);
        auth.finish(g).await?;
        break slot.ok_or_else(|| {
            Error::new(429, "rate_limit_error", "Live concurrency limit reached")
        })?;
    };
    let reason = crate::groups::live_unavailable_reason().await;
    Err(Error::new(
        503,
        "api_error",
        &format!("Live attestation is unavailable: {reason}"),
    ))
}
