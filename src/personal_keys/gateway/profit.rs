//! Freeze the user's price plan and derive a ceiling in the account's stored units.
use super::{Error, Result, usage};
use crate::groups::{self, FrozenDiscount};
use crate::{Store, accounts::profit_control::Gate};
use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::SqliteConnection;
use std::collections::HashMap;

pub(super) struct RequestPricing {
    pub at: DateTime<Utc>,
    gate: tokio::sync::OnceCell<Option<Frozen>>,
    pub vetoes: Vec<String>,
}

impl RequestPricing {
    pub(super) fn now() -> Self {
        Self {
            at: std::time::SystemTime::now().into(),
            gate: Default::default(),
            vetoes: Vec::new(),
        }
    }

    pub(super) async fn resolve(
        &self,
        store: &Store,
        auth: &mut usage::Authorized,
        requested_model: &str,
    ) -> Result<Option<&Frozen>> {
        let gate = self
            .gate
            .get_or_try_init(|| Frozen::load(store, auth, self.at, requested_model))
            .await?
            .as_ref();
        if gate.is_some_and(|plan| !plan.price.belongs_to(&auth.row)) {
            return Err(Error::new(
                503,
                "api_error",
                "Service temporarily unavailable",
            ));
        }
        Ok(gate)
    }

    pub(super) fn frozen(&self) -> Option<&Frozen> {
        self.gate.get().and_then(Option::as_ref)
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

    pub(super) fn ranked_gate(
        &self,
        store: &Store,
        group: &str,
        platform: &str,
        admin: &str,
    ) -> Result<Option<Gate>> {
        margins(admin)?
            .map(|m| self.gate(store, group, platform, m))
            .transpose()
    }

    async fn load(
        db: &mut SqliteConnection,
        row: &usage::Record,
        at: DateTime<chrono_tz::Tz>,
        requested_model: &str,
    ) -> Result<Self> {
        let Some(group) = row.group_id.as_deref() else {
            return Ok(Self {
                owner: row.user_id.clone(),
                group: None,
                rate_e8: 100_000_000,
                rule: None,
                eligible: Default::default(),
            });
        };
        let profile = groups::rate_profile(db, &row.user_id, at)
            .await
            .map_err(|_| Error::storage())?;
        let forwarded = row.forwarded_model(requested_model)?;
        let plan = groups::rate_plan_for_profile(
            db,
            &row.user_id,
            group,
            at.to_utc(),
            false,
            &profile,
            groups::RateModel::Pending(forwarded.as_deref().unwrap_or(requested_model)),
        )
        .await
        .map_err(|_| Error::storage())?;
        Ok(Self::ranked(&row.user_id, group, &plan))
    }

    pub(super) fn belongs_to(&self, row: &usage::Record) -> bool {
        self.owner == row.user_id && self.group == row.group_id
    }

    fn gate(
        &self,
        store: &Store,
        group: &str,
        platform: &str,
        (margin, buffer): (i128, i128),
    ) -> Result<Gate> {
        let (threshold, max_rate) = ceiling(
            self.rule
                .as_ref()
                .and_then(|d| d.dynamic_base_e8)
                .unwrap_or(self.rate_e8),
            self.rule.as_ref().map_or(10_000, |r| r.coefficient),
            margin,
            buffer,
        )?;
        Ok(Gate::install(store, group, platform, threshold, max_rate))
    }
}

fn margins(raw: &str) -> Result<Option<(i128, i128)>> {
    let cfg: Value = serde_json::from_str(raw)?;
    if cfg["profit_control_enabled"] != true {
        return Ok(None);
    }
    let fraction = |key: &str| {
        groups::point_units(cfg[key].as_number().ok_or_else(Error::storage)?.as_str(), 4)
            .map_err(|_| Error::storage())
    };
    Ok(Some((
        fraction("profit_min_margin")?,
        fraction("profit_safety_buffer")?,
    )))
}

pub(super) struct Frozen {
    pub price: UserPrice,
    pub gate: Gate,
}

impl Frozen {
    async fn load(
        store: &Store,
        auth: &mut usage::Authorized,
        at: DateTime<Utc>,
        requested_model: &str,
    ) -> Result<Option<Self>> {
        let row = &auth.row;
        let Some(platform @ ("openai" | "grok")) = row.group_platform.as_deref() else {
            return Ok(None);
        };
        let Some(margins) = margins(
            row.group_admin_config
                .as_deref()
                .ok_or_else(Error::storage)?,
        )?
        else {
            return Ok(None);
        };
        let price = UserPrice::load(
            &mut auth.tx,
            row,
            at.with_timezone(&auth.zone),
            requested_model,
        )
        .await?;
        Ok(Some(Self {
            gate: price.gate(
                store,
                row.group_id.as_deref().ok_or_else(Error::storage)?,
                platform,
                margins,
            )?,
            price,
        }))
    }
}

// A Claude Code fallback can change the scheduling group between attempts.
// Its limits may change with the target, but every attempt uses the key owner's price.
pub(super) struct MessagesPricing {
    pub requested_model: String,
    zone: chrono_tz::Tz,
    pub at: DateTime<Utc>,
    price: Option<UserPrice>,
    ceilings: HashMap<String, Option<Gate>>,
    pub vetoes: Vec<String>,
}

impl MessagesPricing {
    pub(super) fn now(zone: chrono_tz::Tz) -> Self {
        Self::at(std::time::SystemTime::now().into(), zone)
    }

    pub(super) fn at(at: DateTime<Utc>, zone: chrono_tz::Tz) -> Self {
        Self {
            requested_model: String::new(),
            zone,
            at,
            price: None,
            ceilings: HashMap::new(),
            vetoes: Vec::new(),
        }
    }

    pub(super) async fn user(
        &mut self,
        db: &mut SqliteConnection,
        row: &usage::Record,
    ) -> Result<&UserPrice> {
        if self.price.is_none() {
            self.price = Some(
                UserPrice::load(
                    db,
                    row,
                    self.at.with_timezone(&self.zone),
                    &self.requested_model,
                )
                .await?,
            );
        }
        self.price
            .as_ref()
            .filter(|p| p.belongs_to(row))
            .ok_or_else(|| Error::new(503, "api_error", "Service temporarily unavailable"))
    }

    pub(super) async fn account_gate(
        &mut self,
        store: &Store,
        db: &mut SqliteConnection,
        row: &usage::Record,
        target: &str,
        platform: &str,
        admin: &str,
    ) -> Result<Option<Gate>> {
        if let Some(limit) = self.ceilings.get(target).cloned() {
            if limit.is_some() {
                self.user(db, row).await?;
            }
            return Ok(limit);
        }
        let limit = match margins(admin)? {
            Some(margins) => Some(
                self.user(db, row)
                    .await?
                    .gate(store, target, platform, margins)?,
            ),
            None => None,
        };
        self.ceilings.insert(target.to_owned(), limit.clone());
        Ok(limit)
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

fn ceiling(
    base_e8: i64,
    discount_e4: i128,
    margin_e4: i128,
    buffer_e4: i128,
) -> Result<(i128, i64)> {
    if !(0..=10_000).contains(&discount_e4)
        || !(0..=10_000).contains(&margin_e4)
        || !(0..=10_000).contains(&buffer_e4)
        || base_e8 < 0
    {
        return Err(Error::storage());
    }
    let retained = (10_000 - margin_e4 - buffer_e4).max(0);
    let threshold_e16 = i128::from(base_e8) * discount_e4 * retained;
    // Relative tolerance of 1e-9, followed by floor to the account column's precision.
    let tolerance = threshold_e16.max(10_i128.pow(16)) / 1_000_000_000;
    let max_rate = i64::try_from((threshold_e16 + tolerance) / 10_i128.pow(12))
        .map_err(|_| Error::storage())?;
    Ok((threshold_e16, max_rate))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn account_ceiling_includes_equality_and_scales_the_relative_tolerance() {
        assert_eq!(
            ceiling(100_000_000, 10000, 2000, 1000)
                .ok()
                .map(|(_, max)| max),
            Some(7000)
        );
        assert_eq!(
            ceiling(100_000_000, 5000, 2000, 1000)
                .ok()
                .map(|(_, max)| max),
            Some(3500)
        );
        assert_eq!(ceiling(0, 10000, 0, 0).ok().map(|(_, max)| max), Some(0));
        assert_eq!(
            ceiling(10_000_000_000_000, 10000, 0, 0)
                .ok()
                .map(|(_, max)| max),
            Some(1_000_000_001)
        );
    }
}
