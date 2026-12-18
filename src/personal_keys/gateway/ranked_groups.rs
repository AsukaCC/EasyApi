//! Rank eligible billing groups on the same SQLite snapshot used to select the upstream.
use super::{Error, Result, usage};
use crate::groups;
use crate::personal_keys::gateway::admission::exceeded_subscription_window;
use serde_json::Value;

#[derive(sqlx::FromRow)]
struct Row {
    platform: String,
    model_forwarding: Option<String>,
    id: String,
    config: String,
    admin_config: Option<String>,
    subscription_id: Option<String>,
    daily_usage: Option<String>,
    weekly_usage: Option<String>,
    monthly_usage: Option<String>,
}

pub(super) struct Candidate {
    pub platform: String,
    pub id: String,
    pub config: Value,
    pub admin_config: Option<String>,
    pub subscription_id: Option<String>,
    pub plan: groups::RatePlan,
}

pub(super) async fn candidates(
    auth: &mut usage::Authorized,
    platform: &str,
) -> Result<Vec<Candidate>> {
    candidates_at(auth, platform, auth.now, "").await
}

pub(super) async fn candidates_at(
    auth: &mut usage::Authorized,
    platform: &str,
    pricing_at: chrono::DateTime<chrono::Utc>,
    requested_model: &str,
) -> Result<Vec<Candidate>> {
    eligible_at(auth, Some(platform), pricing_at, requested_model).await
}

// A single subscription still needs an entitlement check in simple mode.
pub(super) async fn messages(
    auth: &mut usage::Authorized,
    multiple: bool,
    simple_subscription: bool,
    pricing_at: chrono::DateTime<chrono::Utc>,
    requested_model: &str,
) -> Result<Vec<Option<Candidate>>> {
    if multiple || simple_subscription {
        Ok(eligible_at(auth, None, pricing_at, requested_model)
            .await?
            .into_iter()
            .map(Some)
            .collect())
    } else {
        Ok(vec![None])
    }
}

async fn eligible_at(
    auth: &mut usage::Authorized,
    platform: Option<&str>,
    pricing_at: chrono::DateTime<chrono::Utc>,
    requested_model: &str,
) -> Result<Vec<Candidate>> {
    let bound = serde_json::to_string(&auth.row.bound_groups()?)?;
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT g.platform,g.model_forwarding,g.id,g.config,g.admin_config,s.id AS subscription_id,s.daily_usage,s.weekly_usage,s.monthly_usage
         FROM managed_groups g LEFT JOIN user_subscriptions s ON g.subscription_type='subscription'
            AND s.user_id=?1 AND s.group_id=g.id AND s.deleted_at IS NULL
            AND s.status='active' AND s.expires_at_us>?2
         WHERE g.id IN (SELECT value FROM json_each(?3)) AND (?4 IS NULL OR g.platform=?4)
            AND g.deleted_at IS NULL AND g.status='active' AND
            CASE WHEN g.subscription_type='subscription' THEN s.id IS NOT NULL
                ELSE NOT g.is_exclusive OR EXISTS (SELECT 1 FROM user_allowed_groups a
                    WHERE a.user_id=?1 AND a.group_id=g.id) END",
    ).bind(&auth.row.user_id).bind(auth.now.timestamp_micros()).bind(bound).bind(platform)
        .fetch_all(&mut *auth.tx).await?;
    let profile = groups::rate_profile(
        &mut auth.tx,
        &auth.row.user_id,
        pricing_at.with_timezone(&auth.zone),
    )
    .await
    .map_err(|_| Error::storage())?;
    let mut candidates = Vec::new();
    for row in rows {
        let config: Value = serde_json::from_str(&row.config)?;
        if row.subscription_id.is_some()
            && exceeded_subscription_window(
                &config,
                [
                    row.daily_usage.as_deref().ok_or_else(Error::storage)?,
                    row.weekly_usage.as_deref().ok_or_else(Error::storage)?,
                    row.monthly_usage.as_deref().ok_or_else(Error::storage)?,
                ],
            )?
            .is_some()
        {
            continue;
        }
        let rules = serde_json::from_str(row.model_forwarding.as_deref().unwrap_or("{}"))?;
        let target = groups::forwarded_model(&rules, requested_model).unwrap_or(requested_model);
        let plan = groups::rate_plan_for_profile(
            &mut auth.tx,
            &auth.row.user_id,
            &row.id,
            pricing_at,
            false,
            &profile,
            groups::RateModel::Pending(target),
        )
        .await
        .map_err(|_| Error::storage())?;
        candidates.push(Candidate {
            id: row.id,
            platform: row.platform,
            config,
            admin_config: row.admin_config,
            subscription_id: row.subscription_id,
            plan,
        });
    }
    candidates.sort_by(|a, b| {
        a.plan
            .effective_e12()
            .cmp(&b.plan.effective_e12())
            .then_with(|| a.id.cmp(&b.id))
    });
    Ok(candidates)
}
