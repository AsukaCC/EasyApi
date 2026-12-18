use super::{auth_sources::Quota, signup_defaults::EmailSignupDefaults};
use crate::{Store, decimal::Decimal, user_directory::QUOTA_PLATFORMS};
use serde_json::Number;
use sqlx::SqliteConnection;
use std::collections::BTreeMap;

pub(super) const KEY: &str = "default_platform_quotas";
pub(super) type Limits = BTreeMap<String, Quota>;

type PlatformMap = BTreeMap<String, Box<serde_json::value::RawValue>>;

pub(super) fn parsed(raw: &str) -> Option<BTreeMap<String, Option<Quota>>> {
    let mut values: PlatformMap = serde_json::from_str(raw).ok()?;
    values.retain(|key, _| QUOTA_PLATFORMS.contains(&key.as_str()));
    values
        .into_iter()
        .map(|(key, raw)| Some((key, serde_json::from_str(raw.get()).ok()?)))
        .collect()
}

// Replace only the active platforms. Historical entries never participate in signup.
pub(super) fn replace_active(previous: Option<&str>, patch: &str) -> Result<String, super::Error> {
    let mut values: PlatformMap = match previous.map(str::trim) {
        None | Some("" | "null") => PlatformMap::new(),
        Some(raw) => serde_json::from_str(raw).map_err(|_| super::Error::Unavailable)?,
    };
    values.retain(|key, _| !QUOTA_PLATFORMS.contains(&key.as_str()));
    values
        .extend(serde_json::from_str::<PlatformMap>(patch).map_err(|_| super::Error::Unavailable)?);
    serde_json::to_string(&values).map_err(|_| super::Error::Unavailable)
}

pub(super) async fn global(db: &mut SqliteConnection) -> Result<Limits, sqlx::Error> {
    let raw: Option<String> =
        sqlx::query_scalar("SELECT value FROM registration_settings WHERE name=?")
            .bind(KEY)
            .fetch_optional(db)
            .await?;
    let mut values = parsed(raw.as_deref().unwrap_or("")).unwrap_or_default();
    Ok(QUOTA_PLATFORMS
        .iter()
        .map(|&platform| {
            (
                platform.to_owned(),
                values.remove(platform).flatten().unwrap_or_default(),
            )
        })
        .collect())
}

pub(super) fn merge(limits: &mut Limits, raw: &str) {
    for (platform, patch) in parsed(raw).unwrap_or_default() {
        if let (Some(dst), Some(src)) = (limits.get_mut(&platform), patch) {
            if src.daily.is_some() {
                dst.daily = src.daily;
            }
            if src.weekly.is_some() {
                dst.weekly = src.weekly;
            }
            if src.monthly.is_some() {
                dst.monthly = src.monthly;
            }
        }
    }
}

fn limit(n: Option<&Number>) -> Result<Option<String>, sqlx::Error> {
    n.map(|n| {
        let units = Decimal::magnitude(n)
            .and_then(|d| d.units(10))
            .filter(|n| *n < 10_i128.pow(20))
            .ok_or_else(|| sqlx::Error::Protocol("platform limit exceeds storage range".into()))?;
        let signed = if n.as_str().starts_with('-') {
            -units
        } else {
            units
        };
        Ok(crate::groups::point_number(signed, 10).to_string())
    })
    .transpose()
}

impl EmailSignupDefaults {
    pub(crate) async fn snapshot_quotas(
        &self,
        store: &Store,
        owner: &str,
    ) -> Result<(), sqlx::Error> {
        let now =
            chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        for (platform, q) in &self.quotas {
            sqlx::query("INSERT INTO user_platform_quotas(id,user_id,platform,daily_limit_usd,weekly_limit_usd,monthly_limit_usd,daily_usage_usd,weekly_usage_usd,monthly_usage_usd,created_at,updated_at)
                VALUES(?1,?2,?3,?4,?5,?6,'0','0','0',?7,?7)
                ON CONFLICT(user_id,platform) WHERE deleted_at IS NULL DO UPDATE SET
                daily_limit_usd=coalesce(user_platform_quotas.daily_limit_usd,excluded.daily_limit_usd),
                weekly_limit_usd=coalesce(user_platform_quotas.weekly_limit_usd,excluded.weekly_limit_usd),
                monthly_limit_usd=coalesce(user_platform_quotas.monthly_limit_usd,excluded.monthly_limit_usd),
                updated_at=excluded.updated_at")
                .bind(uuid::Uuid::now_v7().to_string()).bind(owner).bind(platform).bind(limit(q.daily.as_ref())?)
                .bind(limit(q.weekly.as_ref())?).bind(limit(q.monthly.as_ref())?).bind(now).execute(&mut *tx).await?;
        }
        tx.commit().await
    }
}
