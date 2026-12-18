use crate::groups::{point_number, point_units};
use anyhow::Result;
use serde::Deserialize;
use serde_json::{Number, Value, json};
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(untagged)]
enum Decimal {
    Number(Number),
    Text(String),
}
impl Decimal {
    fn cents(&self, field: &'static str) -> Result<i128, TierIssue> {
        let raw = match self {
            Self::Number(n) => n.as_str(),
            Self::Text(s) => s,
        };
        point_units(raw, 2).map_err(|_| TierIssue::Scale(field))
    }
}
#[derive(Deserialize)]
struct Tier {
    threshold_cny: Option<Decimal>,
    min_amount: Option<Decimal>,
    bonus_percent: Option<Decimal>,
    bonus_points: Option<Value>,
}

/// Preserve the fixed release's min_amount alias; reject ambiguous or obsolete
/// tiers instead of silently replacing a malformed legacy policy with no rewards.
pub fn recharge_tiers(raw: &str) -> Result<BTreeMap<i128, i128>> {
    valid_recharge_tiers(raw).map_err(|issue| match issue {
        TierIssue::Scale(_) => anyhow::anyhow!("invalid recharge tier decimal"),
        TierIssue::Invalid | TierIssue::MissingBonus => anyhow::anyhow!("invalid recharge tiers"),
        _ => anyhow::anyhow!("invalid or conflicting recharge tier"),
    })
}

#[derive(Clone, Copy)]
pub(crate) enum TierIssue {
    Invalid,
    Scale(&'static str),
    MissingBonus,
    AliasConflict,
    Threshold,
    Bonus,
    Duplicate,
}

impl TierIssue {
    pub(crate) fn panel_error(self) -> (&'static str, &'static str) {
        let code = "INVALID_RECHARGE_BONUS_TIERS";
        match self {
            Self::Invalid => ("", "Invalid request: invalid recharge bonus tiers"),
            Self::Scale("min_amount") => (
                "",
                "Invalid request: min_amount allows at most 2 decimal places",
            ),
            Self::Scale("bonus_percent") => (
                "",
                "Invalid request: bonus_percent allows at most 2 decimal places",
            ),
            Self::Scale(_) => (
                "",
                "Invalid request: threshold_cny allows at most 2 decimal places",
            ),
            Self::MissingBonus => (
                "",
                "Invalid request: bonus_percent is required; fixed bonus_points tiers are no longer supported",
            ),
            Self::AliasConflict => (
                "",
                "Invalid request: threshold_cny conflicts with legacy min_amount",
            ),
            Self::Threshold => (
                code,
                "recharge bonus tier threshold_cny must be non-negative",
            ),
            Self::Bonus => (
                code,
                "bonus_percent must be between 0 and 100; fixed bonus points are unsupported",
            ),
            Self::Duplicate => (
                code,
                "recharge bonus tier threshold_cny values must be unique",
            ),
        }
    }
}

pub(crate) fn valid_recharge_tiers(raw: &str) -> Result<BTreeMap<i128, i128>, TierIssue> {
    let mut map = BTreeMap::new();
    if raw.trim().is_empty() {
        return Ok(map);
    }
    let rows: Option<Vec<Tier>> = serde_json::from_str(raw).map_err(|_| TierIssue::Invalid)?;
    for tier in rows.unwrap_or_default() {
        let current = tier
            .threshold_cny
            .as_ref()
            .map(|n| n.cents("threshold_cny"))
            .transpose()?;
        let legacy = tier
            .min_amount
            .as_ref()
            .map(|n| n.cents("min_amount"))
            .transpose()?;
        let bonus = tier
            .bonus_percent
            .filter(|_| tier.bonus_points.is_none())
            .ok_or(TierIssue::MissingBonus)?;
        let pct = bonus.cents("bonus_percent")?;
        if current.zip(legacy).is_some_and(|(a, b)| a != b) {
            return Err(TierIssue::AliasConflict);
        }
        let threshold = current.or(legacy).unwrap_or(0);
        if threshold < 0 {
            return Err(TierIssue::Threshold);
        }
        if !(0..=10000).contains(&pct) {
            return Err(TierIssue::Bonus);
        }
        if map.insert(threshold, pct).is_some() {
            return Err(TierIssue::Duplicate);
        }
    }
    Ok(map)
}

pub fn tier_values(map: BTreeMap<i128, i128>) -> Vec<Value> {
    map.into_iter()
        .map(|(a, b)| json!({"threshold_cny":point_number(a,2),"bonus_percent":point_number(b,2)}))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalizes_exact_legacy_thresholds() {
        let sorted = tier_values(recharge_tiers(r#"[{"min_amount":"2.30","bonus_percent":1.2e1},{"bonus_percent":0},{"min_amount":1,"threshold_cny":1.00,"bonus_percent":0.01}]"#).unwrap());
        assert_eq!(sorted,json!([{"threshold_cny":0,"bonus_percent":0},{"threshold_cny":1,"bonus_percent":0.01},{"threshold_cny":2.3,"bonus_percent":12}]).as_array().unwrap().clone());
        for s in ["", " null ", "[]"] {
            assert!(recharge_tiers(s).unwrap().is_empty());
        }
    }
    #[test]
    fn never_drops_or_rounds_an_invalid_tier() {
        for raw in [
            r#"[{"min_amount":1,"threshold_cny":2,"bonus_percent":1}]"#,
            r#"[{"bonus_percent":1},{"min_amount":0,"bonus_percent":0}]"#,
            r#"[{"bonus_percent":0.001}]"#,
            r#"[{"bonus_percent":100.01}]"#,
            r#"[{"bonus_percent":1,"bonus_points":0}]"#,
            r#"[{"threshold_cny":1}]"#,
            r#"{}"#,
        ] {
            assert!(recharge_tiers(raw).is_err());
        }
    }
}
