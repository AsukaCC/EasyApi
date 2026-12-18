use serde::Serialize;
const SCALE: i128 = 100_000_000;

// PostgreSQL renders numeric(20,8) as fixed-scale text. Reject NaN and incompatible schemas.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Amount(i128);
impl Amount {
    pub(crate) fn units(self) -> i128 {
        self.0
    }
    pub(crate) fn from_units(n: i128) -> Option<Self> {
        (n.unsigned_abs() < 10_u128.pow(20)).then_some(Self(n))
    }
    /// Accept fixed-scale PostgreSQL strings and exact shorter numeric values in older records.
    pub fn from_decimal_text(raw: &str) -> Option<Self> {
        Self::parse(raw).or_else(|| Self::from_units(crate::groups::point_units(raw, 8).ok()?))
    }
    pub(crate) fn canonical(raw: &str) -> Option<Self> {
        Self::parse(raw).filter(|v| v.text() == raw)
    }
    pub(crate) fn stored_sub(self, rhs: Self) -> Option<Self> {
        let n = self.0.checked_sub(rhs.0)?;
        (n.unsigned_abs() < 10_u128.pow(20)).then_some(Self(n))
    }
    pub fn parse(text: &str) -> Option<Self> {
        let magnitude = text.strip_prefix('-').unwrap_or(text);
        let (integer, fraction) = magnitude.split_once('.')?;
        if integer.is_empty()
            || integer.len() > 12
            || fraction.len() != 8
            || !integer
                .bytes()
                .chain(fraction.bytes())
                .all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let units = integer.parse::<i128>().ok()? * SCALE + fraction.parse::<i128>().ok()?;
        Some(Self(if text.starts_with('-') { -units } else { units }))
    }
    pub fn add(&mut self, other: Self) -> Option<()> {
        self.0 = self.0.checked_add(other.0)?;
        Some(())
    }
    pub fn text(self) -> String {
        let n = self.0.unsigned_abs();
        format!(
            "{}{}.{:08}",
            if self.0 < 0 { "-" } else { "" },
            n / SCALE as u128,
            n % SCALE as u128
        )
    }
}

impl Amount {
    pub(crate) fn times_count(self, count: i64) -> Option<Self> {
        self.0.checked_mul(i128::from(count)).map(Self)
    }
    pub(super) fn positive(self) -> Self {
        self.max(Self::default())
    }
    pub(super) fn debt(self) -> Self {
        Self(-self.0.min(0))
    }
    pub(crate) fn number(self) -> serde_json::Number {
        self.text().parse().expect("fixed decimal is a JSON number")
    }
}
impl Serialize for Amount {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.text())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_scale_and_signed_sum() {
        let mut a = Amount::parse("999999999999.99999999").unwrap();
        a.add(a).unwrap();
        assert_eq!(a.text(), "1999999999999.99999998");
        assert_eq!(Amount::parse("-0.00000001").unwrap().text(), "-0.00000001");
        for bad in [
            "NaN",
            "1.000000001",
            "1000000000000.00000000",
            "1e4",
            ".00000000",
            "+1.00000000",
        ] {
            assert!(Amount::parse(bad).is_none());
        }
    }
}
