//! Recheck the original authorization and use a single receipt across free and paid attempts.
use super::super::{Claim, Error, Gateway, Result, upstream};
use crate::{
    accounts::dispatch::{Route, gemini},
    personal_keys::gateway::{count::Original, error_events::Provider},
};
use axum::response::Response;
use serde_json::{Value, json};
use std::time::Duration;
use tokio::sync::oneshot;

enum Billing {
    Free,
    Paid(gemini::CreditPermit),
    Unavailable,
}

async fn permit(
    g: &Gateway,
    route: &Route,
    original: &Original,
    claim: &Claim,
    rejection: Option<&[u8]>,
) -> Result<Billing> {
    let mut auth = original.client.authorize(g, true).await?;
    let Some(selected) = original.credit_route(g, &mut auth, route, claim).await? else {
        return Ok(Billing::Unavailable);
    };
    if let Some(body) = rejection
        && !selected
            .route
            .permits_credit_retry(body)
            .map_err(|_| Error::storage())?
    {
        selected
            .route
            .apply_messages_error_rule_on(&g.store, &mut auth.tx, 429, body)
            .await
            .map_err(|_| Error::storage())?;
        auth.tx.commit().await?;
        return Ok(Billing::Unavailable);
    }
    let current: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM message_calls WHERE id=? AND state='sending'
        AND account_id=? AND user_id=? AND key_id=? AND group_id IS ? AND subscription_id IS ?)",
    )
    .bind(&claim.id)
    .bind(&route.account_id)
    .bind(&auth.row.user_id)
    .bind(&auth.row.id)
    .bind(&auth.row.group_id)
    .bind(&auth.subscription_id)
    .fetch_one(&mut *auth.tx)
    .await?;
    let billing = if !current {
        Billing::Unavailable
    } else if rejection.is_none()
        && selected
            .route
            .oauth_messages
            .as_ref()
            .is_some_and(|o| !o.credit_required)
    {
        Billing::Free
    } else {
        selected
            .route
            .credit_permit(&g.store, &mut auth.tx)
            .await
            .map_err(|_| Error::storage())?
            .map_or(Billing::Unavailable, Billing::Paid)
    };
    auth.tx.commit().await?;
    Ok(billing)
}

type Exchange = (reqwest::Response, Option<(Vec<u8>, bool)>, bool);

pub(in crate::personal_keys::gateway::messages) async fn dispatch<F>(
    g: &Gateway,
    route: &Route,
    claim: &Claim,
    original: &Original,
    mut wire: Value,
    head: Option<&oneshot::Sender<Response>>,
    send: impl Fn(Vec<u8>) -> F,
) -> Result<Exchange>
where
    F: Future<Output = Result<reqwest::Response>> + Send,
{
    let oauth = route.oauth_messages.as_ref().ok_or_else(Error::storage)?;
    let mut rejected = None;
    let mut direct = oauth.credit_required;
    let permit = loop {
        if !direct {
            let mut free = send(serde_json::to_vec(&wire)?).await?;
            if free.status().as_u16() != 429 || !oauth.credit_available {
                return Ok((free, None, false));
            }
            let body = Provider::read_body(&mut free, 512 * 1024, Duration::from_secs(30)).await;
            if !body.1
                || !gemini::free_quota_exhausted(429, &body.0)
                || !route
                    .permits_credit_retry(&body.0)
                    .map_err(|_| Error::storage())?
            {
                return Ok((free, Some(body), false));
            }
            rejected = Some((free, Some(body), false));
        }
        let rejection_body = rejected
            .as_ref()
            .and_then(|(_, body, _)| body.as_ref())
            .map(|(bytes, _)| bytes.as_slice());
        let billing = permit(g, route, original, claim, rejection_body).await;
        if head.is_none_or(|s| s.is_closed()) {
            claim.discard_rejected(&g.store).await?;
            return Err(Error::new(499, "api_error", "Client disconnected"));
        }
        match billing {
            Ok(Billing::Paid(permit)) => break permit,
            Ok(Billing::Free) => direct = false,
            Ok(Billing::Unavailable) => {
                if let Some(free) = rejected {
                    return Ok(free);
                }
                claim.discard_rejected(&g.store).await?;
                return Err(Error::new(503, "api_error", "No available accounts"));
            }
            Err(error) => {
                claim.discard_rejected(&g.store).await?;
                return Err(error);
            }
        }
    };
    wire["enabledCreditTypes"] = json!(["GOOGLE_ONE_AI"]);
    let mut paid = send(serde_json::to_vec(&wire)?).await?;
    let status = paid.status();
    if status.is_success() {
        route
            .observe_paid_messages(&g.store, permit, status.as_u16(), &[])
            .await
            .map_err(|_| Error::storage())?;
        return Ok((paid, None, true));
    }
    if !status.is_client_error() || status.as_u16() == 408 {
        // Dispatch may have consumed provider credit. Keep the sending receipt for reconciliation.
        return Err(upstream().with_upstream_status(status.as_u16()));
    }
    let body = Provider::read_body(&mut paid, 512 * 1024, Duration::from_secs(30)).await;
    if body.1 {
        route
            .observe_paid_messages(&g.store, permit, status.as_u16(), &body.0)
            .await
            .map_err(|_| Error::storage())?;
    }
    Ok(rejected.unwrap_or((paid, Some(body), true)))
}
