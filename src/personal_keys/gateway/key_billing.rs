//! Rate introspection uses the same price plan as settlement, without reserving usage.
use super::{Error, Gateway, Result};
use crate::groups::{point_number, rate_plan};
use axum::{
    Json,
    extract::{Request, State},
    http::{HeaderValue, header},
    response::{IntoResponse, Response},
};
use serde_json::json;

pub(super) const PATH: &str = "/v1/easysub2api/billing";
pub(super) const LEGACY: &str = "/v1/sub2api/billing";

pub(super) async fn read(State(g): State<Gateway>, request: Request) -> Result<Response> {
    let (parts, _) = request.into_parts();
    let (_, _, mut auth) = g.authenticate(&parts, false, None).await?;
    if g.store.8.simple_mode {
        return Err(Error::new(
            404,
            "not_found_error",
            "Billing information is not supported in simple mode",
        ));
    }
    let group = auth.row.group_id.as_deref().ok_or_else(|| {
        Error::new(
            403,
            "permission_error",
            "API key is not assigned to a group",
        )
    })?;
    let plan = rate_plan(
        &mut auth.tx,
        &auth.row.user_id,
        group,
        auth.now.with_timezone(&auth.zone),
        true,
    )
    .await
    .map_err(|_| Error::new(500, "api_error", "Billing information is unavailable"))?;
    auth.tx.commit().await?;
    let legacy = parts.uri.path() == LEGACY;
    let group = point_number(plan.group_e4.into(), 4);
    let level = point_number(plan.level_e4.into(), 4);
    let base = point_number(plan.applied_base_e8().into(), 8);
    let discount = plan
        .discount
        .as_ref()
        .map_or(10000, |rule| rule.coefficient);
    let data = json!({
        "object": if legacy { "sub2api.key_billing" } else { "easysub2api.key_billing" },
        "schema_version": 1,
        "billing_scope": "token",
        "group_rate_multiplier": group,
        "group_rule_multiplier": group,
        "user_rate_multiplier": if plan.discount.as_ref().is_some_and(|r| !r.apply_user_multiplier) { 1.into() } else { level.clone() },
        "user_level_multiplier": level,
        "resolved_rate_multiplier": base,
        "effective_base_multiplier": base,
        "effective_source": "group_times_level",
        "peak_rate_enabled": false,
        "dynamic_rate_multiplier": point_number(discount, 4),
        "effective_rate_multiplier": point_number(plan.effective_e12(), 12),
        "observed_at": auth.now,
    });
    let mut response = ([(header::CACHE_CONTROL, "no-store")], Json(data)).into_response();
    if legacy {
        response
            .headers_mut()
            .insert("deprecation", HeaderValue::from_static("true"));
        response.headers_mut().insert(
            header::LINK,
            HeaderValue::from_static("</v1/easysub2api/billing>; rel=\"successor-version\""),
        );
    }
    Ok(response)
}
