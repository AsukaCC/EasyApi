//! Freeze the user's rate and discount plan across retries.
use super::{Error, Result};
use crate::accounts::profit_control::Gate;
use crate::groups::{self, FrozenDiscount};
use chrono::{DateTime, Utc};
use sqlx::SqliteConnection;

pub(super) struct RequestPricing {
    pub at: DateTime<Utc>,
    pub vetoes: Vec<String>,
}

impl RequestPricing {
    pub(super) fn now() -> Self {
        Self {
            at: std::time::SystemTime::now().into(),
            vetoes: Vec::new(),
        }
    }
}

#[derive(Clone)]
pub(super) struct UserPrice {
    owner: String,
    group: Option<String>,
    pub rate_e8: i64,
    pub rule: Option<FrozenDiscount>,
    pub eligible: std::sync::Arc<groups::Discounts>,
}

impl UserPrice {
    pub(super) fn ranked(owner: &str, group: &str, plan: &groups::RatePlan) -> Self {
        Self {
            owner: owner.into(),
            group: Some(group.into()),
            rate_e8: plan.base_e8,
            rule: plan.discount.clone(),
            eligible: plan.eligible.clone(),
        }
    }
}

pub(super) async fn account_eligible(
    db: &mut SqliteConnection,
    account: &str,
    gate: &Gate,
) -> Result<bool> {
    let rate = sqlx::query_scalar::<_, Option<i64>>(
        "SELECT CASE WHEN typeof(rate_units)='integer' THEN rate_units END FROM upstream_account_data WHERE account_id=?",
    ).bind(account).fetch_optional(db).await;
    match rate {
        Ok(Some(rate)) => Ok(gate.allows(rate)),
        Ok(None) => {
            gate.refresh_failed(account);
            Ok(false)
        }
        Err(error) => {
            gate.refresh_failed(account);
            Err(error.into())
        }
    }
}

pub(super) fn record_veto(excluded: &mut Vec<String>, id: String) -> Result<()> {
    excluded.push(id);
    if excluded.len() >= 10 {
        return Err(Error::new(
            503,
            "api_error",
            "No available accounts: all candidates rejected by group profit control",
        ));
    }
    Ok(())
}
