//! Persist source buckets as fixed-scale decimal text. Never ask SQLite to sum or cast them.
mod affiliate_refund;
pub(crate) use affiliate_refund::available_affiliate_quota;
mod amount;
pub use affiliate_refund::{
    AffiliateReservation, capture_affiliate_reservation, release_affiliate_reservation,
    reserve_affiliate_reversal, settle_imported_affiliate_reversal,
};
mod debit;
mod refund_funds;
pub use refund_funds::{RefundFunds, reserve_refund_funds, settle_refund_funds};
mod refund_hold;
mod refund_settlement;
pub use refund_hold::{RefundHold, reserve_refund_points};
pub use refund_settlement::{
    settle_imported_affiliate_hold, settle_imported_refund_points, settle_refund_points,
};
mod imported_subscription;
pub(crate) use imported_subscription::{ImportedSubscriptionPayment, SubscriptionWalletResult};
mod subscription_hold;
mod subscription_settlement;
pub use subscription_hold::reserve_subscription_order;
pub use subscription_settlement::{HoldSettlement, settle_subscription_hold};
mod low_notice;
pub use low_notice::delivery::run_balance_alerts;
mod tiers;
pub use amount::Amount;
pub use debit::{DebitOutcome, UsageDebit, apply_usage_debit};
pub(crate) use debit::{consume_grants, usage_wallet_ready};
use serde_json::{Value, json};
pub(crate) use tiers::valid_recharge_tiers;
pub use tiers::{recharge_tiers, tier_values};

#[derive(sqlx::FromRow, PartialEq, Eq)]
pub struct Balances {
    pub recharge_balance: String,
    pub bonus_balance: String,
    pub frozen_recharge_balance: String,
    pub frozen_bonus_balance: String,
    pub total_recharged: String,
}

impl Balances {
    pub fn amounts(&self) -> Option<[Amount; 5]> {
        let parse = Amount::canonical;
        let amounts = [
            parse(&self.recharge_balance)?,
            parse(&self.bonus_balance)?,
            parse(&self.frozen_recharge_balance)?,
            parse(&self.frozen_bonus_balance)?,
            parse(&self.total_recharged)?,
        ];
        (amounts[2] >= Amount::default() && amounts[3] >= Amount::default()).then_some(amounts)
    }
    pub(crate) fn summary(&self) -> Option<Value> {
        let [recharge, bonus, frozen_recharge, frozen_bonus, recharged] = self.amounts()?;
        let mut net = recharge;
        net.add(bonus)?;
        let mut total = net;
        total.add(frozen_recharge)?;
        total.add(frozen_bonus)?;
        Some(
            json!({"recharge_balance":recharge.number(),"bonus_balance":bonus.number(),"frozen_recharge_balance":frozen_recharge.number(),"frozen_bonus_balance":frozen_bonus.number(),"total_recharged":recharged.number(),"available_balance":net.positive().number(),"overdraft_amount":net.debt().number(),"total_balance":total.number(),"next_expiring_bonus_amount":0}),
        )
    }
}
