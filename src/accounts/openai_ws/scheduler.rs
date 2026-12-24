//! Project OpenAI quota windows and local occupancy into the gateway scheduler.
use super::{Key, Store, Transient};
use chrono::{DateTime, Utc};
pub(super) use gateway_core::account::{Candidate, choose};
use serde_json::{Map, Value};

pub(super) struct Observation<'a> {
    pub key: &'a Key,
    pub extra: &'a Map<String, Value>,
    pub now: DateTime<Utc>,
    pub occupied: i64,
    pub live: i64,
    pub limit: i64,
    pub held: bool,
}

fn windows(extra: &Map<String, Value>, now: DateTime<Utc>) -> [Option<(i64, f64)>; 3] {
    let stamp = |key: &str| {
        DateTime::parse_from_rfc3339(extra.get(key)?.as_str()?)
            .ok()
            .map(|t| t.timestamp())
    };
    let mut result = [None; 3];
    let Some(updated) = stamp("codex_usage_updated_at") else {
        return result;
    };
    let now = now.timestamp();
    if !(0..28800).contains(&(now - updated)) {
        return result;
    }
    for name in ["5h", "7d", "30d", "monthly", "primary", "secondary"] {
        let number = |field: &str| {
            let v = extra.get(&format!("codex_{name}_{field}"))?;
            v.as_f64()
                .or_else(|| v.as_str()?.parse().ok())
                .filter(|v| v.is_finite())
        };
        let period = match name {
            "5h" => 0,
            "7d" => 1,
            "30d" | "monthly" => 2,
            _ => match number("window_minutes").map(|n| n as u32) {
                Some(300) => 0,
                Some(10080) => 1,
                Some(43200) => 2,
                _ => continue,
            },
        };
        let Some(end) = stamp(&format!("codex_{name}_reset_at"))
            .or_else(|| updated.checked_add(number("reset_after_seconds")? as i64))
        else {
            continue;
        };
        if end > now {
            result[period] = Some((
                end,
                number("used_percent").map_or(0.5, |v| 1. - (v / 100.).clamp(0., 1.)),
            ));
        }
    }
    result
}

pub(super) fn observe(
    candidate: &mut Candidate,
    store: &Store,
    transient: &Transient,
    obs: Observation<'_>,
) {
    let p = &store.gateway_policy();
    let usage = store.2.accounts.occupancy_for(&candidate.id);
    let active = obs
        .occupied
        .max(i64::from(usage.active.saturating_sub(u32::from(obs.held))))
        .saturating_add(obs.live);
    candidate.busy = obs.limit > 0 && active >= obs.limit || !obs.held && usage.waiting > 0;
    candidate.waiting = usage.waiting;
    let pressure = if obs.limit > 0 {
        (active as f64 / obs.limit as f64).clamp(0., 1.)
    } else {
        0.
    };
    let sample = transient.sample(&candidate.id);
    let mut remaining: Option<f64> = None;
    let mut earliest = None;
    let sum = p.reset_windows.iter().sum::<f64>();
    for (i, window) in windows(obs.extra, obs.now).into_iter().enumerate() {
        let Some((end, left)) = window else { continue };
        remaining = Some(remaining.map_or(left, |v| v.min(left)));
        if sum > 0. && p.reset_windows[i] == 0. {
            continue;
        }
        if earliest.is_none_or(|(t, _)| end < t) {
            earliest = Some((end, left))
        }
        if sum > 0. {
            let span = [18000., 604800., 2592000.][i];
            candidate.reset_rank += p.reset_windows[i] / sum
                * (1. - (end - obs.now.timestamp()) as f64 / span).clamp(0., 1.);
        }
    }
    candidate.reset = earliest.map(|(t, _)| t);
    candidate.quota = remaining.unwrap_or_else(|| quota_headroom(obs.extra, obs.now));
    candidate.score(
        p,
        pressure,
        transient.recent(obs.key),
        sample.error_rate,
        sample.ttft_ms,
    );
    if let Some((_, left)) = earliest {
        candidate.quota = left
    }
}

/// The primary Codex quota projection takes precedence over the normalized 7d fields.
pub(super) fn quota_headroom(extra: &Map<String, Value>, now: DateTime<Utc>) -> f64 {
    let stamp = |key: &str| {
        DateTime::parse_from_rfc3339(extra.get(key)?.as_str()?)
            .ok()
            .map(|t| t.to_utc())
    };
    let Some(updated) = stamp("codex_usage_updated_at") else {
        return 0.5;
    };
    if updated > now || now - updated >= chrono::Duration::hours(8) {
        return 0.5;
    }
    let reset = |window: &str| {
        if let Some(at) = stamp(&format!("codex_{window}_reset_at")) {
            return at <= now;
        }
        let seconds = extra
            .get(&format!("codex_{window}_reset_after_seconds"))
            .and_then(|v| {
                v.as_str()
                    .map_or_else(|| v.as_f64().map(|n| n as i64), |s| s.trim().parse().ok())
            });
        seconds.is_some_and(|s| s > 0 && (now - updated).num_seconds() >= s)
    };
    let remaining = |primary: &str, alias: &str| {
        if reset(primary) || reset(alias) {
            return None;
        }
        let used = [primary, alias].into_iter().find_map(|name| {
            let v = extra.get(&format!("codex_{name}_used_percent"))?;
            v.as_f64()
                .or_else(|| v.as_str()?.trim().parse().ok())
                .filter(|n| n.is_finite())
        })?;
        Some(1.0 - (used / 100.0).clamp(0.0, 1.0))
    };
    let Some(primary) = remaining("primary", "7d") else {
        return 0.5;
    };
    if remaining("secondary", "5h").is_some_and(|free| free < 0.1) {
        primary * 0.5
    } else {
        primary
    }
}
