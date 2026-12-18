use chrono::{DateTime, Timelike, Utc};
use serde::Deserialize;
use serde_json::{Number, Value, json};

#[derive(Deserialize)]
struct Declaration {
    object: String,
    schema_version: i32,
    billing_scope: String,
    group_rate_multiplier: Number,
    resolved_rate_multiplier: Number,
    effective_rate_multiplier: Number,
    user_rate_multiplier: Option<Number>,
    dynamic_rate_multiplier: Option<Number>,
    peak_rate_enabled: bool,
    peak_start: Option<String>,
    peak_end: Option<String>,
    timezone: Option<String>,
    peak_rate_multiplier: Option<Number>,
    applied_peak_multiplier: Option<Number>,
    observed_at: DateTime<Utc>,
}

fn amount(n: &Number) -> Option<f64> {
    n.as_f64().filter(|v| v.is_finite() && *v >= 0.)
}
fn equal(a: f64, b: f64) -> bool {
    b.is_finite() && (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.)
}
fn minutes(s: &str) -> Option<u32> {
    let (h, m) = s.split_once(':')?;
    if !(1..=2).contains(&h.len())
        || m.len() != 2
        || !h.bytes().chain(m.bytes()).all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let (h, m) = (h.parse::<u32>().ok()?, m.parse::<u32>().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}
fn peak_active(start: &str, end: &str, zone: &str, at: DateTime<Utc>) -> Option<bool> {
    let (first, last) = (minutes(start)?, minutes(end)?);
    let zone = if zone.is_empty() {
        chrono_tz::UTC
    } else {
        zone.parse().ok()?
    };
    let local = at.with_timezone(&zone);
    (first < last).then(|| (first..last).contains(&(local.hour() * 60 + local.minute())))
}

fn declared_rate(v: &Value) -> Option<bigdecimal::BigDecimal> {
    let raw = match v {
        Value::Number(n) => n.as_str(),
        Value::String(s) => s.trim(),
        _ => return None,
    };
    // Restrict imported declarations to the finite range accepted by the upstream.
    let bound: f64 = raw.parse().ok()?;
    if !bound.is_finite() || bound < 0.0 {
        return None;
    }
    if bound == 0.0 {
        return Some(0.into());
    }
    raw.parse().ok()
}

pub(in crate::accounts) fn fresh_rate(
    probe: &Value,
    now: DateTime<Utc>,
) -> Option<bigdecimal::BigDecimal> {
    let status = probe["status"].as_str()?;
    if !matches!(status, "ok" | "failed") {
        return None;
    }
    let time = |field: &str| probe[field].as_str()?.parse::<DateTime<Utc>>().ok();
    let received = time("received_at")?;
    if received > now
        || (received.timestamp() == -62135596800 && received.timestamp_subsec_nanos() == 0)
    {
        return None;
    }
    let expires = if probe["fresh_until"].is_null() && status == "ok" {
        let interval = time("next_probe_at")?.signed_duration_since(received);
        received.checked_add_signed(interval.checked_mul(2)?)?
    } else {
        time("fresh_until")?
    };
    let data = &probe["data"];
    if expires <= received || expires < now || data["billing_scope"] != "token" {
        return None;
    }
    let base = declared_rate(&data["resolved_rate_multiplier"])?;
    if !data["peak_rate_enabled"].as_bool()? {
        return Some(base);
    }
    let active = peak_active(
        data["peak_start"].as_str()?,
        data["peak_end"].as_str()?,
        data["timezone"].as_str()?,
        now,
    )?;
    let peak = declared_rate(&data["peak_rate_multiplier"])?;
    let rate = if active { base * peak } else { base };
    bigdecimal::ToPrimitive::to_f64(&rate)
        .filter(|v| v.is_finite())
        .map(|_| rate)
}

pub(super) fn parse(body: &[u8]) -> Option<Value> {
    let d: Declaration = serde_json::from_slice(body).ok()?;
    if !matches!(
        d.object.as_str(),
        "easysub2api.key_billing" | "sub2api.key_billing"
    ) || d.schema_version != 1
        || d.billing_scope != "token"
        || d.observed_at.timestamp() == -62135596800 && d.observed_at.timestamp_subsec_nanos() == 0
    {
        return None;
    }
    let resolved = amount(&d.resolved_rate_multiplier)?;
    let user = d.user_rate_multiplier.as_ref().map_or(Some(1.), amount)?;
    if !equal(resolved, amount(&d.group_rate_multiplier)? * user) {
        return None;
    }
    let mut data = json!({"object":d.object,"schema_version":1,"billing_scope":"token","group_rate_multiplier":d.group_rate_multiplier,"resolved_rate_multiplier":d.resolved_rate_multiplier,"peak_rate_enabled":d.peak_rate_enabled,"effective_rate_multiplier":d.effective_rate_multiplier,"observed_at":d.observed_at});
    if let Some(n) = d.user_rate_multiplier {
        data["user_rate_multiplier"] = n.into()
    }
    let applied = d
        .applied_peak_multiplier
        .as_ref()
        .map_or(Some(1.), amount)?;
    if d.peak_rate_enabled {
        let (start, end, zone) = (d.peak_start?, d.peak_end?, d.timezone?);
        let active = peak_active(&start, &end, &zone, d.observed_at)?;
        let peak = d.peak_rate_multiplier?;
        let multiplier = amount(&peak)?;
        let expected = if active { multiplier } else { 1.0 };
        if !equal(applied, expected) {
            return None;
        }
        data["peak_start"] = start.into();
        data["peak_end"] = end.into();
        data["timezone"] = zone.into();
        data["peak_rate_multiplier"] = peak.into();
        data["applied_peak_multiplier"] = d.applied_peak_multiplier?.into();
    } else if !equal(applied, 1.) {
        return None;
    }
    let dynamic = d
        .dynamic_rate_multiplier
        .as_ref()
        .map_or(Some(1.), amount)?;
    if !(0.01..=1.).contains(&dynamic)
        || !equal(
            amount(&d.effective_rate_multiplier)?,
            resolved * dynamic * applied,
        )
    {
        return None;
    }
    if let Some(n) = d.dynamic_rate_multiplier {
        data["dynamic_rate_multiplier"] = n.into()
    }
    Some(data)
}

pub(super) fn retain_observation(snapshot: &mut Value, previous: &Value, interval_minutes: i64) {
    if !matches!(
        previous["status"].as_str(),
        Some("ok" | "failed" | "unsupported")
    ) {
        return;
    }
    for field in ["data", "received_at", "fresh_until"] {
        if !previous[field].is_null() {
            snapshot[field] = previous[field].clone();
        }
    }
    if previous["status"] == "ok"
        && snapshot["fresh_until"].is_null()
        && let Some(received) = previous["received_at"]
            .as_str()
            .and_then(|raw| raw.parse::<DateTime<Utc>>().ok())
        && let Some(expires) =
            received.checked_add_signed(chrono::Duration::minutes(2 * interval_minutes))
    {
        snapshot["fresh_until"] = json!(expires);
    }
}

pub(super) fn sync_units(data: &Value) -> Option<i64> {
    let n = data["resolved_rate_multiplier"].as_number()?;
    if n.as_str().starts_with('-') {
        return None;
    }
    let units = crate::decimal::Decimal::magnitude(n)?.units(4)?;
    (1..=1_000_000).contains(&units).then_some(units as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_failure_after_import_sets_expiry_from_original_receipt_and_current_interval() {
        let received = "2026-01-01T00:00:00Z";
        let old =
            json!({"status":"ok","received_at":received,"data":{"resolved_rate_multiplier":0.25}});
        let mut failure = json!({"status":"failed"});
        retain_observation(&mut failure, &old, 5);
        assert_eq!(failure["fresh_until"], "2026-01-01T00:10:00Z");
        assert_eq!(failure["data"], old["data"]);
        let mut later = json!({"status":"failed"});
        retain_observation(&mut later, &failure, 60);
        assert_eq!(later, failure);
        let mut missing = json!({"status":"failed"});
        retain_observation(
            &mut missing,
            &json!({"status":"failed","received_at":received}),
            60,
        );
        assert!(missing.get("fresh_until").is_none());
    }
    #[test]
    fn scheduling_uses_live_peak_and_only_fresh_success_data() {
        use bigdecimal::BigDecimal;
        use chrono::Duration;
        let received = "2026-02-01T00:45:00Z".parse::<DateTime<Utc>>().unwrap();
        let peak = received + Duration::minutes(15);
        let expires = peak + Duration::hours(1);
        let mut probe = json!({"status":"ok","received_at":received,"fresh_until":expires,
            "data":{"billing_scope":"token","peak_rate_enabled":true,"timezone":"Asia/Shanghai",
                "peak_start":"9:00","peak_end":"10:00","resolved_rate_multiplier":"0.25",
                "peak_rate_multiplier":2,"dynamic_rate_multiplier":0.1,"effective_rate_multiplier":19}});
        let quarter = Some("0.25".parse::<BigDecimal>().unwrap());
        let half = Some("0.5".parse::<BigDecimal>().unwrap());
        assert_eq!(fresh_rate(&probe, received), quarter);
        assert_eq!(fresh_rate(&probe, peak), half);
        probe["status"] = json!("failed");
        assert_eq!(fresh_rate(&probe, peak), half);
        assert_eq!(fresh_rate(&probe, expires), quarter);
        assert_eq!(fresh_rate(&probe, expires + Duration::nanoseconds(1)), None);
        assert_eq!(fresh_rate(&probe, received - Duration::seconds(1)), None);
        probe["fresh_until"] = Value::Null;
        probe["next_probe_at"] = json!(peak);
        assert_eq!(fresh_rate(&probe, peak), None);
        probe["status"] = json!("ok");
        assert_eq!(fresh_rate(&probe, received + Duration::minutes(30)), half);
        assert_eq!(fresh_rate(&probe, received + Duration::minutes(31)), None);
        probe["data"]["resolved_rate_multiplier"] = json!(0);
        assert_eq!(fresh_rate(&probe, peak), Some(0.into()));
        probe["status"] = json!("unsupported");
        assert_eq!(fresh_rate(&probe, peak), None);
    }

    #[test]
    fn sync_uses_rounded_resolved_rate_and_drops_unrecognized_fields() {
        let mut v = json!({"object":"sub2api.key_billing","billing_scope":"token","schema_version":1,"observed_at":"2026-04-02T12:00:00Z","group_rate_multiplier":1.23455,"resolved_rate_multiplier":1.23455,"effective_rate_multiplier":0.617275,"dynamic_rate_multiplier":0.5,"peak_rate_enabled":false,"unknown":"fixture"});
        let parse_value = |v: &Value| parse(&serde_json::to_vec(v).unwrap());
        let data = parse_value(&v).unwrap();
        assert_eq!(sync_units(&data), Some(12346));
        assert!(data.get("unknown").is_none());
        v["effective_rate_multiplier"] = 1.into();
        assert!(parse_value(&v).is_none());
    }
}
