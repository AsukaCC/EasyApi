use super::{Error, Result};
use crate::decimal::Decimal;
use serde::Deserialize;
use serde_json::Number;

#[derive(Deserialize)]
pub(in crate::user_directory) struct Input {
    pub group_id: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub price: Option<Number>,
    pub original_price: Option<Number>,
    pub currency: Option<String>,
    pub validity_days: Option<i32>,
    pub validity_unit: Option<String>,
    pub reset_card_count: Option<i32>,
    pub reset_card_validity_days: Option<i32>,
    pub features: Option<String>,
    pub product_name: Option<String>,
    pub for_sale: Option<bool>,
    pub sort_order: Option<i32>,
    pub stock_enabled: Option<bool>,
    pub stock_quantity: Option<i32>,
}

impl Input {
    pub fn validate(&mut self, creating: bool) -> Result<()> {
        if self.name.as_ref().map_or(creating, |s| s.trim().is_empty()) {
            return Err(Error::Protected(
                "PLAN_NAME_REQUIRED",
                "plan name is required",
            ));
        }
        if self.group_id.as_ref().map_or(creating, String::is_empty) {
            return Err(Error::Protected("PLAN_GROUP_REQUIRED", "group is required"));
        }
        if creating && self.price.is_none() {
            return Err(Error::Protected("PLAN_PRICE_INVALID", "price must be > 0"));
        }
        if self.validity_days.map_or(creating, |v| v <= 0) {
            return Err(Error::Protected(
                "PLAN_VALIDITY_REQUIRED",
                "validity days must be > 0",
            ));
        }
        if self
            .validity_unit
            .as_ref()
            .map_or(creating, |s| s.trim().is_empty())
        {
            return Err(Error::Protected(
                "PLAN_VALIDITY_UNIT_REQUIRED",
                "validity unit is required",
            ));
        }
        if let Some(currency) = &mut self.currency {
            *currency = currency.trim().to_uppercase();
            if !currency.is_empty()
                && (currency.len() != 3 || !currency.bytes().all(|c| c.is_ascii_uppercase()))
            {
                return Err(Error::Protected(
                    "PLAN_CURRENCY_INVALID",
                    "currency must be a 3-letter ISO currency code",
                ));
            }
        }
        if self
            .reset_card_count
            .is_some_and(|n| !(0..=1000).contains(&n))
        {
            return Err(Error::Protected(
                "PLAN_RESET_CARD_COUNT_INVALID",
                "reset card count must be between 0 and 1000",
            ));
        }
        if creating && self.reset_card_validity_days.unwrap_or(0) <= 0 {
            self.reset_card_validity_days = Some(30);
        }
        if self
            .reset_card_validity_days
            .is_some_and(|n| !(1..=3650).contains(&n))
        {
            return Err(Error::Protected(
                "PLAN_RESET_CARD_VALIDITY_INVALID",
                "reset card validity must be between 1 and 3650 days",
            ));
        }
        if creating && self.stock_enabled == Some(true) && self.stock_quantity.is_none_or(|n| n < 0)
        {
            return Err(Error::Protected(
                "PLAN_STOCK_INVALID",
                "a non-negative stock quantity is required",
            ));
        }
        if !creating && self.stock_quantity.is_some_and(|n| n < 0) {
            return Err(Error::Protected(
                "PLAN_STOCK_INVALID",
                "stock quantity must be a non-negative integer",
            ));
        }
        if self.stock_enabled == Some(true) && self.stock_quantity.is_none() {
            return Err(Error::Protected(
                "PLAN_STOCK_REQUIRED",
                "stock quantity is required when stock control is enabled",
            ));
        }
        if let Some(group) = &mut self.group_id {
            *group = uuid::Uuid::parse_str(group)
                .map_err(|_| Error::PlanStorage)?
                .to_string();
        }
        if [
            (&self.name, 100),
            (&self.product_name, 100),
            (&self.validity_unit, 10),
        ]
        .iter()
        .any(|(s, max)| s.as_ref().is_some_and(|s| s.len() > *max))
        {
            return Err(Error::PlanStorage);
        }
        Ok(())
    }
}

pub(super) fn price(n: &Number, original: bool) -> Result<String> {
    let d = Decimal::magnitude(n).ok_or(Error::PlanStorage)?;
    if !d.digits.is_empty() && n.as_str().starts_with('-') || !original && d.digits.is_empty() {
        return Err(if original {
            Error::Protected("PLAN_ORIGINAL_PRICE_INVALID", "original price must be >= 0")
        } else {
            Error::Protected("PLAN_PRICE_INVALID", "price must be > 0")
        });
    }
    let cents = d
        .units(2)
        .filter(|u| *u < 10_i128.pow(20))
        .ok_or(Error::PlanStorage)?;
    Ok(format!("{}.{:02}", cents / 100, cents % 100))
}
