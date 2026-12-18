//! Load-balancing order for standalone OpenAI capabilities.
use crate::gemini_config::scheduler_weights::{SchedulerWeights, StickyEscape};
use chrono::{DateTime, Duration};
use serde_json::Value;

pub(crate) fn seed(
    session_hash: Option<u64>,
    previous: Option<&str>,
    model: &str,
    group: Option<&str>,
) -> u64 {
    let mut hash = 0xcbf29ce484222325_u64;
    let session = session_hash.map(|n| format!("{n:016x}"));
    let previous = previous.map(str::trim).filter(|s| !s.is_empty());
    for byte in [session.as_deref(), previous, Some(model.trim())]
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .flat_map(|s| s.bytes().chain([0]))
        .chain(group.unwrap_or_default().bytes())
    {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3);
    }
    let nanos = || {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as u64
    };
    if session.is_none() && previous.is_none() {
        hash ^= nanos();
    }
    if hash == 0 {
        nanos() ^ 0x9e3779b97f4a7c15
    } else {
        hash
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct KeyRank {
    other_keys: usize,
    no_own_request: bool,
    idle_since: i64,
}

impl KeyRank {
    pub fn new(other_keys: usize, has_own_request: bool, idle_since: Option<i64>) -> Self {
        Self {
            other_keys,
            no_own_request: !has_own_request,
            idle_since: idle_since.unwrap_or(i64::MAX),
        }
    }

    fn owners(self) -> (usize, bool) {
        (self.other_keys, self.no_own_request)
    }
}

// Durable inputs are fixed for the admission transaction. Local leases can
// change while scan checks the credentials and capabilities of later accounts.
#[derive(Clone, Default)]
pub(super) struct LoadBasis {
    pub occupied: i64,
    pub live_slots: i64,
    pub concurrency: i64,
    pub load_capacity: i64,
    pub held: bool,
    pub idle_since: Option<i64>,
}

impl LoadBasis {
    pub fn sample(
        &self,
        (usage, others, own): (crate::load::Occupancy, usize, bool),
    ) -> (KeyRank, i64, bool) {
        let local = usage.active.saturating_sub(u32::from(self.held));
        let active = self
            .occupied
            .max(i64::from(local))
            .saturating_add(self.live_slots);
        let load = active
            .saturating_add(i64::from(usage.waiting))
            .saturating_mul(100)
            / self.load_capacity.max(1);
        (
            KeyRank::new(others, own, self.idle_since.filter(|_| others == 0 && !own)),
            load,
            self.concurrency > 0 && active >= self.concurrency,
        )
    }
}

pub(super) fn refresh_load(
    candidates: &mut [Candidate],
    loads: &crate::load::Loads,
    key_id: &str,
) -> bool {
    let activity = loads.account_activities(candidates.iter().map(|c| c.id.as_str()), key_id);
    let mut changed = false;
    for (account, snapshot) in candidates.iter_mut().zip(activity) {
        let (rank, load, busy) = account.load_basis.sample(snapshot);
        let next = (Some(rank), load, busy, snapshot.0.waiting);
        changed |= (
            account.activity,
            account.load,
            account.busy,
            account.waiting,
        ) != next;
        (
            account.activity,
            account.load,
            account.busy,
            account.waiting,
        ) = next;
    }
    changed
}

#[derive(Clone)]
pub(super) struct Candidate {
    pub load_basis: LoadBasis,
    pub image_rank: u8,
    pub compact_unknown: bool,
    pub previous: bool,
    pub activity: Option<KeyRank>,
    pub id: String,
    pub priority: i64,
    pub load: i64,
    pub waiting: u32,
    pub sample: crate::accounts::openai_health::transient::ScheduleSample,
    pub reset_us: Option<i64>,
    pub headroom: f64,
    pub rate: Option<f64>,
    pub bound: bool,
    pub recent: bool,
    pub busy: bool,
    pub subscription: bool,
}

use super::scheduler::quota_headroom;

/// Center positive rates on their geometric median. Missing observations reduce
/// the effect proportionally; zero is a known free rate, not a missing sample.
struct CostScale {
    center: f64,
    coverage: f64,
}

impl CostScale {
    fn from_pool(pool: &[&Candidate]) -> Option<Self> {
        let mut rates = pool.iter().filter_map(|c| c.rate);
        let first = rates.next()?;
        if rates.all(|r| r == first) {
            return None;
        }
        let mut logs = Vec::new();
        let mut known = 0;
        for rate in pool.iter().filter_map(|c| c.rate) {
            known += 1;
            if rate > 0.0 {
                logs.push(rate.ln());
            }
        }
        logs.sort_unstable_by(f64::total_cmp);
        let mid = logs.len() / 2;
        let middle = *logs.get(mid)?;
        let median = if logs.len().is_multiple_of(2) {
            (logs[mid - 1] + middle) / 2.0
        } else {
            middle
        };
        let center = median.exp();
        (center.is_finite() && center > 0.0).then_some(Self {
            center,
            coverage: known as f64 / pool.len() as f64,
        })
    }

    fn factor(&self, rate: f64) -> f64 {
        let raw = 1.0 / (1.0 + rate / self.center);
        (0.5 + self.coverage * (raw - 0.5)).clamp(0.0, 1.0)
    }
}

#[derive(Clone, Copy)]
struct Scored<'a> {
    candidate: &'a Candidate,
    score: f64,
}

impl Scored<'_> {
    fn tier(&self) -> (i64, i64, u32) {
        (
            self.candidate.priority,
            self.candidate.load,
            self.candidate.waiting,
        )
    }
}

fn prefer_recent(order: &mut [Scored<'_>]) {
    if let Some(i) = order.iter().position(|c| c.candidate.recent) {
        order[..=i].rotate_right(1);
    }
}

// Only exchange positions held by the same priority. Their scores may interleave
// with other priorities before and after weighted sampling.
pub(super) fn reorder_key_peers<T: Copy, R: Ord>(
    order: &mut [T],
    priority: impl Fn(&T) -> i64,
    activity: impl Fn(&T) -> R,
) {
    let mut positions = std::collections::HashMap::<i64, Vec<usize>>::new();
    for (i, item) in order.iter().enumerate() {
        positions.entry(priority(item)).or_default().push(i);
    }
    for slots in positions.values().filter(|slots| slots.len() > 1) {
        let mut peers: Vec<_> = slots.iter().map(|&i| order[i]).collect();
        peers.sort_by_key(&activity);
        for (&slot, peer) in slots.iter().zip(peers) {
            order[slot] = peer;
        }
    }
}

fn apply_key_order(order: &mut [Scored<'_>]) {
    reorder_key_peers(
        order,
        |item| item.candidate.priority,
        |item| item.candidate.activity,
    );
}

fn pool_order<'a>(
    pool: &[&'a Candidate],
    k: usize,
    state: u64,
    recent_binding: bool,
    weights: SchedulerWeights,
) -> (Vec<&'a Candidate>, bool) {
    let Some(min) = pool.iter().map(|c| c.priority).min() else {
        return (vec![], false);
    };
    let max = pool.iter().map(|c| c.priority).max().unwrap_or(min);
    let queue = pool.iter().map(|c| c.waiting).max().unwrap_or(1).max(1);
    let ttfts = pool.iter().filter_map(|c| c.sample.ttft_ms);
    let fastest = ttfts.clone().fold(f64::INFINITY, f64::min);
    let slowest = ttfts.fold(0.0, f64::max);
    let earliest = pool.iter().filter_map(|c| c.reset_us).min();
    let latest = pool.iter().filter_map(|c| c.reset_us).max();
    let costs = (weights.upstream_cost > 0.0)
        .then(|| CostScale::from_pool(pool))
        .flatten();
    let mut cost_overflow = false;
    let mut ranked: Vec<_> = pool
        .iter()
        .copied()
        .map(|c| {
            let priority = if max == min {
                1.0
            } else {
                1.0 - (i128::from(c.priority) - i128::from(min)) as f64
                    / (i128::from(max) - i128::from(min)) as f64
            };
            let load = 1.0 - c.load.clamp(0, 100) as f64 / 100.0;
            let waiting = 1.0 - f64::from(c.waiting) / f64::from(queue);
            let ttft = c
                .sample
                .ttft_ms
                .filter(|_| slowest > fastest)
                .map_or(0.5, |ms| {
                    1.0 - ((ms - fastest) / (slowest - fastest)).clamp(0.0, 1.0)
                });
            let reset = match (earliest, latest, c.reset_us) {
                (Some(min), Some(max), Some(end)) if max > min => {
                    1.0 - (end - min) as f64 / (max - min) as f64
                }
                (_, _, Some(_)) => 1.0,
                _ => 0.0,
            };
            let cost = c
                .rate
                .zip(costs.as_ref())
                .map_or(0.5, |(r, scale)| scale.factor(r));
            cost_overflow |= cost != 0.5;
            let score = weights.priority * priority
                + weights.load * load
                + weights.queue * waiting
                + weights.error_rate * (1.0 - c.sample.error_rate.clamp(0.0, 1.0))
                + weights.ttft * ttft
                + weights.reset * reset
                + weights.quota_headroom * c.headroom
                + weights.upstream_cost * (cost - 0.5);
            Scored {
                candidate: c,
                score,
            }
        })
        .collect();
    // Normalize scores across the subscription or regular pool, then give each
    // compact capability tier its own Top-K draw with the same request seed.
    let mut unknown = Vec::new();
    ranked.retain(|item| {
        if item.candidate.compact_unknown {
            unknown.push(*item);
            false
        } else {
            true
        }
    });
    let order = |tier| weighted_order(tier, k, state, recent_binding || cost_overflow, weights);
    let limit_probes = cost_overflow && (ranked.len() > k || unknown.len() > k);
    let mut selected = order(ranked);
    if !unknown.is_empty() {
        selected.extend(order(unknown));
    }
    (selected, limit_probes)
}

fn weighted_order(
    mut ranked: Vec<Scored<'_>>,
    k: usize,
    mut state: u64,
    include_overflow: bool,
    weights: SchedulerWeights,
) -> Vec<&Candidate> {
    let affinity = |c: &Scored| {
        f64::from(c.candidate.previous) * weights.previous_response
            + f64::from(c.candidate.bound) * weights.session_sticky
    };
    let by_score = |a: &Scored, b: &Scored| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.tier().cmp(&b.tier()))
            .then_with(|| affinity(b).total_cmp(&affinity(a)))
            .then_with(|| a.candidate.id.cmp(&b.candidate.id))
    };
    ranked.sort_unstable_by(by_score);
    let key_scheduling = ranked.iter().any(|c| c.candidate.activity.is_some());
    if key_scheduling {
        apply_key_order(&mut ranked);
    }
    prefer_recent(&mut ranked);
    let mut overflow = ranked.split_off(k.min(ranked.len()));
    let mut preferred: Vec<_> = ranked
        .iter()
        .copied()
        .filter(|c| affinity(c) > 0.0)
        .collect();
    preferred.sort_by(|a, b| affinity(a).total_cmp(&affinity(b)));
    let floor = ranked.iter().map(|c| c.score).fold(f64::INFINITY, f64::min);
    let weight = |c: &Scored| c.score - floor + 1.0;
    let mut order = Vec::with_capacity(ranked.len());
    while ranked.len() > 1 {
        let total: f64 = ranked.iter().map(weight).sum();
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        let draw =
            ((state.wrapping_mul(2685821657736338717) >> 11) as f64 / (1_u64 << 53) as f64) * total;
        let mut sum = 0.0;
        let index = ranked
            .iter()
            .position(|c| {
                sum += weight(c);
                draw <= sum
            })
            .unwrap_or(ranked.len() - 1);
        order.push(ranked.remove(index));
    }
    order.extend(ranked);
    for candidate in preferred {
        if let Some(i) = order
            .iter()
            .position(|c| c.candidate.id == candidate.candidate.id)
            && let Some(j) = order[..i].iter().position(|other| {
                other.score == candidate.score && other.tier() == candidate.tier()
            })
        {
            order.swap(i, j);
        }
    }
    if key_scheduling {
        apply_key_order(&mut order);
    }
    prefer_recent(&mut order);
    if include_overflow || key_scheduling {
        overflow.sort_unstable_by(by_score);
        if key_scheduling {
            apply_key_order(&mut overflow);
        }
        order.extend(overflow);
    }
    order.into_iter().map(|c| c.candidate).collect()
}

struct Selection<'a> {
    wait: bool,
    pub account: &'a Candidate,
    pub preserve_binding: bool,
}

// Only expanded cost-based plans limit physical acquisition attempts. Known-full
// accounts and unlimited accounts do not consume that budget.
const COST_PROBE_LIMIT: usize = 64;
type PoolRefresh<'a> = dyn FnMut(&mut [Candidate]) -> bool + 'a;

#[derive(Default)]
struct SlotProbes<'a> {
    loads: Option<&'a crate::load::Loads>,
    refresh: Option<&'a mut PoolRefresh<'a>>,
    limited: bool,
    attempts: usize,
    attempted: std::collections::HashSet<String>,
    lease: Option<crate::load::Lease>,
}

impl SlotProbes<'_> {
    fn exhausted(&self) -> bool {
        self.limited && self.attempts >= COST_PROBE_LIMIT
    }

    fn acquire(&mut self, account: &Candidate) -> bool {
        let Some(loads) = self.loads else { return true };
        let basis = &account.load_basis;
        if self.limited && basis.concurrency > 0 {
            debug_assert!(!self.exhausted());
            self.attempts += 1;
            self.attempted.insert(account.id.clone());
        }
        let remaining = if basis.concurrency > 0 {
            (basis.concurrency - basis.live_slots).max(0)
        } else {
            i64::MAX
        };
        self.lease = loads.try_enter_remaining(&account.id, remaining);
        self.lease.is_some()
    }

    fn wait_order(&self, account: &Candidate) -> (bool, bool) {
        (
            self.limited && account.busy,
            self.limited && self.attempted.contains(&account.id),
        )
    }
}

pub(super) struct Choice {
    pub id: String,
    pub preserve_binding: bool,
    pub slot: Option<crate::load::Lease>,
}

pub(super) fn choose_current(
    candidates: &mut [Candidate],
    k: usize,
    seed: u64,
    weights: SchedulerWeights,
    escape: Option<StickyEscape>,
    loads: Option<&crate::load::Loads>,
    mut refresh: impl FnMut(&mut [Candidate]) -> bool,
) -> Option<Choice> {
    refresh(candidates);
    let choice = |s: Selection<'_>, slot| Choice {
        id: s.account.id.clone(),
        preserve_binding: s.preserve_binding && !s.account.bound,
        slot,
    };
    if loads.is_some() {
        let mut probes = SlotProbes {
            loads,
            refresh: Some(&mut refresh),
            ..Default::default()
        };
        let selected = choose_with(candidates, k, seed, weights, escape, &mut probes)?;
        return Some(choice(selected, probes.lease.take()));
    }
    // A caller already holding a slot rechecks routing without reserving a second slot.
    let selected = choose(candidates, k, seed, weights, escape)?;
    let retry = selected.wait
        || candidates.iter().any(|peer| {
            peer.image_rank < selected.account.image_rank
                || (peer.image_rank == selected.account.image_rank
                    && peer.subscription
                    && !selected.account.subscription)
        });
    let first = choice(selected, None);
    if retry && refresh(candidates) {
        return choose(candidates, k, seed, weights, escape).map(|s| choice(s, None));
    }
    Some(first)
}

fn choose(
    candidates: &[Candidate],
    k: usize,
    seed: u64,
    weights: SchedulerWeights,
    escape: Option<StickyEscape>,
) -> Option<Selection<'_>> {
    choose_with(
        candidates,
        k,
        seed,
        weights,
        escape,
        &mut SlotProbes::default(),
    )
}

fn choose_with<'a>(
    candidates: &'a [Candidate],
    k: usize,
    seed: u64,
    weights: SchedulerWeights,
    escape: Option<StickyEscape>,
    probes: &mut SlotProbes<'_>,
) -> Option<Selection<'a>> {
    let last_tier = candidates.iter().map(|c| c.image_rank).max()?;
    let mut first_wait = None;
    for tier in 0..=last_tier {
        let Some(mut selected) = choose_tier(candidates, tier, k, seed, weights, escape, probes)
        else {
            continue;
        };
        if !selected.wait {
            if first_wait.is_some() && candidates.iter().any(|c| c.bound) {
                selected.preserve_binding = true;
            }
            return Some(selected);
        }
        first_wait.get_or_insert(selected);
    }
    first_wait
}

// Returns the acquired candidate or a wait plan in the same ordering.
fn try_order<'a>(
    order: &[&'a Candidate],
    probes: &mut SlotProbes<'_>,
    mut preserve_binding: bool,
) -> Selection<'a> {
    let mut owner_floor = std::collections::HashMap::new();
    for peer in order.iter().filter(|p| !p.busy) {
        if let Some(rank) = peer.activity {
            let best = owner_floor
                .entry((peer.priority, peer.compact_unknown))
                .or_insert(rank.owners());
            *best = (*best).min(rank.owners());
        }
    }
    for &account in order {
        let better_peer = account
            .activity
            .zip(owner_floor.get(&(account.priority, account.compact_unknown)))
            .is_some_and(|(rank, best)| *best < rank.owners());
        if !account.busy && (account.recent || !better_peer) {
            if account.load_basis.concurrency > 0 && probes.exhausted() {
                break;
            }
            if probes.acquire(account) {
                return Selection {
                    wait: false,
                    account,
                    preserve_binding,
                };
            }
        }
        preserve_binding |= account.bound;
    }
    Selection {
        account: order
            .iter()
            .copied()
            .min_by_key(|c| probes.wait_order(c))
            .expect("nonempty pool order"),
        wait: true,
        preserve_binding,
    }
}

fn choose_tier<'a>(
    candidates: &'a [Candidate],
    tier: u8,
    k: usize,
    seed: u64,
    weights: SchedulerWeights,
    escape: Option<StickyEscape>,
    probes: &mut SlotProbes<'_>,
) -> Option<Selection<'a>> {
    let escape = escape.filter(|cfg| cfg.sticky_escape_enabled);
    let peers = candidates.iter().filter(|c| c.image_rank == tier);
    let bound = peers.clone().find(|c| c.bound);
    let recent = bound.is_some_and(|c| c.recent);
    let mut ordered = |skip_bound: bool, recent_preference| {
        let (sub, regular): (Vec<_>, Vec<_>) = peers
            .clone()
            .filter(|c| !skip_bound || !c.bound)
            .partition(|c| c.subscription);
        let mut wait = None;
        let mut preserve_binding = skip_bound;
        for pool in [sub, regular] {
            if pool.is_empty() {
                continue;
            }
            let (order, expanded) = pool_order(&pool, k, seed, recent_preference, weights);
            probes.limited |= expanded;
            let mut pick = try_order(&order, probes, preserve_binding);
            if pick.wait
                && !probes.exhausted()
                && let Some(refresh) = probes.refresh.as_mut()
            {
                // Refresh this pool before considering any lower pool. The writer
                // snapshot still owns the account policies; only load inputs change.
                let mut fresh: Vec<_> = pool.iter().map(|c| (**c).clone()).collect();
                refresh(&mut fresh);
                let (order, expanded) = pool_order(
                    &fresh.iter().collect::<Vec<_>>(),
                    k,
                    seed,
                    recent_preference,
                    weights,
                );
                probes.limited |= expanded;
                let next = try_order(&order, probes, pick.preserve_binding);
                pick = Selection {
                    account: pool
                        .iter()
                        .copied()
                        .find(|c| c.id == next.account.id)
                        .expect("refreshed pool member"),
                    wait: next.wait,
                    preserve_binding: next.preserve_binding,
                };
            }
            if !pick.wait {
                return Some(pick);
            }
            preserve_binding = pick.preserve_binding;
            wait = Some(pick);
        }
        wait
    };
    let degraded = bound.zip(escape).is_some_and(|(account, cfg)| {
        account.sample.error_rate > cfg.sticky_escape_error_rate
            || account
                .sample
                .ttft_ms
                .is_some_and(|ms| ms > cfg.sticky_escape_ttft_ms as f64)
    });
    // Keep the binding while another account handles an unhealthy or fully occupied session.
    if degraded && let Some(alternative) = ordered(true, false) {
        return Some(alternative);
    }
    let selected = ordered(false, recent)?;
    if escape.is_some()
        && selected.account.bound
        && selected.wait
        && let Some(alternative) = ordered(true, recent)
    {
        return Some(alternative);
    }
    Some(selected)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(id: &str, priority: i64) -> Candidate {
        Candidate {
            load_basis: Default::default(),
            image_rank: 0,
            compact_unknown: false,
            previous: false,
            activity: None,
            id: id.into(),
            priority,
            load: 0,
            waiting: 0,
            reset_us: None,
            headroom: 0.5,
            rate: None,
            sample: Default::default(),
            bound: false,
            recent: false,
            busy: false,
            subscription: false,
        }
    }

    #[test]
    fn released_subscription_and_waiter_promotion_change_the_final_selection() {
        let loads = crate::load::Loads::default();
        let mut subscription = candidate("sub", 0);
        subscription.subscription = true;
        let regular = candidate("regular", 0);
        let mut candidates = [subscription, regular];
        for account in &mut candidates {
            account.load_basis.concurrency = 1;
            account.load_basis.load_capacity = 4;
        }
        let mut held = Some(loads.enter("sub"));
        let mut promoted = None;
        let mut reads = 0;
        let selected = choose_current(
            &mut candidates,
            1,
            17,
            SchedulerWeights::default(),
            None,
            None,
            |accounts| {
                reads += 1;
                if reads == 2 {
                    drop(held.take());
                    promoted = Some(loads.enter("regular"));
                }
                refresh_load(accounts, &loads, "key")
            },
        )
        .unwrap();
        assert_eq!(reads, 2);
        assert_eq!(selected.id, "sub");
        assert!(!selected.preserve_binding);
        assert_eq!((candidates[1].load, candidates[1].busy), (25, true));
        assert!(promoted.is_some());

        // Revalidating with our own held slot cannot count it twice. The
        // persisted occupancy may overlap local leases; Live is additional.
        candidates[1].load_basis.held = true;
        candidates[1].load_basis.occupied = 1;
        candidates[1].load_basis.live_slots = 1;
        candidates[1].load_basis.concurrency = 3;
        assert!(refresh_load(&mut candidates, &loads, "key"));
        assert_eq!((candidates[1].load, candidates[1].busy), (50, false));
        candidates[1].load_basis.occupied = 0;
        assert!(refresh_load(&mut candidates, &loads, "key"));
        assert_eq!(candidates[1].load, 25);
        assert!(!refresh_load(&mut candidates, &loads, "key"));
    }

    #[test]
    fn cost_overflow_limits_real_slot_probes_and_prefers_an_untried_waiter() {
        let loads = crate::load::Loads::default();
        let mut pool: Vec<_> = (0..66)
            .map(|i| {
                let mut c = candidate(&format!("account-{i:02}"), i);
                c.rate = Some(i as f64);
                c.load_basis.concurrency = 1;
                c
            })
            .collect();
        let weights = SchedulerWeights {
            priority: 5.0,
            upstream_cost: 1.0,
            ..Default::default()
        };
        // The snapshots say free, but the first 64 slots have just been taken.
        let holders: Vec<_> = pool[..64].iter().map(|c| loads.enter(&c.id)).collect();
        let run = |pool: &mut [Candidate]| {
            choose_current(pool, 1, 17, weights, None, Some(&loads), |_| false).unwrap()
        };
        let wait = run(&mut pool);
        assert_eq!(wait.id, "account-64");
        assert!(wait.slot.is_none());
        assert_eq!(loads.get(&wait.id), 0);

        // A known-full account consumes no probe. The remaining 63 misses leave
        // one attempt for account 64. Its lease is handed to the caller exactly once.
        pool[0].busy = true;
        let acquired = run(&mut pool);
        assert_eq!(acquired.slot.as_ref().map(|s| s.id()), Some("account-64"));
        assert_eq!(loads.get(&acquired.id), 1);
        drop(acquired);
        assert_eq!(loads.get("account-64"), 0);
        // Put the only free slot last in the weighted order. All 66 candidates
        // already fit Top-K, so the first 65 rejected probes must not stop the draw.
        drop(holders);
        pool[0].busy = false;
        let (order, expanded) =
            pool_order(&pool.iter().collect::<Vec<_>>(), 66, 17, false, weights);
        assert!(!expanded);
        let last = order.last().unwrap().id.clone();
        let _occupied: Vec<_> = order[..65].iter().map(|c| loads.enter(&c.id)).collect();
        let chosen =
            choose_current(&mut pool, 66, 17, weights, None, Some(&loads), |_| false).unwrap();
        assert_eq!(chosen.slot.as_ref().map(|s| s.id()), Some(last.as_str()));
    }

    #[test]
    fn cost_budget_is_shared_with_the_subscription_refresh_and_regular_pool() {
        let loads = crate::load::Loads::default();
        let mut pool: Vec<_> = (0..36)
            .map(|i| {
                let mut c = candidate(&format!("account-{i:02}"), i);
                c.subscription = i < 31;
                c.rate = Some(i as f64);
                c.load_basis.concurrency = 1;
                c
            })
            .collect();
        let weights = SchedulerWeights {
            priority: 5.0,
            upstream_cost: 1.0,
            ..Default::default()
        };
        let _holders: Vec<_> = pool[..33].iter().map(|c| loads.enter(&c.id)).collect();
        // 31 subscriptions reject acquisition twice. Two regular accounts use
        // the last two probes. The next regular account is preferred for waiting.
        let mut samples = Vec::new();
        let pick = choose_current(&mut pool, 1, 17, weights, None, Some(&loads), |peers| {
            samples.push(peers.len());
            false
        })
        .unwrap();
        assert_eq!(samples, [36, 31]);
        assert_eq!(pick.id, "account-33");
        assert!(pick.slot.is_none());
    }

    #[test]
    fn scheduler_seed_and_weighted_order_match_fixed_scheduler() {
        let state = seed(Some(2), None, " alias ", Some("group"));
        assert_eq!(state, 0x73aa4d23cc2608a4);
        assert_eq!(
            seed(None, Some(" resp_fixture "), "alias", Some("group")),
            0x646a30cd566230c2
        );
        assert_eq!(
            seed(Some(2), Some("resp_fixture"), "alias", Some("group")),
            0x9f3466801c08c6ea
        );
        assert_eq!(seed(Some(2), Some(" "), "alias", Some("group")), state);
        let candidates = [candidate("c", 2), candidate("b", 1), candidate("a", 0)];
        let (ranked, _) = pool_order(
            &candidates.iter().collect::<Vec<_>>(),
            3,
            state,
            false,
            SchedulerWeights::default(),
        );
        assert_eq!(
            ranked.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
            ["b", "a", "c"]
        );
    }

    #[test]
    fn movable_previous_and_session_weights_break_ties_in_either_order() {
        let mut previous = candidate("previous", 0);
        previous.previous = true;
        let mut session = candidate("session", 0);
        session.bound = true;
        let mut pool = [previous, session];
        for (previous_response, session_sticky, expected) in
            [(2.0, 1.0, "previous"), (1.0, 3.0, "session")]
        {
            let weights = SchedulerWeights {
                previous_response,
                session_sticky,
                ..Default::default()
            };
            for top_k in [1, 2] {
                assert_eq!(
                    choose(&pool, top_k, 17, weights, None).unwrap().account.id,
                    expected
                );
            }
        }
        pool[0].priority = 20;
        assert_eq!(
            choose(&pool, 1, 17, SchedulerWeights::default(), None)
                .unwrap()
                .account
                .id,
            "session"
        );
    }

    #[test]
    fn image_size_spillover_preserves_binding_and_waits_in_first_tier_when_full() {
        let mut accounts = [candidate("full-range", 90), candidate("2k", 1)];
        accounts[0].bound = true;
        accounts[0].recent = true;
        accounts[1].image_rank = 2;
        accounts[1].subscription = true;
        let pick = |pool: &[Candidate]| {
            choose(
                pool,
                1,
                17,
                SchedulerWeights::default(),
                Some(StickyEscape::default()),
            )
            .map(|s| (s.account.id.clone(), s.preserve_binding))
        };
        assert_eq!(pick(&accounts), Some(("full-range".into(), false)));
        accounts[0].busy = true;
        assert_eq!(pick(&accounts), Some(("2k".into(), true)));
        accounts[1].busy = true;
        assert_eq!(pick(&accounts).unwrap().0, "full-range");
    }

    #[test]
    fn unhealthy_and_occupied_bindings_keep_the_original_as_a_last_resort() {
        let mut holder = candidate("holder", 0);
        holder.bound = true;
        holder.recent = true;
        holder.sample.error_rate = 0.6;
        let mut pool = [holder, candidate("other", 10)];
        let cfg = Some(StickyEscape::default());
        let replaced = choose(&pool, 1, 1, SchedulerWeights::default(), cfg).unwrap();
        assert_eq!(replaced.account.id, "other");
        assert!(replaced.preserve_binding);
        assert_eq!(
            choose(&pool[..1], 1, 1, SchedulerWeights::default(), cfg)
                .unwrap()
                .account
                .id,
            "holder"
        );
        assert_eq!(
            choose(&pool, 1, 1, SchedulerWeights::default(), None)
                .unwrap()
                .account
                .id,
            "holder"
        );
        pool[0].sample.error_rate = 0.5;
        pool[0].recent = false;
        pool[0].busy = true;
        assert_eq!(
            choose(&pool, 1, 1, SchedulerWeights::default(), cfg)
                .unwrap()
                .account
                .id,
            "other"
        );
    }

    #[test]
    fn cost_uses_log_median_and_observation_coverage_and_expands_top_k() {
        let mut free = candidate("free", 0);
        free.rate = Some(0.0);
        let mut low = candidate("low", 0);
        low.rate = Some(1.0);
        let mut high = candidate("high", 0);
        high.rate = Some(9.0);
        let unknown = candidate("unknown", 0);
        let costs = CostScale::from_pool(&[&free, &low, &high, &unknown]).unwrap();
        assert!((costs.center - 3.0).abs() < 1e-12);
        assert_eq!(costs.factor(0.0), 0.875);
        assert!((costs.factor(1.0) - 0.6875).abs() < 1e-12);
        assert!((costs.factor(9.0) - 0.3125).abs() < 1e-12);
        let weights = SchedulerWeights {
            upstream_cost: 4.0,
            ..Default::default()
        };
        low.busy = true;
        assert_eq!(
            choose(&[low, high], 1, 1, weights, None)
                .unwrap()
                .account
                .id,
            "high"
        );
        assert!(CostScale::from_pool(&[&free, &free]).is_none());
        assert!(CostScale::from_pool(&[&free, &unknown]).is_none());
    }

    #[test]
    fn owners_reorder_only_equal_priority_slots_then_restore_the_recent_session() {
        let mut occupied = candidate("occupied", 0);
        occupied.activity = Some(KeyRank::new(1, false, None));
        occupied.rate = Some(0.0);
        let mut own = candidate("own", 0);
        own.activity = Some(KeyRank::new(0, true, None));
        own.rate = Some(4.0);
        let mut other = candidate("other", 1);
        other.activity = Some(KeyRank::new(0, false, None));
        other.rate = Some(1.0);
        let weights = SchedulerWeights {
            upstream_cost: 8.0,
            ..Default::default()
        };
        let mut pool = [occupied, own, other];
        assert_eq!(
            choose(&pool, 1, 1, weights, None).unwrap().account.id,
            "own"
        );
        pool[0].bound = true;
        pool[0].recent = true;
        assert_eq!(
            choose(&pool, 1, 1, weights, None).unwrap().account.id,
            "occupied"
        );
        pool[0].busy = true;
        assert_ne!(
            choose(&pool, 1, 1, weights, None).unwrap().account.id,
            "occupied"
        );
    }

    #[test]
    fn fresh_primary_quota_and_independent_window_resets() {
        let now = DateTime::from_timestamp(1800000000, 0).unwrap();
        let mut doc = serde_json::json!({"codex_usage_updated_at":now - Duration::hours(1),
            "codex_primary_used_percent":"20", "codex_7d_used_percent":99, "codex_5h_used_percent":95});
        let factor = |doc: &Value| quota_headroom(doc.as_object().unwrap(), now);
        assert_eq!(factor(&doc), 0.4);
        doc["codex_secondary_reset_after_seconds"] = 3600.into();
        assert_eq!(factor(&doc), 0.8);
        doc["codex_7d_reset_at"] = serde_json::json!(now);
        assert_eq!(factor(&doc), 0.5);
        doc.as_object_mut().unwrap().remove("codex_7d_reset_at");
        doc["codex_usage_updated_at"] = serde_json::json!(now - Duration::hours(8));
        assert_eq!(factor(&doc), 0.5);
    }

    #[test]
    fn latency_and_failure_feedback_change_top_one() {
        let mut slow = candidate("a", 0);
        slow.sample.ttft_ms = Some(300.0);
        let mut fast = candidate("b", 0);
        fast.sample.ttft_ms = Some(100.0);
        assert_eq!(
            choose(&[slow, fast], 1, 1, SchedulerWeights::default(), None)
                .unwrap()
                .account
                .id,
            "b"
        );
        let mut failing = candidate("a", 0);
        failing.sample.error_rate = 0.2;
        assert_eq!(
            choose(
                &[failing, candidate("b", 0)],
                1,
                1,
                SchedulerWeights::default(),
                None
            )
            .unwrap()
            .account
            .id,
            "b"
        );
    }

    #[test]
    fn compact_support_precedes_unknown_affinity_and_key_ownership_within_each_pool() {
        let mut known = candidate("supported", 0);
        known.activity = Some(KeyRank::new(1, false, None));
        let mut unknown = candidate("unknown", 0);
        unknown.compact_unknown = true;
        unknown.activity = Some(KeyRank::new(0, true, None));
        unknown.bound = true;
        unknown.recent = true;
        let mut accounts = [known, unknown];
        let pick = |accounts: &[Candidate]| {
            choose(accounts, 1, 1, SchedulerWeights::default(), None)
                .unwrap()
                .account
                .id
                .clone()
        };
        assert_eq!(pick(&accounts), "supported");
        accounts[0].busy = true;
        assert_eq!(pick(&accounts), "unknown");
        accounts[1].busy = true;
        assert_eq!(pick(&accounts), "supported");
        accounts[0].busy = false;
        accounts[1].busy = false;
        accounts[1].subscription = true;
        assert_eq!(pick(&accounts), "unknown");
    }

    #[test]
    fn busy_top_k_and_subscription_pools_keep_their_fallback_order() {
        let candidates = |recent, regular_busy| {
            let mut sub = candidate("subscription", 0);
            sub.subscription = true;
            sub.busy = true;
            sub.bound = recent;
            sub.recent = recent;
            let mut overflow = candidate("subscription-overflow", 50);
            overflow.subscription = true;
            let mut regular = candidate("regular", 0);
            regular.busy = regular_busy;
            vec![sub, overflow, regular]
        };
        for (recent, regular_busy, expected) in [
            (false, false, "regular"),
            (true, false, "subscription-overflow"),
            (false, true, "regular"),
        ] {
            assert_eq!(
                choose(
                    &candidates(recent, regular_busy),
                    1,
                    1,
                    SchedulerWeights::default(),
                    None
                )
                .unwrap()
                .account
                .id,
                expected
            );
        }
    }
}
