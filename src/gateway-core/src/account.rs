//! Adapted from gateway-core/account/selection.rs for EasyApi priority tiers.
use crate::policy::{Affinity, Policy, Strategy};

const RECENT_REQUEST_HALF_LOAD: f64 = 10.0;
const SMART_LATENCY_HALF_SCORE_MS: f64 = 10_000.0;

pub struct Candidate {
    pub id: String,
    pub priority: i64,
    pub image_rank: u8,
    pub compact_unknown: bool,
    pub previous: bool,
    pub bound: bool,
    pub last: i64,
    pub waiting: u32,
    pub busy: bool,
    pub utilization: f64,
    pub load: f64,
    pub quota: f64,
    pub score: f64,
    pub reset: Option<i64>,
    pub reset_rank: f64,
}

impl Candidate {
    pub fn score(
        &mut self,
        policy: &Policy,
        pressure: f64,
        recent_requests: u64,
        failure_rate: f64,
        first_output_ms: Option<f64>,
    ) {
        let recent = recent_requests as f64;
        self.utilization = pressure.clamp(0.0, 1.0);
        self.load = 1.0 - self.utilization - recent / (RECENT_REQUEST_HALF_LOAD + recent);
        let latency = first_output_ms.filter(|ms| *ms > 0.0).map_or(1.0, |ms| {
            SMART_LATENCY_HALF_SCORE_MS / (SMART_LATENCY_HALF_SCORE_MS + ms)
        });
        let [load, quota, health, speed, reset, _] = policy.weights;
        self.score = load * self.load
            + quota * self.quota
            + health * (1.0 - failure_rate.clamp(0.0, 1.0))
            + speed * latency
            + reset * self.reset_rank;
    }
}

pub fn choose(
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
        Strategy::QuotaResetPriority => return select_quota_candidate(pool, policy),
    }
    let i = if preferred || pool.len() == 1 {
        0
    } else {
        (cursor() % pool.len() as u64) as usize
    };
    Some(pool.swap_remove(i))
}

// Adapted from gateway-core/account/selection.rs at 63955e6. Compare all
// near-equal scores to the same maximum, then break ties deterministically.
fn select_quota_candidate(mut pool: Vec<Candidate>, policy: &Policy) -> Option<Candidate> {
    let tie = |left: &Candidate, right: &Candidate| {
        left.utilization
            .total_cmp(&right.utilization)
            .then_with(|| left.last.cmp(&right.last))
            .then_with(|| left.id.cmp(&right.id))
    };
    if policy.tolerance_minutes > 0 {
        let Some(first) = pool.iter().filter_map(|candidate| candidate.reset).min() else {
            return pool.into_iter().min_by(tie);
        };
        let limit = first.saturating_add(i64::from(policy.tolerance_minutes) * 60);
        pool.retain(|candidate| candidate.reset.is_some_and(|time| time <= limit));
        let rank = |candidate: &Candidate| candidate.load + 0.8 * candidate.quota;
        let best = pool.iter().map(rank).max_by(f64::total_cmp)?;
        return pool
            .into_iter()
            .filter(|candidate| best - rank(candidate) <= 4.0 * f64::EPSILON)
            .min_by(|a, b| a.reset.cmp(&b.reset).then_with(|| tie(a, b)));
    }
    pool.into_iter().min_by(|left, right| {
        if policy.reset_windows != [0.; 3] {
            right.reset_rank.total_cmp(&left.reset_rank)
        } else {
            (left.reset.is_none(), left.reset).cmp(&(right.reset.is_none(), right.reset))
        }
        .then_with(|| tie(left, right))
    })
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
            utilization: 0.,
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
