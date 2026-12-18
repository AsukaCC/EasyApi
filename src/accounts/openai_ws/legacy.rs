//! Load-aware selection when the OpenAI advanced scheduler is disabled.
use super::advanced::{KeyRank, reorder_key_peers};
use bigdecimal::BigDecimal;
use rand::seq::SliceRandom;

pub(super) struct Candidate {
    pub id: String,
    pub image_rank: u8,
    pub compact_unknown: bool,
    pub priority: i64,
    pub rate: Option<BigDecimal>,
    pub last_used: Option<i64>,
    pub activity: KeyRank,
    pub load: i64,
    pub at_capacity: bool,
    pub bound: bool,
    pub recent: bool,
}

fn order(pool: &mut [&Candidate], waiting: bool) {
    // The upstream shuffles LRU ties. Stable sorting after shuffling leaves
    // that randomness only among accounts equal on every business criterion.
    pool.shuffle(&mut rand::thread_rng());
    let load = |c: &Candidate| if waiting { 0 } else { c.load };
    pool.sort_by(|a, b| {
        (
            a.image_rank,
            a.compact_unknown,
            &a.rate,
            a.priority,
            load(a),
            a.last_used,
        )
            .cmp(&(
                b.image_rank,
                b.compact_unknown,
                &b.rate,
                b.priority,
                load(b),
                b.last_used,
            ))
    });
    for tier in pool
        .chunk_by_mut(|a, b| (a.image_rank, a.compact_unknown) == (b.image_rank, b.compact_unknown))
    {
        if let Some(index) = tier.iter().position(|c| c.bound) {
            let bound = tier[index];
            if let Some(peer) = tier[..index].iter().position(|c| {
                c.priority == bound.priority && c.rate == bound.rate && load(c) == load(bound)
            }) {
                tier.swap(peer, index);
            }
        }
        reorder_key_peers(tier, |c| c.priority, |c| c.activity);
        if let Some(index) = tier.iter().position(|c| c.recent) {
            // A recent session can supersede key ownership, but must still
            // acquire one slot per request.
            tier.swap(0, index);
        }
    }
}

pub(super) fn choose(candidates: &[Candidate]) -> Option<(&Candidate, bool)> {
    let mut spillover = candidates.iter().any(|c| c.bound && c.load >= 100);
    let mut available: Vec<_> = candidates.iter().filter(|c| c.load < 100).collect();
    order(&mut available, false);
    for candidate in available {
        if !candidate.at_capacity {
            return Some((candidate, spillover && !candidate.bound));
        }
        spillover |= candidate.bound;
    }
    // The fallback ranks all eligible accounts again, ignoring load. A
    // load factor can be smaller than the physical concurrency limit.
    let mut all: Vec<_> = candidates.iter().collect();
    order(&mut all, true);
    all.first().map(|&c| (c, spillover && !c.bound))
}

// With batch load disabled, the source removes an unavailable winner and
// ranks the remaining accounts again. Each priority owns its original positions
// in the cost order. Keep its outstanding peers in Key order so a full pool
// does not require sorting and decrypting all accounts once per rejected slot.
pub(super) fn choose_without_load(candidates: &[Candidate]) -> Option<(&Candidate, bool)> {
    let mut base: Vec<_> = candidates.iter().collect();
    base.sort_by(|a, b| {
        (
            a.image_rank,
            a.compact_unknown,
            &a.rate,
            a.priority,
            !a.bound,
            a.last_used,
            &a.id,
        )
            .cmp(&(
                b.image_rank,
                b.compact_unknown,
                &b.rate,
                b.priority,
                !b.bound,
                b.last_used,
                &b.id,
            ))
    });
    let mut first_wait = None;
    let mut bound_full = false;
    for tier in
        base.chunk_by(|a, b| (a.image_rank, a.compact_unknown) == (b.image_rank, b.compact_unknown))
    {
        let mut tried = vec![false; tier.len()];
        if let Some(i) = tier.iter().position(|c| c.recent) {
            let recent = tier[i];
            if !recent.at_capacity {
                return Some((recent, false));
            }
            first_wait.get_or_insert(recent);
            tried[i] = true;
            bound_full = true;
        }
        let mut peers = std::collections::HashMap::<i64, Vec<usize>>::new();
        for (index, candidate) in tier.iter().enumerate() {
            if !tried[index] {
                peers.entry(candidate.priority).or_default().push(index);
            }
        }
        for indices in peers.values_mut() {
            indices.sort_by_key(|&i| std::cmp::Reverse((tier[i].activity, i)));
        }
        for (index, anchor) in tier.iter().enumerate() {
            while !tried[index] {
                let i = peers
                    .get_mut(&anchor.priority)
                    .and_then(Vec::pop)
                    .expect("an untried position has a remaining peer");
                let selected = tier[i];
                if !selected.at_capacity {
                    return Some((selected, bound_full && !selected.bound));
                }
                first_wait.get_or_insert(selected);
                tried[i] = true;
                bound_full |= selected.bound;
            }
        }
    }
    first_wait.map(|c| (c, bound_full && !c.bound))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(id: &str, priority: i64, rate: i64) -> Candidate {
        Candidate {
            id: id.into(),
            priority,
            rate: Some(rate.into()),
            image_rank: 0,
            compact_unknown: false,
            load: 0,
            last_used: None,
            activity: KeyRank::new(0, false, None),
            at_capacity: false,
            bound: false,
            recent: false,
        }
    }

    #[test]
    fn key_owners_reorder_only_the_positions_of_equivalent_peers() {
        let mut cheap = candidate("cheap", 2, 1);
        cheap.activity = KeyRank::new(1, false, None);
        let middle = candidate("middle", 1, 2);
        let mut own = candidate("own", 2, 3);
        own.activity = KeyRank::new(0, true, None);
        own.load = 50;
        let mut accounts = [cheap, middle, own];
        let first = |pool: &[Candidate]| choose(pool).unwrap().0.id.clone();
        assert_eq!(first(&accounts), "own");
        accounts[2].at_capacity = true;
        assert_eq!(first(&accounts), "middle");
        accounts[0].bound = true;
        accounts[0].recent = true;
        assert_eq!(first(&accounts), "cheap");
        accounts[0].compact_unknown = true;
        assert_eq!(first(&accounts), "middle");
    }

    #[test]
    fn without_batch_load_each_failed_pick_is_removed_before_reranking() {
        let mut cheap = candidate("cheap", 2, 1);
        cheap.activity = KeyRank::new(1, false, None);
        let mut middle = candidate("middle", 1, 2);
        middle.at_capacity = true;
        let mut own = candidate("own", 2, 3);
        own.activity = KeyRank::new(0, true, None);
        own.load = 100;
        let mut accounts = [cheap, middle, own];
        assert_eq!(choose(&accounts).unwrap().0.id, "cheap");
        assert_eq!(choose_without_load(&accounts).unwrap().0.id, "own");
        accounts[2].at_capacity = true;
        accounts[1].at_capacity = false;
        // Removing "own" retains the cheaper position for its same-priority
        // peer. Walking the original [own, middle, cheap] order would miss it.
        assert_eq!(choose_without_load(&accounts).unwrap().0.id, "cheap");
        accounts[2].bound = true;
        accounts[2].recent = true;
        let (selected, preserve) = choose_without_load(&accounts).unwrap();
        assert_eq!(selected.id, "cheap");
        assert!(preserve);
        accounts[0].at_capacity = true;
        accounts[1].at_capacity = true;
        assert!(choose_without_load(&accounts).unwrap().0.bound);
    }

    #[test]
    fn separate_load_and_capacity_on_spillover_and_fallback() {
        let mut sticky = candidate("bound", 0, 1);
        sticky.bound = true;
        sticky.recent = true;
        sticky.load = 100;
        let mut accounts = [sticky, candidate("free", 0, 1)];
        let (chosen, preserve) = choose(&accounts).unwrap();
        assert_eq!(chosen.id, "free");
        assert!(preserve);
        accounts[1].load = 110;
        let (fallback, _) = choose(&accounts).unwrap();
        assert!(fallback.bound && !fallback.at_capacity);
        // Both physically full. Short priority has expired: the long-lived
        // binding may win the equal-price wait even with a much higher load.
        accounts[0].recent = false;
        accounts[0].load = 400;
        accounts[0].at_capacity = true;
        accounts[1].at_capacity = true;
        assert!(choose(&accounts).unwrap().0.bound);
        accounts[1].activity = KeyRank::new(0, false, Some(10));
        assert_eq!(choose(&accounts).unwrap().0.id, "free");
    }
}
