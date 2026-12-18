//! Full account DTOs expose each link even when its group has been archived.
use super::{Error, Result};
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::collections::{HashMap, HashSet};

#[derive(sqlx::FromRow)]
struct Link {
    group_id: String,
    account_id: String,
    priority: i64,
    created_us: Option<i64>,
}

pub(super) async fn attach(db: &mut SqliteConnection, items: &mut [Value]) -> Result<()> {
    if items.is_empty() {
        return Ok(());
    }
    let ids: Vec<_> = items.iter().map(|item| &item["id"]).collect();
    let links: Vec<Link> = sqlx::query_as(
        "SELECT m.account_id,m.group_id,m.priority,m.created_us FROM upstream_account_groups m
         LEFT JOIN groups g ON g.id=m.group_id
         WHERE m.account_id IN (SELECT value FROM json_each(?))
         ORDER BY m.account_id,m.priority,g.sort_order,m.group_id",
    )
    .bind(json!(ids).to_string())
    .fetch_all(&mut *db)
    .await?;
    let groups: HashSet<_> = links.iter().map(|link| &link.group_id).collect();
    let catalog = crate::groups::subscription_groups(db, &json!(groups).to_string())
        .await
        .map_err(|_| Error::Storage)?;
    let mut by_account: HashMap<String, Vec<Link>> = HashMap::new();
    for link in links {
        by_account
            .entry(link.account_id.clone())
            .or_default()
            .push(link);
    }
    for item in items {
        let id = item["id"].as_str().ok_or(Error::Storage)?;
        let mut memberships = Vec::new();
        let mut ids = Vec::new();
        let mut groups = Vec::new();
        for link in by_account.remove(id).unwrap_or_default() {
            let created = link
                .created_us
                .map(|us| chrono::DateTime::from_timestamp_micros(us).ok_or(Error::Storage))
                .transpose()?;
            let mut membership = json!({"account_id":id, "group_id":link.group_id,
                "priority":link.priority, "created_at":created});
            if let Some(group) = catalog.get(&link.group_id) {
                membership["group"] = group.clone();
                groups.push(group.clone());
            }
            memberships.push(membership);
            ids.push(link.group_id);
        }
        if !memberships.is_empty() {
            item["account_groups"] = Value::Array(memberships);
        }
        item["group_ids"] = json!(ids);
        item["groups"] = Value::Array(groups);
    }
    Ok(())
}
