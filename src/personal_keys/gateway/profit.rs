//! Freeze the user's rate and discount plan across retries.
use super::{Error, Result, usage};
use crate::accounts::profit_control::Gate;
use crate::groups::{self, FrozenDiscount};
use chrono::{DateTime, Utc};
use sqlx::SqliteConnection;

pub(super) struct RequestPricing {
    pub at: DateTime<Utc>,
    pub vetoes: Vec<String>,
}

impl RequestPricing {
    pub(super) fn now() -> Self {
        Self {
            at: std::time::SystemTime::now().into(),
            vetoes: Vec::new(),
        }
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
}

pub(super) struct MessagesPricing {
    pub requested_model: String,
    zone: chrono_tz::Tz,
    pub at: DateTime<Utc>,
    price: Option<UserPrice>,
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
