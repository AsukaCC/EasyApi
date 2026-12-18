use super::{Error, Result, Value, units};
use num_bigint_dig::BigInt;
use num_traits::ToPrimitive;

pub(super) struct Totals {
    principal: i128,
    fee: i128,
    base: i128,
    bonus: i128,
    refunded: i128,
    previous_fee: i128,
    previous_gateway: i128,
    reversed_base: i128,
    reversed_bonus: i128,
}

pub(super) struct Deltas {
    pub fee: i128,
    pub charge: i128,
    pub gateway: i128,
    pub base: i128,
    pub bonus: i128,
}

// shopspring/decimal divides at sixteen places before the final money or points rounding.
fn proportional(total: i128, part: i128, whole: i128, scale: u32) -> i128 {
    if total == 0 || part == 0 {
        return 0;
    }
    if part == whole {
        return total;
    }
    let extra = 10_i128.pow(16 - scale);
    let n = BigInt::from(total) * BigInt::from(part) * BigInt::from(extra);
    let intermediate = (n + BigInt::from(whole / 2)) / BigInt::from(whole);
    ((intermediate + BigInt::from(extra / 2)) / BigInt::from(extra))
        .to_i128()
        .expect("proportion is bounded by the input total")
}

impl Totals {
    pub fn read(doc: &Value) -> Result<Self> {
        let mut principal = units(doc, "principal_amount", 2)?;
        let (fee, base, bonus) = if principal <= 0 {
            principal = units(doc, "gateway_base_amount", 2)?;
            if principal <= 0 {
                return Err(Error::Protected(
                    "REFUND_SNAPSHOT_MISSING",
                    "order does not contain an immutable RMB principal snapshot",
                ));
            }
            (
                (units(doc, "pay_amount", 2)? - principal).max(0),
                units(doc, "amount", 8)?,
                0,
            )
        } else {
            (
                units(doc, "fee_amount", 2)?,
                units(doc, "base_points", 8)?,
                units(doc, "bonus_points", 8)?,
            )
        };
        Ok(Self {
            principal,
            fee,
            base,
            bonus,
            refunded: units(doc, "refunded_principal_amount", 2)?,
            previous_fee: units(doc, "refunded_fee_amount", 2)?,
            previous_gateway: units(doc, "refunded_gateway_amount", 2)?,
            reversed_base: units(doc, "reversed_base_points", 8)?,
            reversed_bonus: units(doc, "reversed_bonus_points", 8)?,
        })
    }
    pub fn remaining(&self) -> i128 {
        self.principal - self.refunded
    }
    pub fn target(&self, total: i128, increment: i128) -> i128 {
        proportional(total, self.refunded + increment, self.principal, 8)
    }
    pub fn deltas(&self, principal: i128, rate: i128) -> Option<Deltas> {
        if principal <= 0
            || principal > self.remaining()
            || !(0..=10_000).contains(&rate)
            || [
                self.fee,
                self.base,
                self.bonus,
                self.refunded,
                self.previous_fee,
                self.previous_gateway,
                self.reversed_base,
                self.reversed_bonus,
            ]
            .into_iter()
            .any(|x| x < 0)
            || self.refunded + self.previous_fee < self.previous_gateway
            || proportional(self.fee, self.refunded, self.principal, 2) != self.previous_fee
            || self.target(self.base, 0) != self.reversed_base
            || self.target(self.bonus, 0) != self.reversed_bonus
        {
            return None;
        }
        let fee = proportional(self.fee, self.refunded + principal, self.principal, 2)
            - self.previous_fee;
        let charge = (principal * rate + 5_000) / 10_000;
        let gateway = principal + fee - charge;
        (gateway > 0).then(|| Deltas {
            fee,
            charge,
            gateway,
            base: self.target(self.base, principal) - self.reversed_base,
            bonus: self.target(self.bonus, principal) - self.reversed_bonus,
        })
    }
    pub fn affordable(&self, available: i128, rate: i128) -> i128 {
        let (mut low, mut high) = (0, self.remaining());
        while low < high {
            let middle = (low + high + 1) / 2;
            if self
                .deltas(middle, rate)
                .is_some_and(|d| d.base <= available)
            {
                low = middle;
            } else {
                high = middle - 1;
            }
        }
        low
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn last_installment_recovers_rounding_remainder() {
        let order = serde_json::json!({"principal_amount":3,"fee_amount":0.01,"base_points":1,"bonus_points":0.5,
            "refunded_principal_amount":2,"refunded_fee_amount":0.01,"refunded_gateway_amount":1.95,"reversed_base_points":0.66666667,"reversed_bonus_points":0.33333333});
        let totals = Totals::read(&order).ok().unwrap();
        assert_eq!(totals.affordable(33_333_332, 300), 99);
        let d = totals.deltas(100, 300).unwrap();
        assert_eq!(
            (d.fee, d.charge, d.gateway, d.base, d.bonus),
            (0, 3, 97, 33_333_333, 16_666_667)
        );
    }
}
