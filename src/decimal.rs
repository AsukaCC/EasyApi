//! Normalized decimal magnitude of a validated JSON number, before storage rounding.
pub(crate) struct Decimal {
    pub digits: String,
    pub point: i64,
}

impl Decimal {
    pub fn magnitude(n: &serde_json::Number) -> Option<Self> {
        let unsigned = n.as_str().trim_start_matches('-');
        let (unsigned, exp) = unsigned.split_once(['e', 'E']).unwrap_or((unsigned, "0"));
        let exponent: i32 = exp.parse().ok()?;
        let dot = unsigned.find('.').unwrap_or(unsigned.len());
        let joined = unsigned.replace('.', "");
        let trimmed = joined.trim_start_matches('0');
        Some(Self {
            digits: trimmed.trim_end_matches('0').to_owned(),
            point: dot as i64 + i64::from(exponent) - (joined.len() - trimmed.len()) as i64,
        })
    }

    pub fn units(&self, scale: u32) -> Option<i128> {
        self.rounded_units(scale, false)
    }

    // Compare an amount stored in integer units against an unrounded threshold.
    pub fn ceil_units(&self, scale: u32) -> Option<i128> {
        self.rounded_units(scale, true)
    }

    fn rounded_units(&self, scale: u32, ceil: bool) -> Option<i128> {
        let end = self.point + i64::from(scale);
        if self.digits.is_empty() {
            return Some(0);
        }
        if end < 0 {
            return Some(i128::from(ceil));
        }
        let end = end as usize;
        let len = self.digits.len().min(end);
        let head = if len == 0 {
            0
        } else {
            self.digits[..len].parse::<i128>().ok()?
        };
        let power = 10_i128.checked_pow((end - len).try_into().ok()?)?;
        head.checked_mul(power)?.checked_add(i128::from(
            self.digits
                .as_bytes()
                .get(end)
                .is_some_and(|c| ceil || *c >= b'5'),
        ))
    }
}
