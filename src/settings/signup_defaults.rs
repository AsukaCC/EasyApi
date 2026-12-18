use super::{auth_sources, registration};
use crate::{Store, decimal::Decimal, wallet::Amount};
use serde_json::{Number, Value};
use sqlx::{Sqlite, Transaction};
use std::collections::HashMap;

pub struct EmailSignupDefaults {
    pub(super) quotas: super::signup_quotas::Limits,
    pub balance: Amount,
    pub bonus_validity_days: i64,
    pub concurrency: i64,
    pub rpm_limit: i64,
    pub subscriptions: Value,
}

impl Store {
    pub async fn email_signup_defaults(
        tx: &mut Transaction<'_, Sqlite>,
    ) -> Result<EmailSignupDefaults, sqlx::Error> {
        Self::provider_defaults(tx, "email", "grant_on_signup").await
    }

    pub(crate) async fn provider_defaults(
        tx: &mut Transaction<'_, Sqlite>,
        provider: &str,
        flag: &str,
    ) -> Result<EmailSignupDefaults, sqlx::Error> {
        let (balance, subscriptions): (String, String) = sqlx::query_as(
            "SELECT default_balance,subscriptions FROM effective_user_creation_policy",
        )
        .fetch_one(&mut **tx)
        .await?;
        let limits = registration::user_limits(tx).await?;
        let mut plan = EmailSignupDefaults {
            quotas: super::signup_quotas::global(tx).await.unwrap_or_default(),
            balance: Amount::canonical(&balance)
                .filter(|v| *v >= Amount::default())
                .ok_or_else(|| sqlx::Error::Protocol("invalid global signup balance".into()))?,
            bonus_validity_days: registration::bonus_validity_days(tx).await?,
            concurrency: if limits.default_concurrency > 0 {
                limits.default_concurrency
            } else {
                registration::deployment_concurrency()
            },
            rpm_limit: limits.default_user_rpm_limit,
            subscriptions: auth_sources::subscriptions(&subscriptions),
        };
        let prefix = format!("auth_source_default_{provider}_");
        let rows:Vec<(String,String)> = sqlx::query_as("SELECT substr(name,length(?1)+1),value FROM auth_source_default_settings WHERE name GLOB ?1||'*'").bind(prefix).fetch_all(&mut **tx).await?;
        let source: HashMap<_, _> = rows.into_iter().collect();
        let setting = |key: &str| source.get(key).map(String::as_str).unwrap_or_default();
        if setting(flag) != "true" {
            return Ok(plan);
        }
        super::signup_quotas::merge(&mut plan.quotas, setting("platform_quotas"));
        let raw_balance = setting("balance").trim();
        let value = raw_balance
            .parse::<Number>()
            .unwrap_or_else(|_| Number::from(0));
        if !value.as_str().starts_with('-')
            || Decimal::magnitude(&value).is_some_and(|d| d.digits.is_empty())
        {
            plan.balance = Decimal::magnitude(&value)
                .and_then(|d| d.units(8))
                .and_then(Amount::from_units)
                .ok_or_else(|| {
                    sqlx::Error::Protocol("signup balance exceeds wallet range".into())
                })?;
        }
        let concurrency = setting("concurrency").trim().parse().unwrap_or(5);
        if concurrency > 0 {
            plan.concurrency = concurrency;
        }
        if let Some(days) = setting("bonus_validity_days")
            .trim()
            .parse()
            .ok()
            .filter(|d| *d > 0)
        {
            plan.bonus_validity_days = days;
        }
        let subscriptions = auth_sources::subscriptions(setting("subscriptions"));
        if subscriptions
            .as_array()
            .is_some_and(|items| !items.is_empty())
        {
            plan.subscriptions = subscriptions;
        }
        Ok(plan)
    }
}
