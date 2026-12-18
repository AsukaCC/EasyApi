use super::PrivateFields;
use crate::accounts::grok_quota::snapshot::{BillingSummary, QuotaSnapshot, snapshot};
use crate::accounts::refresh::grok;

fn jwt_free(fields: &PrivateFields) -> Option<bool> {
    let token = fields.credentials.get("access_token")?.as_str()?;
    let claims = grok::claims(token);
    let tier = grok::tier(claims.get("tier")?)?;
    Some(matches!(tier.as_str(), "free" | "x_basic"))
}

fn known_free(fields: &PrivateFields, billing: &BillingSummary, usage_or_limit: bool) -> bool {
    if let Some(free) = jwt_free(fields) {
        return free;
    }
    let quota: Option<QuotaSnapshot> = snapshot(fields, "grok_usage_snapshot");
    // Legacy credential maps can store a tier as a JSON number. The fixed
    // backend reads that as a display label, not as a numeric JWT claim.
    let credential_tier = fields
        .credentials
        .get("subscription_tier")
        .and_then(|v| v.as_str().or_else(|| v.as_number().map(|n| n.as_str())));
    let observed_tiers = [
        billing.plan.as_deref(),
        quota.as_ref().and_then(|q| q.subscription_tier.as_deref()),
        credential_tier,
    ];
    let mut free = false;
    for tier in observed_tiers.into_iter().flatten() {
        if matches!(
            grok::normalize_tier(tier).as_deref(),
            Some("free" | "x_basic")
        ) {
            free = true;
        } else if !matches!(
            tier.trim().to_ascii_lowercase().as_str(),
            "" | "unknown" | "n/a" | "none"
        ) {
            return false;
        }
    }
    let monthly_observation = billing
        .monthly_updated_at
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty())
        || ((200..300).contains(&billing.status_code.unwrap_or(0))
            && billing.partial != Some(true)
            && billing.failed_windows.as_ref().is_none_or(Vec::is_empty));
    let free_limit = quota
        .and_then(|q| q.tokens)
        .and_then(|w| w.limit)
        .is_some_and(|n| matches!(n, 500_000 | 1_000_000 | 2_000_000));
    !usage_or_limit && (free || monthly_observation || free_limit)
}

pub(super) fn decision(fields: &PrivateFields) -> (bool, &'static str) {
    let Some(billing) = snapshot::<BillingSummary>(fields, "grok_billing_snapshot") else {
        return (false, "billing_unobserved");
    };
    if [
        billing.status_code,
        billing.weekly_status_code,
        billing.monthly_status_code,
    ]
    .contains(&Some(403))
    {
        return (false, "billing_forbidden");
    }
    let usage_or_limit = billing.usage_percent.is_some()
        || billing.used_percent.is_some()
        || billing
            .monthly_limit_cents
            .as_ref()
            .and_then(serde_json::Number::as_f64)
            .is_some_and(|v| v > 0.);
    if known_free(fields, &billing, usage_or_limit) {
        return (false, "billing_free_tier");
    }
    if usage_or_limit
        || billing
            .plan
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
    {
        (true, "eligible")
    } else {
        (false, "billing_inconclusive")
    }
}
