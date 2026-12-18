use super::snapshot::{BillingSummary, QuotaSnapshot, snapshot};
use crate::{
    Store,
    accounts::{Result, crypto, dto::PrivateFields, refresh::grok},
};
use chrono::{DateTime, Duration, Utc};
use serde_json::{Value, json};

fn time(raw: &Value) -> Option<DateTime<Utc>> {
    raw.as_str()?.trim().parse().ok()
}

fn text(value: &Value) -> Option<&str> {
    value.as_str().map(str::trim).filter(|s| !s.is_empty())
}

fn progress(percent: f64, end: &Value, now: DateTime<Utc>) -> Value {
    let reset = time(end);
    json!({"utilization":percent, "resets_at":reset,
        "remaining_seconds":reset.map_or(0, |r| (r-now).num_seconds().max(0))})
}

fn apply_status(view: &mut Value, status: i64) {
    match status {
        401 => {
            view["needs_reauth"] = true.into();
            view["error_code"] = "unauthenticated".into();
        }
        403 => {
            view["is_forbidden"] = true.into();
            view["forbidden_type"] = "forbidden".into();
            view["error_code"] = "forbidden".into();
        }
        429 => view["error_code"] = "rate_limited".into(),
        _ => {}
    }
}

fn quota_plan(snapshot: &Value, now: DateTime<Utc>) -> Option<&'static str> {
    let fresh = |value: &Value| {
        time(value)
            .is_some_and(|at| (-Duration::minutes(5)..=Duration::hours(24)).contains(&(now - at)))
    };
    if fresh(&snapshot["plan_from_45_responses_at"])
        && let Some(plan) = super::saved_window_plan(snapshot)
    {
        return Some(plan);
    }
    let observed = if text(&snapshot["last_headers_seen_at"]).is_some() {
        &snapshot["last_headers_seen_at"]
    } else {
        &snapshot["updated_at"]
    };
    if !fresh(observed) {
        return None;
    }
    super::window_plan(snapshot)
}

fn apply_tier(
    view: &mut Value,
    fields: &PrivateFields,
    quota: &Value,
    bill: &Value,
    now: DateTime<Utc>,
) {
    let cred = |name: &str| fields.credentials.get(name).and_then(text);
    if let Some(plan) =
        cred("access_token").and_then(|t| grok::claims(t).get("tier").and_then(grok::tier))
    {
        view["subscription_tier_raw"] = plan.clone().into();
        view["subscription_tier"] = plan.into();
        return;
    }
    let observed = text(&bill["plan"]).or_else(|| text(&quota["subscription_tier"]));
    // Old account packages may store a numeric display label as a JSON number.
    let credential_label =
        fields
            .credentials
            .get("subscription_tier")
            .and_then(|value| match value {
                Value::Number(n) => Some(n.as_str()),
                value => text(value),
            });
    let signal = credential_label
        .or_else(|| text(&quota["subscription_tier"]))
        .or_else(|| text(&bill["plan"]));
    let normalized = signal.and_then(grok::normalize_tier);
    let plan = match bill["monthly_limit_cents"].as_f64().map(f64::round) {
        Some(15000.0) => Some("supergrok"),
        Some(150000.0) => Some("supergrok_heavy"),
        _ => match normalized.as_deref() {
            Some("free" | "x_basic") => Some("free"),
            Some(plan @ ("supergrok_heavy" | "supergrok_lite" | "supergrok_plus")) => Some(plan),
            Some("supergrok" | "paid" | "pro" | "supergrok_pro") => {
                Some(quota_plan(quota, now).unwrap_or("supergrok"))
            }
            _ => observed.or(signal),
        },
    };
    if let Some(plan) = plan {
        view["subscription_tier"] = plan.into();
        view["subscription_tier_raw"] = observed.or(signal).unwrap_or(plan).into();
    }
}

pub(crate) fn read(
    store: &Store,
    id: &str,
    envelope: &[u8],
    in_error: bool,
    now: DateTime<Utc>,
) -> Result<Value> {
    let fields = crypto::open(&store.1, id, envelope)?;
    Ok(build(&fields, in_error, now))
}

fn build(fields: &PrivateFields, in_error: bool, now: DateTime<Utc>) -> Value {
    let billing = snapshot::<BillingSummary>(fields, "grok_billing_snapshot");
    let snapshot = snapshot::<QuotaSnapshot>(fields, "grok_usage_snapshot");
    let headers = snapshot
        .as_ref()
        .and_then(|s| s.headers.as_ref())
        .is_some_and(|h| !h.is_empty());
    let bill = json!(billing);
    // The public representation discards unrecognized fields and all raw headers.
    let quota = json!(snapshot);
    let bill_at = time(&bill["updated_at"]);
    let quota_at = time(&quota["updated_at"]);
    let updated_at = if bill.is_null() {
        quota_at.unwrap_or(now)
    } else {
        quota_at.map_or(bill_at.unwrap_or(now), |at| bill_at.unwrap_or(now).max(at))
    };
    let mut view = json!({"source":"passive","five_hour":null,"updated_at":updated_at,"grok_free_token_limit":500000});
    let bill_status = bill["status_code"].as_i64().unwrap_or_default();
    let quota_status = quota["status_code"].as_i64().unwrap_or_default();
    let probe_at = time(&quota["last_probe_at"]).or(quota_at);
    let cleared = bill_status == 403
        && quota_status == 200
        && quota["observation_source"] == "active_probe"
        && probe_at
            .zip(bill_at.or_else(|| time(&bill["fetched_at"])))
            .is_some_and(|(p, b)| p >= b);
    if bill.is_object() {
        view["grok_billing"] = bill.clone();
        view["grok_quota_snapshot_state"] = "billing_observed".into();
        if let Some(percent) = bill["usage_percent"].as_f64() {
            view["seven_day"] = progress(percent, &bill["period_end"], now);
        }
        let monthly = bill["used_percent"].as_f64().or_else(|| {
            let limit = bill["monthly_limit_cents"].as_f64().filter(|v| *v > 0.0)?;
            Some(bill["used_cents"].as_f64()? / limit * 100.0).filter(|v| v.is_finite())
        });
        if let Some(percent) = monthly {
            let end = if text(&bill["billing_period_end"]).is_none()
                && bill["period_type"] == "monthly"
            {
                &bill["period_end"]
            } else {
                &bill["billing_period_end"]
            };
            view["thirty_day"] = progress(percent, end, now);
        }
        if !cleared {
            apply_status(&mut view, bill_status);
        }
    } else {
        let observed = headers
            || quota["headers_observed"] == true
            || quota["requests"].is_object()
            || quota["tokens"].is_object()
            || quota["retry_after_seconds"].is_i64()
            || text(&quota["subscription_tier"]).is_some()
            || text(&quota["entitlement_status"]).is_some();
        if observed {
            view["grok_quota_snapshot_state"] = "observed".into();
        } else {
            let (state, error) = if quota.is_object() {
                (
                    "no_headers",
                    "No xAI quota headers observed on the latest Grok probe",
                )
            } else {
                (
                    "unknown_until_first_response",
                    "Grok quota is unknown until billing is probed or an upstream response includes xAI rate-limit headers",
                )
            };
            view["grok_quota_snapshot_state"] = state.into();
            view["error_code"] = "quota_unknown".into();
            view["error"] = error.into();
        }
    }
    let status = if cleared || quota_status >= 400 || bill_status == 0 {
        quota_status
    } else {
        bill_status
    };
    if status != 0 {
        view["grok_last_status_code"] = status.into();
    }
    for (src, dest) in [
        ("requests", "grok_request_quota"),
        ("tokens", "grok_token_quota"),
        ("retry_after_seconds", "grok_retry_after_seconds"),
    ] {
        if !quota[src].is_null() {
            view[dest] = quota[src].clone();
        }
    }
    let last = if cleared {
        text(&quota["last_probe_at"])
    } else {
        text(&bill["fetched_at"]).or_else(|| text(&quota["last_probe_at"]))
    };
    if let Some(t) = last {
        view["grok_last_quota_probe_at"] = t.into();
    }
    if let Some(t) = text(&quota["last_headers_seen_at"]) {
        view["grok_last_headers_seen_at"] = t.into();
    }
    let mut entitlement = text(&quota["entitlement_status"]);
    if view["error_code"].is_null() {
        apply_status(&mut view, quota_status);
        if quota_status == 403 {
            entitlement = entitlement.or(Some("forbidden"));
        }
    }
    if let Some(s) =
        entitlement.or_else(|| fields.credentials.get("entitlement_status").and_then(text))
        && !(cleared && entitlement.is_none() && s.eq_ignore_ascii_case("forbidden"))
    {
        view["grok_entitlement_status"] = s.into();
    }
    if quota.is_object() && grok::needs_reauth(fields, in_error) {
        view["needs_reauth"] = true.into();
        if view["error_code"].is_null() {
            view["error_code"] = "spending_limit".into();
        }
    }
    apply_tier(&mut view, fields, &quota, &bill, now);
    view
}

pub(crate) fn local_windows(
    info: &Value,
    now: DateTime<Utc>,
    midnight_us: i64,
) -> Vec<(&'static str, i64)> {
    let mut windows = quota_windows(&info["grok_billing"], now);
    windows.push(("grok_local_usage", midnight_us));
    windows
}

pub(super) fn authoritative(bill: &Value) -> bool {
    bill["usage_percent"].is_number()
        || bill["used_percent"].is_number()
        || bill["monthly_limit_cents"].as_f64().is_some_and(|v| v > 0.)
        || text(&bill["plan"]).is_some()
}

pub(crate) fn quota_windows(bill: &Value, now: DateTime<Utc>) -> Vec<(&'static str, i64)> {
    let mut windows = Vec::new();
    if !authoritative(bill) {
        windows.push((
            "grok_local_usage_24h",
            (now - Duration::hours(24)).timestamp_micros(),
        ));
        return windows;
    }
    for (key, start, end) in [
        ("grok_local_usage_7d", "period_start", "period_end"),
        (
            "grok_local_usage_monthly",
            "billing_period_start",
            "billing_period_end",
        ),
    ] {
        if key == "grok_local_usage_7d" && bill["period_type"] != "weekly" {
            continue;
        }
        if let Some((start, end)) = time(&bill[start]).zip(time(&bill[end]))
            && start <= now
            && now < end
        {
            windows.push((key, start.timestamp_micros()));
        }
    }
    windows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_quota_window_uses_header_time_with_inclusive_age_limits() {
        let now = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        let mut quota =
            json!({"model":"xai/Grok-4.5","tokens":{"limit":53_000_000},"updated_at":now});
        for (seconds, expected) in [
            (-86_401, None),
            (-86_400, Some("supergrok_heavy")),
            (300, Some("supergrok_heavy")),
            (301, None),
        ] {
            quota["last_headers_seen_at"] = json!(now + Duration::seconds(seconds));
            assert_eq!(quota_plan(&quota, now), expected, "offset {seconds}");
        }
        quota["last_headers_seen_at"] = "unparseable".into();
        assert_eq!(quota_plan(&quota, now), None);
        quota["last_headers_seen_at"] = " ".into();
        assert_eq!(quota_plan(&quota, now), Some("supergrok_heavy"));
    }
}
