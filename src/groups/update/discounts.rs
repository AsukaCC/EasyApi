use super::{BAD, minutes};
use crate::{
    decimal::Decimal,
    groups::{Error, Result, dto::Discount, fixed::number, rates::window_key},
};
use serde_json::{Number, Value, json};
use std::collections::HashSet;

fn magnitude(n: &Number) -> Result<Decimal> {
    Decimal::magnitude(n).ok_or(Error::UpdateService)
}

fn positive(n: &Number) -> Result<bool> {
    Ok(!n.as_str().starts_with('-') && !magnitude(n)?.digits.is_empty())
}

fn money(n: &Number) -> Result<Number> {
    let d = magnitude(n)?;
    if !d.digits.is_empty() && n.as_str().starts_with('-') {
        return Err(Error::UpdateService);
    }
    d.units(8)
        .filter(|u| *u < 10i128.pow(20))
        .map(|u| number(u, 8))
        .ok_or(Error::UpdateService)
}

fn coefficient(rule: &Discount) -> Result<Number> {
    let n = if magnitude(&rule.discount_coefficient)?.digits.is_empty() {
        if !positive(&rule.multiplier)? {
            return Ok(1.into());
        }
        &rule.multiplier
    } else {
        &rule.discount_coefficient
    };
    let d = magnitude(n)?;
    // Compare the unrounded coefficient against the inclusive interval [0.01, 1].
    if n.as_str().starts_with('-')
        || !(-1..=1).contains(&d.point)
        || (d.point == 1 && d.digits != "1")
    {
        return Err(Error::UpdateService);
    }
    Ok(number(d.units(4).ok_or(Error::UpdateService)?, 4))
}

fn window(rule: &mut Discount) -> Result<()> {
    rule.start_at = rule.start_at.trim().to_owned();
    rule.end_at = rule.end_at.trim().to_owned();
    rule.timezone = rule.timezone.trim().to_owned();
    rule.start_time = rule.start_time.trim().to_owned();
    rule.end_time = rule.end_time.trim().to_owned();
    if rule.uses_daily_window() {
        if rule.timezone.is_empty() {
            rule.timezone = "Asia/Shanghai".into();
        }
        if rule.timezone == "Local" || rule.timezone.parse::<chrono_tz::Tz>().is_err() {
            return Err(Error::UpdateService);
        }
        let start = minutes(&rule.start_time).ok_or(Error::UpdateService)?;
        let end = minutes(&rule.end_time).ok_or(Error::UpdateService)?;
        if start >= end {
            return Err(Error::UpdateService);
        }
        rule.quota_amount = rule
            .quota_amount
            .as_ref()
            .map(money)
            .transpose()?
            .filter(|n| n != &0.into());
    } else {
        let (start, end) = rule.window().ok_or(Error::UpdateService)?;
        rule.start_at = window_key(start);
        rule.end_at = window_key(end);
        rule.timezone.clear();
        rule.start_time.clear();
        rule.end_time.clear();
        rule.quota_amount = None;
    }
    Ok(())
}

pub(super) fn normalize(input: Vec<Value>) -> Result<Value> {
    let mut ids = HashSet::new();
    let mut rows = Vec::with_capacity(input.len());
    for mut row in input {
        if row.is_null() {
            row = json!({});
        }
        let fields = row.as_object_mut().ok_or(BAD)?;
        fields.retain(|_, v| !v.is_null());
        fields.entry("id").or_insert(json!(""));
        fields.entry("enabled").or_insert(json!(false));
        if let Some(old) = fields.remove("level_tier_ids") {
            serde_json::from_value::<Vec<Option<String>>>(old).map_err(|_| BAD)?;
        }
        let mut rule: Discount = serde_json::from_value(row).map_err(|_| BAD)?;
        rule.model = rule.model.trim().to_owned();
        if rule.model.len() > 512 || rule.model.contains(['\0', '\r', '\n', '*']) {
            return Err(Error::UpdateService);
        }
        rule.name = rule.name.trim().to_owned();
        if rule.name.is_empty() || rule.name.chars().count() > 100 {
            return Err(Error::UpdateService);
        }
        if rule.id.trim().is_empty() {
            rule.id = uuid::Uuid::now_v7().to_string();
        } else {
            uuid::Uuid::parse_str(&rule.id).map_err(|_| Error::UpdateService)?;
        }
        if !ids.insert(rule.id.clone()) {
            return Err(Error::UpdateService);
        }
        window(&mut rule)?;
        rule.activation_spend = money(&rule.activation_spend)?;
        let personal = money(&rule.personal_quota_amount)?;
        let shared = money(&rule.shared_quota_amount)?;
        rule.personal_quota_amount = if positive(&rule.personal_quota_amount)? {
            personal
        } else {
            shared
        };
        rule.shared_quota_amount = 0.into();
        rule.discount_coefficient = coefficient(&rule)?;
        let mut stored = serde_json::to_value(rule)?;
        // Imported groups use this private field to distinguish a checked source projection.
        stored["levels"] = json!([]);
        rows.push(stored);
    }
    Ok(Value::Array(rows))
}
