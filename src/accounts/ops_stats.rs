//! Shared scope and status flags for the ops panel and alert evaluator.
pub(crate) mod concurrency;
use crate::Store;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::collections::BTreeMap;
const MEMBERSHIPS:&str="(SELECT json_group_array(json_object('id',g.id,'name',g.name,'platform',g.platform) ORDER BY m.priority,g.sort_order,g.id)
         FROM upstream_account_groups m JOIN groups g ON m.group_id=g.id WHERE m.account_id=f.id AND g.deleted_at IS NULL)";
const SCOPE: &str = include_str!("ops_stats/scope.sql");

#[derive(sqlx::FromRow)]
pub(crate) struct Counts {
    total_accounts: i64,
    available_count: i64,
    rate_limit_count: i64,
    permanent_errors: i64,
    temporary_count: i64,
    overload_count: i64,
}
impl Counts {
    pub(crate) fn metric(&self, kind: &str, group: Option<&str>) -> Option<f64> {
        let ratio = |n| {
            if self.total_accounts > 0 {
                n as f64 / self.total_accounts as f64 * 100.
            } else {
                0.
            }
        };
        Some(match kind {
            "group_available_accounts" if group.is_some() => self.available_count as f64,
            "group_available_ratio" if group.is_some() => ratio(self.available_count),
            "group_rate_limit_ratio" if group.is_some() => ratio(self.rate_limit_count),
            "account_rate_limited_count" => self.rate_limit_count as f64,
            "account_error_count" => self.permanent_errors as f64,
            "account_error_ratio" => ratio(self.permanent_errors),
            "account_temp_unscheduled_count" => self.temporary_count as f64,
            "overload_account_count" => self.overload_count as f64,
            _ => return None,
        })
    }
}
pub(crate) async fn counts(
    db: &mut SqliteConnection,
    platform: &str,
    group: Option<&str>,
    now: i64,
) -> Result<Counts, sqlx::Error> {
    let sql=format!("{SCOPE} SELECT count(*) AS total_accounts,count(*) FILTER(WHERE available) AS available_count,
        count(rate_reset) AS rate_limit_count,
        count(*) FILTER(WHERE has_error AND temporary IS NULL) AS permanent_errors,count(temporary) AS temporary_count,
        count(overload) AS overload_count FROM flags");
    sqlx::query_as(&sql)
        .bind(now)
        .bind(platform)
        .bind(group)
        .fetch_one(db)
        .await
}
#[derive(Deserialize)]
struct Diagnostic {
    #[serde(default)]
    error_message: String,
}
#[derive(Deserialize)]
struct Group {
    id: String,
    name: String,
    platform: String,
}
#[derive(sqlx::FromRow)]
struct Row {
    id: String,
    name: String,
    platform: String,
    status: String,
    has_error: bool,
    available: bool,
    rate_reset: Option<i64>,
    overload: Option<i64>,
    temporary: Option<i64>,
    envelope: Vec<u8>,
    memberships: String,
}
#[derive(Default, Serialize)]
struct Totals {
    total_accounts: i64,
    available_count: i64,
    rate_limit_count: i64,
    error_count: i64,
}
impl Totals {
    fn add(&mut self, row: &Row) {
        self.total_accounts += 1;
        self.available_count += i64::from(row.available);
        self.rate_limit_count += i64::from(row.rate_reset.is_some());
        self.error_count += i64::from(row.has_error);
    }
}
#[derive(Serialize)]
struct GroupStats<T> {
    group_id: String,
    group_name: String,
    platform: String,
    #[serde(flatten)]
    counts: T,
}
#[derive(Serialize)]
struct PlatformStats<T> {
    platform: String,
    #[serde(flatten)]
    counts: T,
}
pub(crate) async fn dashboard(
    store: &Store,
    db: &mut SqliteConnection,
    platform: &str,
    group: Option<&str>,
    now: DateTime<Utc>,
) -> Result<Value, crate::auth::Error> {
    use futures_util::TryStreamExt;
    let sql = format!(
        "{SCOPE} SELECT f.*,d.envelope,
        {MEMBERSHIPS} AS memberships
         FROM flags f JOIN upstream_account_data d ON d.account_id=f.id"
    );
    let mut rows = sqlx::query_as::<_, Row>(&sql)
        .bind(now.timestamp())
        .bind(platform)
        .bind(group)
        .fetch(db);
    let mut platforms = BTreeMap::new();
    let mut groups = BTreeMap::new();
    let mut accounts = BTreeMap::new();
    let invalid = || crate::auth::Error::Unavailable;
    while let Some(row) = rows.try_next().await? {
        let memberships: Vec<Group> =
            serde_json::from_str(&row.memberships).map_err(|_| invalid())?;
        let diag: Diagnostic =
            super::crypto::open_json(&store.1, &row.id, &row.envelope).map_err(|_| invalid())?;
        if !row.platform.is_empty() {
            platforms
                .entry(row.platform.clone())
                .or_insert_with(|| PlatformStats {
                    platform: row.platform.clone(),
                    counts: Totals::default(),
                })
                .counts
                .add(&row);
        }
        let (id, name) = memberships
            .first()
            .map(|g| (g.id.as_str(), g.name.as_str()))
            .unwrap_or_default();
        let time = |sec| DateTime::<Utc>::from_timestamp(sec, 0).ok_or_else(invalid);
        let remaining = |sec: i64| {
            sec.saturating_sub(now.timestamp())
                .saturating_sub(i64::from(now.timestamp_subsec_nanos() > 0))
        };
        let mut item = json!({"account_id":row.id,"account_name":row.name,"platform":row.platform,"group_id":id,"group_name":name,"status":row.status,
            "is_available":row.available,"is_rate_limited":row.rate_reset.is_some(),"is_overloaded":row.overload.is_some(),"has_error":row.has_error,
            "rate_limit_reset_at":row.rate_reset.map(time).transpose()?,"rate_limit_remaining_sec":row.rate_reset.map(remaining).filter(|v|*v>0),
            "overload_until":row.overload.map(time).transpose()?,"overload_remaining_sec":row.overload.map(remaining).filter(|v|*v>0),"error_message":diag.error_message});
        if let Some(until) = row.temporary {
            item["temp_unschedulable_until"] = json!(time(until)?)
        }
        for g in memberships {
            groups
                .entry(g.id.clone())
                .or_insert_with(|| GroupStats {
                    group_id: g.id,
                    group_name: g.name,
                    platform: g.platform,
                    counts: Totals::default(),
                })
                .counts
                .add(&row);
        }
        accounts.insert(row.id, item);
    }
    Ok(
        json!({"enabled":true,"timestamp":now,"platform":platforms,"group":groups,"account":accounts}),
    )
}
