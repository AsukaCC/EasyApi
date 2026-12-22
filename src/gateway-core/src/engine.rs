//! Port of the Codex Proxy RS coordinator and retry decision boundary.
//! A logical execution owns the route history. A provider owns one outbound
//! attempt at a time, including its lease and the durable billing receipt.
use crate::policy::Policy;
use std::{collections::HashMap, time::Duration};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    #[default]
    Ordinary,
    Capacity,
    Service,
    Ineligible,
    Stop,
}
#[derive(Default, Clone, Copy)]
pub struct Advice {
    pub reason: Reason,
    pub after: Option<Duration>,
}
#[derive(Default)]
struct Budget {
    per_account: HashMap<String, u8>,
    retries: u8,
    rotations: usize,
}
pub enum Action {
    Wait(Duration),
    Rotate,
    Return,
}
impl Budget {
    fn next(&mut self, p: &Policy, id: &str, advice: Advice, same_account: u8) -> Action {
        if self.retries >= 31 || advice.reason == Reason::Stop {
            return Action::Return;
        }
        let used = self.per_account.entry(id.into()).or_default();
        let limit = match advice.reason {
            Reason::Capacity | Reason::Service => p.same_account_retries,
            Reason::Ordinary => same_account.min(p.same_account_retries),
            _ => 0,
        };
        if *used < limit
            && advice
                .after
                .is_none_or(|d| d <= Duration::from_secs(p.max_retry_after_seconds))
        {
            let delay = advice.after.unwrap_or_else(|| {
                let base = 500u64 << (*used).min(4);
                let ms = if advice.reason == Reason::Service {
                    base.min(2000) + 50 + rand::random::<u64>() % 200
                } else {
                    base
                };
                Duration::from_millis(ms)
            });
            *used += 1;
            self.retries += 1;
            return Action::Wait(delay);
        }
        if advice.reason == Reason::Service {
            return Action::Return;
        }
        if advice.reason != Reason::Ineligible {
            if self.rotations >= p.max_rotations {
                return Action::Return;
            }
            self.rotations += 1;
        }
        self.retries += 1;
        Action::Rotate
    }
}

/// Only a confirmed rejection can be transferred to a new receipt. An
/// ambiguous transport failure returns through the provider's error path.
pub struct Failure {
    pub account: String,
    pub status: Option<u16>,
    pub advice: Advice,
    pub same_account: u8,
    pub replay_safe: bool,
    pub delivered: bool,
    pub may_rotate: bool,
}

#[derive(Default)]
pub struct Execution {
    budget: Budget,
    excluded: Vec<String>,
    last_status: Option<u16>,
}

impl Execution {
    pub fn excluded(&self) -> &[String] {
        &self.excluded
    }

    pub fn last_status(&self) -> Option<u16> {
        self.last_status
    }

    pub fn unavailable(&mut self, policy: &Policy, failure: &Failure) -> bool {
        let unavailable = Failure {
            account: failure.account.clone(),
            advice: Advice::default(),
            same_account: 0,
            ..*failure
        };
        matches!(self.recover(policy, &unavailable), Action::Rotate)
    }

    pub fn recover(&mut self, policy: &Policy, failure: &Failure) -> Action {
        if !failure.replay_safe || failure.delivered || self.excluded.contains(&failure.account) {
            return Action::Return;
        }
        let action = self.budget.next(
            policy,
            &failure.account,
            failure.advice,
            failure.same_account,
        );
        if matches!(action, Action::Rotate) {
            if !failure.may_rotate {
                return Action::Return;
            }
            self.excluded.push(failure.account.clone());
        }
        self.last_status = failure.status;
        action
    }
}

/// Freeze the authorized key and group bindings plus the selected model
/// before the first upstream attempt. SQLite revalidates live permissions.
#[derive(PartialEq, Eq)]
pub struct RouteSnapshot {
    pub key: String,
    pub primary_group: Option<String>,
    pub ordered_groups: Option<String>,
    pub routed_model: String,
    pub selection_model: String,
    pub upstream_model: String,
}

impl RouteSnapshot {
    pub fn matches_or_freeze(self, slot: &mut Option<Self>) -> bool {
        match slot {
            Some(frozen) => self == *frozen,
            None => {
                *slot = Some(self);
                true
            }
        }
    }
}

pub enum Outcome<T, R> {
    Complete(T),
    Rejected(Failure, R),
}

/// The first admission is prepared by the ingress so it can publish the
/// request ID before handing the stream to a supervised worker.
pub trait Provider {
    type Dispatch;
    type Response;
    type Rejection;
    type Error;

    fn attempt(
        &mut self,
        selected: Self::Dispatch,
        last_status: Option<u16>,
    ) -> impl Future<Output = Result<Outcome<Self::Response, Self::Rejection>, Self::Error>> + Send;

    fn replace(
        &mut self,
        rejected: Self::Rejection,
        failure: Failure,
        action: Action,
        execution: &mut Execution,
    ) -> impl Future<Output = Result<Self::Dispatch, Self::Error>> + Send;
}

pub async fn execute<P: Provider>(
    policy: &Policy,
    mut provider: P,
    mut selected: P::Dispatch,
) -> Result<P::Response, P::Error> {
    let mut execution = Execution::default();
    loop {
        match provider.attempt(selected, execution.last_status()).await? {
            Outcome::Complete(response) => return Ok(response),
            Outcome::Rejected(failure, receipt) => {
                let action = execution.recover(policy, &failure);
                selected = provider
                    .replace(receipt, failure, action, &mut execution)
                    .await?;
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_never_rotates_and_overlong_retry_after_is_not_shortened() {
        let policy = Policy::default();
        let advice = Advice {
            reason: Reason::Service,
            after: Some(Duration::from_secs(241)),
        };
        let mut budget = Budget::default();
        assert!(matches!(
            budget.next(&policy, "a", advice, 3),
            Action::Return
        ));
        let capacity = Advice {
            reason: Reason::Capacity,
            ..advice
        };
        assert!(matches!(
            budget.next(&policy, "a", capacity, 3),
            Action::Rotate
        ));
    }

    #[test]
    fn per_account_and_overall_bounds_are_independent() {
        let policy = Policy {
            same_account_retries: 1,
            max_rotations: 1,
            ..Default::default()
        };
        let mut budget = Budget::default();
        let capacity = Advice {
            reason: Reason::Capacity,
            after: Some(Duration::from_millis(350)),
        };
        for id in ["a", "b"] {
            assert!(
                matches!(budget.next(&policy,id,capacity,0),Action::Wait(t) if t==Duration::from_millis(350))
            );
            let next = budget.next(&policy, id, capacity, 0);
            assert_eq!(matches!(next, Action::Rotate), id == "a");
        }
        let quota = Advice {
            reason: Reason::Ineligible,
            after: None,
        };
        for _ in 3..31 {
            assert!(matches!(
                budget.next(&policy, "c", quota, 0),
                Action::Rotate
            ));
        }
        assert!(matches!(
            budget.next(&policy, "d", quota, 0),
            Action::Return
        ));
    }
}
