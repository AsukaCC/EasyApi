//! Per-installation, per-scheduling-group observations of profit admission.
use crate::{Store, settings::ops::system_logs::Sink};
use serde::Serialize;
use serde_json::json;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const INTERVAL: Duration = Duration::from_secs(300);

#[derive(Default)]
pub(crate) struct Registry(Mutex<HashMap<(String, String), Arc<Group>>>);

struct Group {
    id: String,
    platform: String,
    activity: Mutex<Activity>,
}

#[derive(Default)]
struct Activity {
    totals: Totals,
    last: Option<Instant>,
}

#[derive(Clone, Copy, Default, Serialize)]
struct Totals {
    installs_total: u64,
    veto_threshold_total: u64,
    veto_invalid_account_rate_total: u64,
    refresh_failure_total: u64,
}

enum Event {
    Install,
    Threshold,
    InvalidRate,
    RefreshFailure,
}

impl Activity {
    fn update(&mut self, event: Event, now: Instant) -> Option<Totals> {
        let count = match event {
            Event::Install => &mut self.totals.installs_total,
            Event::Threshold => &mut self.totals.veto_threshold_total,
            Event::InvalidRate => &mut self.totals.veto_invalid_account_rate_total,
            Event::RefreshFailure => &mut self.totals.refresh_failure_total,
        };
        *count = count.saturating_add(1);
        if self
            .last
            .is_some_and(|last| now.saturating_duration_since(last) < INTERVAL)
        {
            return None;
        }
        self.last = Some(now);
        Some(self.totals)
    }
}

#[derive(Clone)]
pub(crate) struct Gate {
    group: Arc<Group>,
    sink: Arc<Sink>,
    threshold_e16: i128,
    pub max_rate_e4: i64,
}

impl Gate {
    pub(crate) fn install(
        store: &Store,
        id: &str,
        platform: &str,
        threshold_e16: i128,
        max_rate_e4: i64,
    ) -> Self {
        let group = store
            .2
            .profit_control
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry((platform.to_owned(), id.to_owned()))
            .or_insert_with(|| {
                Arc::new(Group {
                    id: id.to_owned(),
                    platform: platform.to_owned(),
                    activity: Mutex::default(),
                })
            })
            .clone();
        let gate = Self {
            group,
            sink: store.2.system_logs.clone(),
            threshold_e16,
            max_rate_e4,
        };
        gate.observe(Event::Install);
        gate
    }

    pub(crate) fn allows(&self, rate: Option<i64>) -> bool {
        match rate {
            Some(rate) if (0..=self.max_rate_e4).contains(&rate) => true,
            Some(rate) if rate >= 0 => {
                self.observe(Event::Threshold);
                false
            }
            _ => {
                self.observe(Event::InvalidRate);
                false
            }
        }
    }

    pub(crate) fn refresh_failed(&self, account: &str) {
        self.sink
            .profit_refresh_failure(&self.group.id, &self.group.platform, account);
        self.observe(Event::RefreshFailure);
    }

    fn observe(&self, event: Event) {
        let sample = self
            .group
            .activity
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .update(event, Instant::now());
        if let Some(totals) = sample {
            let mut fields = json!(totals);
            fields["group_id"] = json!(self.group.id);
            fields["platform"] = json!(self.group.platform);
            fields["threshold"] = json!(crate::groups::point_number(self.threshold_e16, 16));
            self.sink.profit_activity(fields);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activity_samples_once_per_window_and_accumulates_every_evaluation() {
        let start = Instant::now();
        let mut activity = Activity::default();
        assert_eq!(
            activity
                .update(Event::Install, start)
                .unwrap()
                .installs_total,
            1
        );
        for event in [
            Event::Threshold,
            Event::Threshold,
            Event::InvalidRate,
            Event::RefreshFailure,
        ] {
            assert!(
                activity
                    .update(event, start + INTERVAL - Duration::from_millis(1))
                    .is_none()
            );
        }
        let totals = activity.update(Event::Install, start + INTERVAL).unwrap();
        assert_eq!(
            (
                totals.installs_total,
                totals.veto_threshold_total,
                totals.veto_invalid_account_rate_total,
                totals.refresh_failure_total
            ),
            (2, 2, 1, 1)
        );
        assert!(activity.update(Event::Install, start + INTERVAL).is_none());
    }
}
