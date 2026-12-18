//! Keep unresolved financial inputs after a source control mapping expires.
use super::{BillingEvidence, Identity, UsageMatch};
use anyhow::{Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, sqlx::FromRow)]
pub(super) struct Counts {
    none_observed: i64,
    observed: i64,
    unknown: i64,
}

impl Counts {
    pub(super) fn observe(&mut self, input: &Value) -> Result<()> {
        match input["receipt_state"].as_str() {
            Some("none_observed") => self.none_observed += 1,
            Some("observed") => self.observed += 1,
            Some("unknown") => self.unknown += 1,
            _ => anyhow::bail!("invalid Live receipt evidence"),
        }
        Ok(())
    }

    pub(super) async fn verify(&self, db: &mut SqliteConnection) -> Result<()> {
        let actual: Self = sqlx::query_as(
            "SELECT count(*) FILTER(WHERE receipt_state='none_observed') AS none_observed,
                    count(*) FILTER(WHERE receipt_state='observed') AS observed,
                    count(*) FILTER(WHERE receipt_state='unknown') AS unknown
             FROM legacy_live_billing_inputs",
        )
        .fetch_one(db)
        .await?;
        ensure!(*self == actual, "pending Live billing inventory differs");
        Ok(())
    }
}

pub(super) struct Fields<'a> {
    pub snapshot: Option<&'a [u8]>,
    pub subscription: Option<&'a [u8]>,
    pub model: Option<&'a [u8]>,
    pub endpoint: Option<&'a [u8]>,
    pub agent: Option<&'a [u8]>,
    pub ip: Option<&'a [u8]>,
    pub lease: Option<&'a [u8]>,
}

// Do not discard malformed source bytes or conflate a missing Redis field with "".
// Only these explicitly selected fields enter the encrypted financial archive.
fn field(bytes: Option<&[u8]>) -> Value {
    match bytes {
        None => Value::Null,
        Some(b) => match std::str::from_utf8(b) {
            Ok(text) => text.into(),
            Err(_) => json!({"base64":STANDARD.encode(b)}),
        },
    }
}

// Live settlement supplies only the recorded model to the account forwarding
// resolver. Seal the resulting name, keeping other account rules out of the archive.
fn billing_model(model: Option<&[u8]>, forwarding: Option<&str>) -> Option<String> {
    let model = std::str::from_utf8(model?).ok()?.trim();
    if model.is_empty() {
        return None;
    }
    // The legacy reader ignores non-string targets, including alongside valid rules.
    // None means the account could not be resolved in the source database.
    let raw: Value = serde_json::from_str(forwarding?).ok()?;
    let mut rules = BTreeMap::new();
    if let Value::Object(entries) = raw {
        for (source, target) in entries {
            if let Value::String(name) = target {
                rules.insert(source, name);
            }
        }
    }
    Some(
        easyapi::resolve_legacy_openai_forwarding(&rules, model)
            .unwrap_or(model)
            .to_owned(),
    )
}

// The three account limits may be JSON numbers or decimal strings. A missing
// limit is zero in the source service. Unreadable financial data stays pending.
fn hydrated_snapshot(raw: &str) -> Option<Value> {
    let mut snapshot: Value = serde_json::from_str(raw).ok()?;
    for field in [
        "AccountQuotaLimit",
        "AccountQuotaDailyLimit",
        "AccountQuotaWeeklyLimit",
    ] {
        let value = snapshot.get_mut(field)?;
        let raw = match value {
            Value::Null => "0",
            Value::Number(n) => n.as_str(),
            Value::String(s) => s.trim(),
            _ => return None,
        };
        if raw.len() > 128 {
            return None;
        }
        let decimal: bigdecimal::BigDecimal = raw.parse().ok()?;
        if decimal.fractional_digit_count().unsigned_abs() > 128 {
            return None;
        }
        *value = Value::Number(decimal.normalized().to_string().parse().ok()?);
    }
    Some(snapshot)
}

impl Fields<'_> {
    pub(super) fn capture(
        self,
        identity: &Identity<'_>,
        usage: &UsageMatch,
        billing: &BillingEvidence,
        sampled_ms: i64,
    ) -> Value {
        let current = usage.current_fingerprint.is_some();
        let archived = usage.archived_fingerprint.is_some();
        let state = if current || archived || usage.records > 0 || usage.non_live_usage_on_same_key
        {
            "observed"
        } else if billing.current_table_present
            && billing.archive_table_present
            && usage.key_owner_matches == Some(true)
            && !usage.other_key_billing_receipt
            && !usage.other_key_usage
        {
            "none_observed"
        } else {
            "unknown"
        };
        // The fixed service stores billing_snapshot as JSON text. Preserve that
        // representation, including decimal precision, explicit nulls and rate plans.
        json!({
            "call_hash":identity.hash,"key_id":identity.api_key_id,"user_id":identity.user_id,
            "source_account_id":identity.account_id,"entry_group":identity.entry_group,
            "entry_group_known":identity.entry_group_known,
            "lease_hash":self.lease.filter(|id| !id.is_empty()).map(|id| hex::encode(Sha256::digest(id))),
            "created_ms":identity.created_ms,"expires_ms":identity.expires_ms,"sampled_ms":sampled_ms,
            "controller":identity.controller,"receipt_state":state,
            "plain_openai_account":usage.openai_forwarding.as_deref().map(|raw| !usage.shadow_account && raw=="{}"),
            "billing_model":billing_model(self.model,usage.openai_forwarding.as_deref()),
            "billing_snapshot":field(self.snapshot),"subscription_id":field(self.subscription),
            "hydrated_billing_snapshot":usage.hydrated_snapshot.as_deref().and_then(hydrated_snapshot),
            "model":field(self.model),"inbound_endpoint":field(self.endpoint),
            "user_agent":field(self.agent),"ip_address":field(self.ip),
            "source_evidence":{"current_table":billing.current_table_present,"archive_table":billing.archive_table_present,
                "current_receipt":current,"archived_receipt":archived,"live_usage_rows":usage.records,"zero_token_and_image_meters":usage.zero_token_image_meters,
                "video_meter_present":usage.video_meter_present,"zero_token_and_image_costs":usage.zero_token_image_costs,
                "call_details_match":(usage.records==1 && usage.matching==1)
                    .then(|| usage.matches_call_details(self.model,self.endpoint)),
                "account_rate_matches":match usage.account_rate() {
                    super::AccountRateMatch::Same => Some(true),
                    super::AccountRateMatch::Different | super::AccountRateMatch::Invalid => Some(false),
                    super::AccountRateMatch::Missing => None,
                }.filter(|_| usage.records==1 && usage.matching==1),
                "identity_matches":usage.matching,"non_live_usage_on_key":usage.non_live_usage_on_same_key,
                "billing_receipt_on_other_key":usage.other_key_billing_receipt,
                "live_usage_on_other_key":usage.other_key_usage,"key_owner_matches":usage.key_owner_matches,
                "key_deleted_after_usage":usage.key_deleted_after_usage}
        })
    }
}
