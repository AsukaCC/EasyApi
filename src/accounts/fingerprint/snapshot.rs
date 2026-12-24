use crate::accounts::{Error, Result};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::modeltrace::Fingerprint;

#[derive(Serialize, Deserialize)]
pub(super) struct Snapshot {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    system_test: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    api_key_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    group_id: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    resolved_protocol: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    user_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    protocol: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    reasoning_effort: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    source: String,
    #[serde(default)]
    id: String,
    #[serde(default)]
    model: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    sampling_mode: String,
    #[serde(default)]
    completed: i64,
    #[serde(default)]
    valid: i64,
    #[serde(default)]
    total: i64,
    #[serde(default = "zero")]
    started_at: DateTime<Utc>,
    #[serde(default = "zero")]
    expires_at: DateTime<Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    finished_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    error: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    queue_reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Fingerprint>,
}
fn zero() -> DateTime<Utc> {
    DateTime::from_timestamp(-62135596800, 0).expect("Go zero time")
}
pub(super) const RETENTION: Duration = Duration::days(7);

impl Snapshot {
    pub(super) fn redact_for(&mut self, owner: &str) {
        if self.user_id != owner {
            self.api_key_id.clear();
        }
        self.user_id.clear();
        self.group_id = None;
    }

    pub(super) fn parse(mut raw: Value) -> Result<Self> {
        if let Some(object) = raw.as_object_mut() {
            object.retain(|_, v| !v.is_null());
        }
        serde_json::from_value(raw).map_err(|_| Error::Storage)
    }

    pub(super) fn visible(raw: Value, now: DateTime<Utc>) -> Result<Option<Self>> {
        if raw.is_null() {
            return Ok(None);
        }
        let mut s = Self::parse(raw)?;
        let end = s.finished_at.unwrap_or(if s.expires_at == zero() {
            s.started_at
        } else {
            s.expires_at
        });
        let start = if s.sampling_mode == "independent" {
            s.started_at
        } else {
            end
        };
        if start <= now - RETENTION {
            return Ok(None);
        }
        if matches!(s.status.as_str(), "waiting" | "queued" | "running") && s.expires_at <= now {
            s.status = "failed".into();
            s.error = "interrupted".into();
            s.finished_at = Some(end);
        }
        Ok(Some(s))
    }
}

#[test]
fn scoped_snapshot_only_exposes_the_owners_key_reference() {
    for (actor, own) in [("owner", true), ("other", false)] {
        let mut snapshot:Snapshot=serde_json::from_value(serde_json::json!({"api_key_id":"key-reference","user_id":"owner","group_id":"group","model":"sample"})).unwrap();
        snapshot.redact_for(actor);
        let public = serde_json::to_value(snapshot).unwrap();
        assert_eq!(public.get("api_key_id").is_some(), own);
        assert!(public.get("user_id").is_none() && public.get("group_id").is_none());
        assert_eq!(public["model"], "sample");
    }
}
