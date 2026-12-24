//! Homepage cards read the current installation and lifetime usage, independently of chart filters.
use super::aggregation::overview::UsageView;
use crate::{
    gemini_config::Aggregation,
    usage_history::{Error, Result, filters::midnight},
};
use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::time::{Instant, SystemTime};
async fn entities(db: &mut SqliteConnection, start: i64, now: i64) -> Result<Value> {
    let (users,new):(i64,i64)=sqlx::query_as("SELECT count(*),count(*) FILTER(WHERE unixepoch(created_at)>=?) FROM users WHERE role<>'admin' AND deleted_at IS NULL").bind(start).fetch_one(&mut *db).await?;
    let (keys,active):(i64,i64)=sqlx::query_as("SELECT count(*),count(*) FILTER(WHERE status='active') FROM personal_keys WHERE deleted_at IS NULL").fetch_one(&mut *db).await?;
    let (accounts,known,normal,errors,limited,overloaded):(i64,i64,i64,i64,i64,i64)=sqlx::query_as("SELECT count(*),count(d.account_id),count(*) FILTER(WHERE d.status='active' AND d.schedulable=1 AND d.fingerprint_cooldown_until_us IS NULL), count(*) FILTER(WHERE d.status='error'), count(*) FILTER(WHERE d.rate_limited_at IS NOT NULL AND d.rate_limit_reset_at>?1),count(*) FILTER(WHERE d.overload_until>?1) FROM upstream_accounts a LEFT JOIN upstream_account_data d ON d.account_id=a.id WHERE a.deleted_at IS NULL").bind(now).fetch_one(db).await?;
    if accounts != known {
        return Err(Error::Http(
            503,
            "ACCOUNT_STATE_INCOMPLETE",
            "Account operational state is incomplete",
        ));
    }
    Ok(
        json!({"total_users":users,"today_new_users":new,"total_api_keys":keys,"active_api_keys":active,"total_accounts":accounts,"normal_accounts":normal,"error_accounts":errors,"ratelimit_accounts":limited,"overload_accounts":overloaded}),
    )
}

pub(super) async fn read(
    db: &mut SqliteConnection,
    site: Tz,
    role: &'static str,
    archive: bool,
    boot: Instant,
    snapshot: bool,
    config: Aggregation,
) -> Result<Value> {
    let now = DateTime::<Utc>::from(SystemTime::now());
    let today = midnight(now.with_timezone(&site).date_naive(), site);
    let mut result = entities(db, today / 1_000_000, now.timestamp()).await?;
    UsageView {
        zone: site,
        archive,
        role,
        now,
        config,
        snapshot,
    }
    .fill(db, &mut result)
    .await?;
    result["uptime"] = json!(boot.elapsed().as_secs());
    Ok(result)
}
