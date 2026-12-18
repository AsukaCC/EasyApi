use super::{Group, GroupStats, MEMBERSHIPS, PlatformStats, SCOPE};
use crate::{Store, auth::Error, load::Occupancy};
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::collections::BTreeMap;

#[derive(Default, Serialize)]
pub(super) struct Utilization {
    current_in_use: i64,
    max_capacity: i64,
    waiting_in_queue: i64,
    load_percentage: f64,
}
impl Utilization {
    fn add(&mut self, cap: i64, load: Occupancy) {
        self.current_in_use += i64::from(load.active);
        self.max_capacity += cap;
        self.waiting_in_queue += i64::from(load.waiting);
        if self.max_capacity > 0 {
            self.load_percentage = self.current_in_use as f64 / self.max_capacity as f64 * 100.;
        }
    }
}
pub(crate) async fn accounts(
    store: &Store,
    db: &mut SqliteConnection,
    platform: &str,
    group: Option<&str>,
    now: DateTime<Utc>,
) -> Result<Value, Error> {
    use futures_util::TryStreamExt;
    let sql = format!(
        "{SCOPE} SELECT f.id,f.name,f.platform,f.concurrency,{MEMBERSHIPS} AS memberships FROM flags f"
    );
    let loads = store.2.account_occupancy(db).await?;
    let mut rows = sqlx::query_as::<_, (String, String, String, i64, String)>(&sql)
        .bind(now.timestamp())
        .bind(platform)
        .bind(group)
        .fetch(db);
    let mut platforms = BTreeMap::new();
    let mut groups = BTreeMap::new();
    let mut accounts = BTreeMap::new();
    while let Some((id, name, platform, capacity, memberships)) = rows.try_next().await? {
        let load = loads.get(&id).copied().unwrap_or_default();
        if !platform.is_empty() {
            platforms
                .entry(platform.clone())
                .or_insert_with(|| PlatformStats {
                    platform: platform.clone(),
                    counts: Utilization::default(),
                })
                .counts
                .add(capacity, load);
        }
        let mut members: Vec<Group> =
            serde_json::from_str(&memberships).map_err(|_| Error::Unavailable)?;
        if let Some(group) = group {
            members.retain(|m| m.id == group);
        }
        let (gid, gname) = members
            .first()
            .map(|g| (g.id.as_str(), g.name.as_str()))
            .unwrap_or_default();
        let mut usage = Utilization::default();
        usage.add(capacity, load);
        let mut item = json!(usage);
        item["account_id"] = json!(id);
        item["account_name"] = json!(name);
        item["platform"] = json!(platform);
        item["group_id"] = json!(gid);
        item["group_name"] = json!(gname);
        accounts.insert(id, item);
        for member in members {
            groups
                .entry(member.id.clone())
                .or_insert_with(|| GroupStats {
                    group_id: member.id,
                    group_name: member.name,
                    platform: member.platform,
                    counts: Utilization::default(),
                })
                .counts
                .add(capacity, load);
        }
    }
    Ok(
        json!({"enabled":true,"platform":platforms,"group":groups,"account":accounts,"timestamp":now}),
    )
}
pub(crate) async fn users(
    store: &Store,
    db: &mut SqliteConnection,
    now: DateTime<Utc>,
) -> Result<Value, Error> {
    let loads = store.2.user_occupancy(db, None, now).await?;
    let mut users = BTreeMap::new();
    if !loads.is_empty() {
        let ids: Vec<_> = loads.keys().collect();
        let rows:Vec<(String,String,String,i64)>=sqlx::query_as(
            "SELECT id,email,username,concurrency FROM users WHERE id IN (SELECT value FROM json_each(?)) AND status='active' AND deleted_at IS NULL")
            .bind(json!(ids).to_string()).fetch_all(db).await?;
        for (id, email, name, capacity) in rows {
            let mut usage = Utilization::default();
            usage.add(capacity, loads[&id]);
            let mut item = json!(usage);
            item["user_id"] = json!(id);
            item["user_email"] = json!(email);
            item["username"] = json!(name);
            users.insert(id, item);
        }
    }
    Ok(json!({"enabled":true,"user":users,"timestamp":now}))
}
