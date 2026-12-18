//! Normal-mode increments for one call, quantized like UsageBillingCommand.
//! These are independent projections against the candidate's current balances.
use super::{BillingRoute, Funding, number, snapshot_string};
use crate::wallet::Amount;
use anyhow::{Context, Result};
use serde::Serialize;
use serde_json::Value;

#[derive(Default, Serialize)]
pub(super) struct Summary {
    projected_quotes: u64,
    unavailable_quotes: u64,
    totals: Charges,
}

#[derive(Default, Serialize)]
pub(super) struct Charges {
    wallet: Amount,
    subscription: Amount,
    key_quota: Amount,
    key_rate_windows: Amount,
    account_quota: Amount,
}

impl Summary {
    pub(super) fn record(&mut self, charges: Option<Charges>) -> Result<()> {
        let Some(charges) = charges else {
            self.unavailable_quotes += 1;
            return Ok(());
        };
        for (total, increment) in [
            (&mut self.totals.wallet, charges.wallet),
            (&mut self.totals.subscription, charges.subscription),
            (&mut self.totals.key_quota, charges.key_quota),
            (&mut self.totals.key_rate_windows, charges.key_rate_windows),
            (&mut self.totals.account_quota, charges.account_quota),
        ] {
            total
                .add(increment)
                .context("Live projected posting total out of range")?;
        }
        self.projected_quotes += 1;
        Ok(())
    }
}

fn positive_limit(snapshot: &Value, keys: &[&str]) -> Option<bool> {
    let mut enabled = false;
    for &key in keys {
        if !snapshot[key].is_null() {
            enabled |= number(snapshot[key].as_number()?)? > 0;
        }
    }
    Some(enabled)
}

const KEY_WINDOWS: &[&str] = &[
    "APIKeyRateLimit5h",
    "APIKeyRateLimit1d",
    "APIKeyRateLimit7d",
];

#[derive(Default, Serialize)]
pub(super) struct SimpleSummary {
    projected_quotes: u64,
    unavailable_quotes: u64,
    key_rate_windows_if_enabled: Amount,
}

impl SimpleSummary {
    pub(super) fn record(&mut self, amount: Option<Amount>) -> Result<()> {
        if let Some(amount) = amount {
            self.key_rate_windows_if_enabled
                .add(amount)
                .context("simple-mode Live window total out of range")?;
            self.projected_quotes += 1;
        } else {
            self.unavailable_quotes += 1;
        }
        Ok(())
    }
}

// Simple mode exits before applying a dynamic rule. With window billing
// disabled the original service only writes the usage history.
pub(super) fn simple_windows(
    snapshot: &Value,
    funding: &Funding,
    initial: Amount,
) -> Option<Amount> {
    if !matches!(funding, Funding::Wallet | Funding::Linked { .. }) {
        return None;
    }
    Some(if positive_limit(snapshot, KEY_WINDOWS)? {
        initial
    } else {
        Amount::default()
    })
}

pub(super) fn charges(
    snapshot: &Value,
    funding: &Funding,
    route: &BillingRoute,
    actual: Amount,
    dynamic: bool,
    initially_positive: bool,
    account_quota_amount: impl FnOnce() -> Option<Amount>,
) -> Option<Charges> {
    if !matches!(route, BillingRoute::Wallet | BillingRoute::Subscription) {
        return None;
    }
    let limited_key = positive_limit(snapshot, &["APIKeyQuota"])?;
    let metered_windows = positive_limit(snapshot, KEY_WINDOWS)?;
    let account_type = snapshot_string(snapshot, "AccountType")?;
    let limited_account = positive_limit(
        snapshot,
        &[
            "AccountQuotaLimit",
            "AccountQuotaDailyLimit",
            "AccountQuotaWeeklyLimit",
        ],
    )?;
    let zero = Amount::default();
    Some(Charges {
        wallet: if funding.uses_wallet() && initially_positive {
            actual
        } else {
            zero
        },
        subscription: if funding.subscription_charge(dynamic) {
            actual
        } else {
            zero
        },
        key_quota: if initially_positive && limited_key {
            actual
        } else {
            zero
        },
        key_rate_windows: if initially_positive && metered_windows {
            actual
        } else {
            zero
        },
        account_quota: if matches!(account_type, "apikey" | "bedrock") && limited_account {
            account_quota_amount()?
        } else {
            zero
        },
    })
}
