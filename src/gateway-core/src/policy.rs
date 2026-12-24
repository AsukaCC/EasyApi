//! Immutable OpenAI routing policy. Monetary and authorization checks stay in SQLite.
use chrono::{Datelike, Timelike};
use serde::Deserialize;

#[derive(Clone, Copy, Default, Deserialize, serde::Serialize, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Strategy {
    #[default]
    Smart,
    RoundRobin,
    Sticky,
    QuotaResetPriority,
}

#[derive(Clone, Copy, Default, Deserialize, serde::Serialize, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Affinity {
    Relaxed,
    Preferred,
    #[default]
    Strict,
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct Shift {
    #[serde(default)]
    pub accounts: Vec<String>,
    #[serde(default)]
    pub groups: Vec<String>,
    days: Vec<u32>,
    start_minute: u32,
    end_minute: u32,
}

#[derive(Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Policy {
    pub strategy: Strategy,
    pub affinity: Affinity,
    pub session_hours: u64,
    pub weights: [f64; 6],
    pub reset_windows: [f64; 3],
    pub tolerance_minutes: u32,
    pub same_account_retries: u8,
    pub max_rotations: usize,
    pub max_retry_after_seconds: u64,
    pub key_concurrency: u32,
    pub key_rpm: u32,
    pub diagnostics: bool,
    pub keep_off_shift_sessions: bool,
    #[serde(deserialize_with = "zone", serialize_with = "serialize_zone")]
    pub timezone: chrono_tz::Tz,
    pub shifts: Vec<Shift>,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            strategy: Strategy::Smart,
            affinity: Affinity::Strict,
            session_hours: 24,
            weights: [1., 0.8, 1., 0.5, 0., 0.],
            reset_windows: [0.; 3],
            tolerance_minutes: 0,
            same_account_retries: 3,
            max_rotations: 3,
            max_retry_after_seconds: 240,
            key_concurrency: 0,
            key_rpm: 0,
            diagnostics: false,
            keep_off_shift_sessions: true,
            timezone: chrono_tz::UTC,
            shifts: Vec::new(),
        }
    }
}
impl Policy {
    pub fn validate(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            (1..=720).contains(&self.session_hours)
                && self.same_account_retries <= 31
                && self.max_rotations <= 31
                && self.tolerance_minutes <= 1440
                && self.max_retry_after_seconds <= u32::MAX as u64,
            "invalid OpenAI gateway limits"
        );
        anyhow::ensure!(
            self.weights
                .iter()
                .chain(&self.reset_windows)
                .all(|&w| (0.0..=10.).contains(&w) && (w * 10.).round() / 10. == w)
                && self.weights.iter().any(|&w| w > 0.),
            "invalid OpenAI scheduling weights"
        );
        for shift in &self.shifts {
            anyhow::ensure!(
                !shift.days.is_empty()
                    && shift.days.iter().all(|d| (1..=7).contains(d))
                    && (!shift.accounts.is_empty() || !shift.groups.is_empty())
                    && shift
                        .accounts
                        .iter()
                        .chain(&shift.groups)
                        .all(|s| !s.trim().is_empty())
                    && shift.start_minute < 1440
                    && shift.end_minute <= 1440
                    && shift.start_minute != shift.end_minute,
                "invalid OpenAI shift"
            );
        }
        Ok(())
    }

    pub fn on_duty(&self, id: &str, groups: &[String], now: chrono::DateTime<chrono::Utc>) -> bool {
        let local = now.with_timezone(&self.timezone);
        let minute = local.hour() * 60 + local.minute();
        let day = local.weekday().number_from_monday();
        let mut scheduled = false;
        for shift in &self.shifts {
            if !shift.accounts.iter().any(|s| s == id)
                && !shift.groups.iter().any(|s| groups.contains(s))
            {
                continue;
            }
            scheduled = true;
            let (start, end) = (shift.start_minute, shift.end_minute);
            if (shift.days.contains(&day) && minute >= start && (end < start || minute < end))
                || (end < start && minute < end && shift.days.contains(&((day + 5) % 7 + 1)))
            {
                return true;
            }
        }
        !scheduled
    }
}

fn serialize_zone<S: serde::Serializer>(
    value: &chrono_tz::Tz,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(value.name())
}

fn zone<'de, D: serde::Deserializer<'de>>(d: D) -> Result<chrono_tz::Tz, D::Error> {
    String::deserialize(d)?
        .parse()
        .map_err(serde::de::Error::custom)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn midnight_belongs_to_start_day_and_end_is_exclusive() {
        let p = Policy {
            shifts: vec![Shift {
                accounts: vec![],
                groups: vec!["g".into()],
                days: vec![7],
                start_minute: 1320,
                end_minute: 120,
            }],
            ..Default::default()
        };
        let monday = chrono::DateTime::parse_from_rfc3339("2026-12-14T01:59:00Z")
            .unwrap()
            .to_utc();
        assert!(p.on_duty("a", &["g".into()], monday));
        let end = monday + chrono::Duration::minutes(1);
        assert!(!p.on_duty("a", &["g".into()], end));
        assert!(p.on_duty("a", &[], end));
    }
}
