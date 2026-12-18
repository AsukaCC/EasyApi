//! Import-only support for historical redemption receipts.
use super::crypto;
use crate::Store;
use chrono::DateTime;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Deserialize, Serialize)]
struct Outcome {
    outcome: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    reason: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    cleared: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cooldown_until: Option<DateTime<chrono::FixedOffset>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    credits: Option<Value>,
    #[serde(default)]
    replayed: bool,
}
fn allowed_outcome(s: &str) -> bool {
    matches!(
        s,
        "reset" | "already_used" | "not_limited" | "cooldown" | "ineligible"
    )
}
fn allowed_reason(s: &str) -> bool {
    matches!(
        s,
        "no_grant"
            | "unknown_grant"
            | "not_next_grant"
            | "grant_id_required"
            | "tenure"
            | "other_experiment"
            | "authorization_rejected"
            | "claim_unconfirmed"
            | "upstream_unavailable"
            | "result_persistence_failed"
    )
}

impl Store {
    // Legacy replies have already been projected to this public card format. Decode the
    // individual fields again before sealing so arbitrary nested JSON cannot enter a replay.
    pub fn protect_claude_reset_receipt(
        &self,
        key: &str,
        fingerprint: &str,
        raw: &str,
    ) -> anyhow::Result<Option<Vec<u8>>> {
        #[derive(Deserialize, Serialize)]
        struct Credit {
            label: String,
            resets_left: i64,
            clears: Vec<String>,
            percent_used: std::collections::BTreeMap<String, f64>,
            blocking: Option<Vec<String>>,
            use_requires_limit: bool,
            redeemable: bool,
            #[serde(skip_serializing_if = "Option::is_none")]
            starts_at: Option<DateTime<chrono::FixedOffset>>,
            #[serde(skip_serializing_if = "Option::is_none")]
            expires_at: Option<DateTime<chrono::FixedOffset>>,
        }
        #[derive(Deserialize, Serialize)]
        struct Card {
            eligible: bool,
            available_count: i64,
            credits: Vec<Credit>,
            fetched_at: DateTime<chrono::FixedOffset>,
            #[serde(skip_serializing_if = "Option::is_none")]
            cooldown_until: Option<DateTime<chrono::FixedOffset>>,
            #[serde(skip_serializing_if = "Option::is_none")]
            weekly_resets_at: Option<DateTime<chrono::FixedOffset>>,
        }
        // Go may truncate a successful stored body. Its consumed key still has to
        // migrate, even when no valid reply can be replayed.
        let Ok(mut outcome) = serde_json::from_str::<Outcome>(raw) else {
            return Ok(None);
        };
        if !(allowed_outcome(&outcome.outcome) || outcome.outcome == "unknown")
            || !(outcome.reason.is_empty() || allowed_reason(&outcome.reason))
            || !outcome.cleared.iter().all(|v| {
                matches!(
                    v.as_str(),
                    "five_hour" | "seven_day" | "seven_day_overage_included"
                )
            })
        {
            return Ok(None);
        }
        if let Some(value) = outcome.credits.take() {
            let Ok(card) = serde_json::from_value::<Card>(value) else {
                return Ok(None);
            };
            outcome.credits = Some(serde_json::to_value(card)?);
        }
        let value = json!(outcome);
        let aad = format!("claude-reset:{key}:{fingerprint}");
        let envelope = crypto::seal_bytes(&self.1, &aad, &serde_json::to_vec(&value)?)
            .map_err(|_| anyhow::anyhow!("cannot protect Claude reset receipt"))?;
        let check: Value = crypto::open_json(&self.1, &aad, &envelope)
            .map_err(|_| anyhow::anyhow!("cannot read back Claude reset receipt"))?;
        anyhow::ensure!(
            check == value,
            "Claude reset receipt differs after encryption"
        );
        Ok(Some(envelope))
    }
}
