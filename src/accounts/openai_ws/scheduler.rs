//! OpenAI scheduling after authorization, credential, capability and price checks.
//! Scoring semantics follow codex-proxy-rs f19b3c6b37. No billing arithmetic here.
use super::{Key, Store, Transient};
use crate::gemini_config::openai_gateway::{Affinity, Policy, Strategy};
use chrono::{DateTime, Utc};
use serde_json::{Map, Value};

pub(super) struct Candidate {
    pub id: String,
    pub priority: i64,
    pub image_rank: u8,
    pub compact_unknown: bool,
    pub previous: bool,
    pub bound: bool,
    pub last: i64,
    pub waiting: u32,
    pub busy: bool,
    pub load: f64,
    pub quota: f64,
    pub score: f64,
    pub reset: Option<i64>,
    pub reset_rank: f64,
}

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

impl Candidate {
    pub fn observe(&mut self, store: &Store, transient: &Transient, obs: Observation<'_>) {
        let p = &store.8.openai_gateway;
        let usage = store.2.accounts.occupancy_for(&self.id);
        let active = obs
            .occupied
            .max(i64::from(usage.active.saturating_sub(u32::from(obs.held))))
            .saturating_add(obs.live);
        self.busy = obs.limit > 0 && active >= obs.limit || !obs.held && usage.waiting > 0;
        self.waiting = usage.waiting;
        let pressure = if obs.limit > 0 {
            (active as f64 / obs.limit as f64).clamp(0., 1.)
        } else {
            0.
        };
        let recent = transient.recent(obs.key) as f64;
        self.load = 1. - pressure - recent / (10. + recent);
        let sample = transient.sample(&self.id);
        let latency = sample.ttft_ms.map_or(1., |ms| 10000. / (10000. + ms));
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
                self.reset_rank += p.reset_windows[i] / sum
                    * (1. - (end - obs.now.timestamp()) as f64 / span).clamp(0., 1.);
            }
        }
        self.reset = earliest.map(|(t, _)| t);
        self.quota = remaining.unwrap_or_else(|| quota_headroom(obs.extra, obs.now));
        let [l, q, h, t, r, _] = p.weights;
        self.score = l * self.load
            + q * self.quota
            + h * (1. - sample.error_rate)
            + t * latency
            + r * self.reset_rank;
        if let Some((_, left)) = earliest {
            self.quota = left
        }
    }
}

pub(super) fn choose(
    mut pool: Vec<Candidate>,
    policy: &Policy,
    cursor: impl FnOnce() -> u64,
) -> Option<Candidate> {
    let preferred = policy.affinity == Affinity::Preferred && pool.iter().any(|c| c.bound);
    if let Some(i) = pool.iter().position(|c| c.previous).or_else(|| {
        pool.iter()
            .position(|c| c.bound && (policy.affinity == Affinity::Strict || preferred && !c.busy))
    }) {
        return Some(pool.swap_remove(i));
    }
    let queue = pool.iter().all(|c| c.busy);
    pool.retain(|c| c.busy == queue);
    // EasyApi uses a smaller priority number for a more preferred account.
    let tier = |c: &Candidate| (c.image_rank, c.compact_unknown, c.priority);
    let highest = pool.iter().map(tier).min()?;
    pool.retain(|c| tier(c) == highest);
    pool.sort_unstable_by(|a, b| a.id.cmp(&b.id));
    if queue {
        let q = policy.weights[5];
        let score = |c: &Candidate| {
            if q > 0. && policy.strategy == Strategy::Smart {
                c.score - q * f64::from(c.waiting)
            } else {
                -f64::from(c.waiting)
            }
        };
        pool.sort_by(|a, b| score(b).total_cmp(&score(a)));
        return Some(pool.remove(0));
    }
    match policy.strategy {
        Strategy::Smart => {
            let best = pool.iter().map(|c| c.score).max_by(f64::total_cmp)?;
            let n = if policy.reset_windows == [0.; 3] {
                4
            } else {
                5
            };
            let tolerance = policy.weights[..n].iter().sum::<f64>() * 0.05 / 3.3;
            pool.retain(|c| best - c.score <= tolerance);
        }
        Strategy::RoundRobin => {}
        Strategy::Sticky => {
            pool.sort_by_key(|c| std::cmp::Reverse(c.last));
            return Some(pool.remove(0));
        }
        Strategy::QuotaResetPriority => {
            if policy.tolerance_minutes > 0
                && let Some(first) = pool.iter().filter_map(|c| c.reset).min()
            {
                pool.retain(|c| {
                    c.reset
                        .is_some_and(|t| t - first <= i64::from(policy.tolerance_minutes) * 60)
                });
                let rank = |c: &Candidate| c.load + 0.8 * c.quota;
                pool.sort_by(|a, b| rank(b).total_cmp(&rank(a)));
            } else if policy.reset_windows != [0.; 3] {
                pool.sort_by(|a, b| b.reset_rank.total_cmp(&a.reset_rank));
            } else {
                pool.sort_by_key(|c| (c.reset.unwrap_or(i64::MAX), c.last));
            }
            return Some(pool.remove(0));
        }
    }
    let i = if preferred || pool.len() == 1 {
        0
    } else {
        (cursor() % pool.len() as u64) as usize
    };
    Some(pool.swap_remove(i))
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

#[cfg(test)]
mod tests {
    use super::*;
    fn candidate(id: &str) -> Candidate {
        Candidate {
            id: id.into(),
            priority: 1,
            image_rank: 0,
            compact_unknown: false,
            previous: false,
            bound: false,
            last: 0,
            waiting: 0,
            busy: false,
            load: 0.,
            quota: 0.5,
            score: 0.,
            reset: None,
            reset_rank: 0.,
        }
    }
    #[test]
    fn affinity_precedes_scoring_but_respects_mode() {
        let pool = || {
            vec![
                Candidate {
                    busy: true,
                    bound: true,
                    ..candidate("a")
                },
                candidate("b"),
            ]
        };
        let mut p = Policy::default();
        assert_eq!(choose(pool(), &p, || 0).unwrap().id, "a");
        p.affinity = Affinity::Preferred;
        assert_eq!(choose(pool(), &p, || 0).unwrap().id, "b");
        p.affinity = Affinity::Relaxed;
        assert_eq!(choose(pool(), &p, || 0).unwrap().id, "b");
    }
    #[test]
    fn priority_precedes_rotation_and_near_best_filters_outliers() {
        let pool = || {
            vec![
                candidate("a"),
                Candidate {
                    score: 0.04,
                    ..candidate("b")
                },
                Candidate {
                    priority: 2,
                    score: 3.,
                    ..candidate("c")
                },
                Candidate {
                    score: -0.6,
                    ..candidate("d")
                },
            ]
        };
        let mut p = Policy::default();
        assert_eq!(choose(pool(), &p, || 2).unwrap().id, "a");
        p.strategy = Strategy::RoundRobin;
        assert_eq!(choose(pool(), &p, || 2).unwrap().id, "d");
        p.strategy = Strategy::QuotaResetPriority;
        assert_eq!(
            choose(
                vec![
                    Candidate {
                        reset: Some(100),
                        ..candidate("a")
                    },
                    Candidate {
                        reset: Some(50),
                        ..candidate("b")
                    }
                ],
                &p,
                || 0
            )
            .unwrap()
            .id,
            "b"
        );
    }
}
