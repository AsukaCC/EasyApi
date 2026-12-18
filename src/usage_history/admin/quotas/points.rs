use num_bigint_dig::BigUint;
use num_traits::Pow;
use serde_json::{Number, Value, json};

// Money is accumulated in 10^-14 points (historical base 10^-10 times rate 10^-4).
// Only provider percentages enter as floats. Do the division on their decimal
// representation so tiny positive readings do not round to zero before estimation.
#[derive(Default)]
pub(super) struct Amounts {
    used: BigUint,
    total: BigUint,
}
fn number(n: &BigUint, scale: usize) -> Number {
    let mut digits = n.to_string();
    if scale > 0 && n.bits() > 0 {
        if digits.len() <= scale {
            digits = format!("{:0>width$}", digits, width = scale + 1);
        }
        digits.insert(digits.len() - scale, '.');
        digits.truncate(digits.trim_end_matches('0').trim_end_matches('.').len());
    }
    digits.parse().expect("nonnegative decimal")
}
impl Amounts {
    pub fn estimate(cost: i128, pct: f64) -> Self {
        if cost <= 0 || !(0. < pct && pct <= 100.) {
            return Self::default();
        }
        let text = pct.to_string();
        let (int, frac) = text.split_once('.').unwrap_or((&text, ""));
        let denominator = BigUint::parse_bytes(format!("{int}{frac}").as_bytes(), 10)
            .expect("finite positive decimal");
        let used = BigUint::from(cost as u128);
        let numerator = &used * BigUint::from(10u32).pow(frac.len() + 2);
        let total = (numerator + (&denominator >> 1)) / denominator;
        if number(&total, 14).as_f64().is_none_or(|v| !v.is_finite()) {
            return Self::default();
        }
        Self { used, total }
    }
    pub fn known(&self) -> bool {
        self.total.bits() > 0
    }
    pub fn total(&self) -> Number {
        number(&self.total, 14)
    }
    pub fn used(&self) -> Number {
        number(&self.used, 14)
    }
    pub fn remaining(&self) -> Number {
        number(&(&self.total - &self.used), 14)
    }
}
#[derive(Default)]
pub(super) struct Summary {
    enabled: usize,
    known: usize,
    limited: usize,
    used: BigUint,
    total: BigUint,
    available: BigUint,
    held: BigUint,
}
impl Summary {
    pub fn add(&mut self, a: &Amounts, limited: bool) {
        self.enabled += 1;
        self.limited += usize::from(limited);
        if a.known() {
            self.known += 1;
            self.total += &a.total;
            self.used += &a.used;
            let dest = if limited {
                &mut self.held
            } else {
                &mut self.available
            };
            *dest += &a.total - &a.used;
        }
    }
    pub fn dto(&self) -> Value {
        let percent = |n: &BigUint| {
            if self.total.bits() == 0 {
                0.into()
            } else {
                number(
                    &((n * 100_000_000_000_000u64 + (&self.total >> 1)) / &self.total),
                    12,
                )
            }
        };
        json!({"enabled_account_count":self.enabled,"known_account_count":self.known,"unknown_account_count":self.enabled-self.known,"rate_limited_count":self.limited,"coverage_complete":self.enabled>0 && self.known==self.enabled,"used_points":number(&self.used,14),"estimated_total_points":number(&self.total,14),"available_points":number(&self.available,14),"rate_limited_points":number(&self.held,14),"used_percent":percent(&self.used),"available_percent":percent(&self.available),"rate_limited_percent":percent(&self.held)})
    }
}
