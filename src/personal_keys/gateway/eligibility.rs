use super::{
    Error, Result,
    usage::{self, Authorized},
};
use crate::groups::point_units;
use serde_json::{Value, json};

fn units(s: &str, scale: u32) -> Result<i128> {
    point_units(s, scale).map_err(|_| Error::storage())
}
// Migrated installs retain their archive identity. Read the reconciled source
// inventories in the same transaction as the Key, group and spending limits.
pub(super) async fn dispatch_ready(auth: &mut Authorized) -> Result<bool> {
    let db = &mut *auth.tx;
    let mode: Option<(bool,bool)> = sqlx::query_as(
        "SELECT i.native_dispatch,EXISTS(SELECT 1 FROM legacy_usage_manifest WHERE singleton=i.singleton)
         FROM installation i WHERE i.singleton=1"
    ).fetch_optional(&mut *db).await?;
    match mode {
        Some((true, false)) => return Ok(true),
        Some((false, true)) => {}
        _ => return Ok(false),
    }
    let complete: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM legacy_usage_manifest
            JOIN legacy_usage_billing_manifest USING(singleton,source_id)
            JOIN legacy_level_ref_manifest USING(singleton,source_id)
            JOIN legacy_group_override_manifest USING(singleton,source_id)
            JOIN legacy_composite_route_manifest USING(singleton,source_id)
            JOIN legacy_platform_quota_manifest USING(singleton,source_id)
            JOIN legacy_pending_manifest USING(singleton,source_id)
            JOIN legacy_account_profit_manifest USING(singleton,source_id)
            JOIN legacy_account_creation_manifest USING(singleton,source_id)
            JOIN legacy_account_group_manifest USING(singleton,source_id)
            WHERE singleton=1)",
    )
    .fetch_one(&mut *db)
    .await?;
    if !complete || auth.row.group_type.as_deref() == Some("subscription") {
        return Ok(complete);
    }
    Ok(crate::wallet::usage_wallet_ready(db, &auth.row.user_id).await?)
}

pub(super) fn key_windows(
    row: &usage::Record,
    p: &crate::personal_keys::dto::Policy,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<()> {
    let mut meters = json!({});
    row.meters
        .write_dto(&mut meters, now)
        .map_err(|_| Error::storage())?;
    for (cap, name, msg) in [
        (&p.rate_limit_5h, "usage_5h", "api key 5小时限额已用完"),
        (&p.rate_limit_1d, "usage_1d", "api key 日限额已用完"),
        (&p.rate_limit_7d, "usage_7d", "api key 7天限额已用完"),
    ] {
        let cap = usage::limit(cap.as_ref())?;
        if cap > 0
            && units(
                meters[name]
                    .as_number()
                    .ok_or_else(Error::storage)?
                    .as_str(),
                8,
            )? >= cap
        {
            return Err(Error::new(429, "rate_limit_exceeded", msg));
        }
    }
    Ok(())
}

pub(super) fn simple_windows(g: &super::Gateway, auth: &Authorized) -> Result<()> {
    if g.store.8.simple_mode_key_rate_limit_enabled {
        key_windows(&auth.row, &auth.policy, auth.now)?;
    }
    Ok(())
}

pub(super) async fn before_selection_for_mode(
    g: &super::Gateway,
    auth: Authorized,
    platform: &str,
    count_request: bool,
) -> Result<Option<Authorized>> {
    if g.store.8.simple_mode {
        simple_windows(g, &auth)?;
        return Ok(Some(auth));
    }
    before_selection(auth, g.dispatch.reserve, platform, g.zone, count_request).await
}

pub(super) async fn recheck(
    auth: &mut Authorized,
    reserve: i128,
    platform: &str,
    zone: chrono_tz::Tz,
) -> Result<()> {
    evaluate(auth, reserve, platform, zone, false).await?;
    Ok(())
}

pub(super) enum Rpm {
    Unmetered,
    Counted,
    Rejected(Error),
}

impl Rpm {
    // A written minute bucket must be committed even if the attempt was rejected.
    pub(super) fn pending_commit(self) -> Option<Result<()>> {
        match self {
            Self::Unmetered => None,
            Self::Counted => Some(Ok(())),
            Self::Rejected(error) => Some(Err(error)),
        }
    }
}

/// Call on an authorization snapshot before any account selection or reservation.
/// Commit metered attempts independently, then let the caller reauthorize on a
/// fresh snapshot without counting again. Unmetered requests keep their snapshot.
pub(super) async fn before_selection(
    mut auth: Authorized,
    reserve: i128,
    platform: &str,
    zone: chrono_tz::Tz,
    count_request: bool,
) -> Result<Option<Authorized>> {
    let rpm = evaluate(&mut auth, reserve, platform, zone, count_request).await?;
    if let Some(result) = rpm.pending_commit() {
        auth.tx.commit().await?;
        result?;
        return Ok(None);
    }
    Ok(Some(auth))
}

pub(super) async fn evaluate(
    auth: &mut Authorized,
    reserve: i128,
    platform: &str,
    zone: chrono_tz::Tz,
    count_request: bool,
) -> Result<Rpm> {
    if !dispatch_ready(auth).await? {
        return Err(Error::new(
            503,
            "billing_service_error",
            "Dispatch policy has not been verified for this installation",
        ));
    }
    let db = &mut *auth.tx;
    let row = &auth.row;
    let config: Value = serde_json::from_str(row.group_config.as_deref().unwrap_or("{}"))?;
    let config = config.as_object().ok_or_else(Error::storage)?;
    if row.group_type.as_deref() == Some("subscription") {
        let (subscription_id,day,week,month):(String,String,String,String)=sqlx::query_as("SELECT id,daily_usage,weekly_usage,monthly_usage FROM user_subscriptions WHERE user_id=? AND group_id=? AND deleted_at IS NULL AND status='active' AND expires_at_us>?").bind(&row.user_id).bind(&row.group_id).bind(auth.now.timestamp_micros()).fetch_one(&mut *db).await?;
        auth.subscription_id = Some(subscription_id);
        for (w, used) in [("daily", day), ("weekly", week), ("monthly", month)] {
            if let Some(v) = config
                .get(&format!("{w}_limit_usd"))
                .filter(|v| !v.is_null())
            {
                let cap = units(v.as_number().ok_or_else(Error::storage)?.as_str(), 10)?;
                if cap > 0 && units(&used, 10)? >= cap {
                    return Err(Error::new(
                        403,
                        "billing_error",
                        &format!("{w} usage limit exceeded"),
                    ));
                }
            }
        }
    } else {
        let wallet = usage::wallet(db, &row.user_id).await?;
        if units(&wallet.recharge_balance, 8)? + units(&wallet.bonus_balance, 8)? < reserve {
            return Err(Error::new(403, "billing_error", "insufficient balance"));
        }
        if let Some(platform) = super::platform_quota::target(row.group_id.as_deref(), platform) {
            super::platform_quota::check(db, &row.user_id, platform, auth.now, zone).await?;
        }
    }
    key_windows(row, &auth.policy, auth.now)?;
    if !count_request {
        return Ok(Rpm::Unmetered);
    }
    let (user_cap, group_override): (i64, Option<i64>) = sqlx::query_as(
        "SELECT u.rpm_limit,o.rpm_override FROM users u LEFT JOIN user_group_overrides o
         ON o.user_id=u.id AND o.group_id=? WHERE u.id=?",
    )
    .bind(&row.group_id)
    .bind(&row.user_id)
    .fetch_one(&mut *db)
    .await?;
    let group_cap = config
        .get("rpm_limit")
        .map(|v| {
            v.as_u64()
                .and_then(|n| i64::try_from(n).ok())
                .ok_or_else(Error::storage)
        })
        .transpose()?
        .unwrap_or(0);
    let minute = auth.now.timestamp().div_euclid(60);
    let mut result = Rpm::Unmetered;
    for (scope, cap, msg) in [
        (
            row.group_id.as_deref(),
            group_override.unwrap_or(group_cap),
            "group requests-per-minute limit exceeded",
        ),
        (
            Some(""),
            user_cap,
            "user requests-per-minute limit exceeded",
        ),
    ] {
        if let Some(scope) = scope.filter(|_| cap > 0) {
            let n:i64=sqlx::query_scalar("INSERT INTO gateway_rpm(user_id,scope,minute,requests) VALUES(?,?,?,1) ON CONFLICT(user_id,scope) DO UPDATE SET minute=excluded.minute,requests=CASE WHEN minute=excluded.minute THEN requests+1 ELSE 1 END RETURNING requests").bind(&row.user_id).bind(scope).bind(minute).fetch_one(&mut *db).await?;
            if n > cap {
                let mut error = Error::new(429, "rate_limit_exceeded", msg);
                error.3 = Some(Box::new(
                    ((60 - auth.now.timestamp().rem_euclid(60)) as u64).into(),
                ));
                return Ok(Rpm::Rejected(error));
            }
            result = Rpm::Counted;
        }
    }
    Ok(result)
}
