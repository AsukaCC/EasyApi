use super::{Error, Result};
use crate::{Store, auth::scoped::AdminCredential, proxies};
use axum::http::StatusCode;
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::collections::HashSet;

pub(super) async fn default_group(
    db: &mut SqliteConnection,
    platform: &str,
) -> Result<Vec<String>> {
    Ok(sqlx::query_scalar("SELECT id FROM managed_groups WHERE platform=? AND name=? AND status='active' AND deleted_at IS NULL ORDER BY sort_order,id LIMIT 1")
        .bind(platform).bind(format!("{platform}-default")).fetch_all(db).await?)
}

pub(super) async fn notify_groups(
    db: &mut SqliteConnection,
    account: &str,
    groups: &[String],
) -> Result<()> {
    if !groups.is_empty() {
        sqlx::query("INSERT INTO account_scheduler_events(event_type,account_id,payload) VALUES('account_groups_changed',?,?)")
            .bind(account).bind(json!({"group_ids":groups}).to_string()).execute(db).await?;
    }
    Ok(())
}

pub(super) async fn validate(db: &mut SqliteConnection, groups: &[String]) -> Result<()> {
    for group in groups.iter().filter(|s| !s.is_empty()) {
        proxies::database_uuid(group).ok_or(Error::Storage)?;
    }
    // The source batch reader keys its result by the canonical UUID returned by PG.
    let missing: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM json_each(?) sel
         WHERE NOT EXISTS(SELECT 1 FROM managed_groups g WHERE g.id=sel.value AND g.deleted_at IS NULL))",
    )
    .bind(json!(groups).to_string())
    .fetch_one(db)
    .await?;
    if missing {
        return Err(Error::ProxyFailure(
            StatusCode::NOT_FOUND,
            "GROUP_NOT_FOUND",
            "group not found",
        ));
    }
    Ok(())
}

pub(super) async fn replace_on(
    db: &mut SqliteConnection,
    id: &str,
    groups: &[String],
) -> Result<()> {
    let prior: Vec<String> = sqlx::query_scalar(
        "DELETE FROM upstream_account_groups WHERE account_id=? RETURNING group_id",
    )
    .bind(id)
    .fetch_all(&mut *db)
    .await?;
    if !groups.is_empty() {
        // An archived group between validation and this account's turn makes this item fail.
        let inserted = sqlx::query(
            "INSERT INTO upstream_account_groups(account_id,group_id,priority)
             SELECT ?,g.id,sel.key+1 FROM json_each(?) sel
             JOIN managed_groups g ON g.id=sel.value AND g.deleted_at IS NULL",
        )
        .bind(id)
        .bind(json!(groups).to_string())
        .execute(&mut *db)
        .await?;
        if inserted.rows_affected() != groups.len() as u64 {
            return Err(Error::Storage);
        }
        let mut seen = HashSet::new();
        let affected = prior
            .iter()
            .chain(groups)
            .filter(|id| seen.insert(*id))
            .cloned()
            .collect::<Vec<String>>();
        notify_groups(db, id, &affected).await?;
    }
    Ok(())
}

pub(super) async fn apply(
    store: &Store,
    actor: &AdminCredential,
    ids: Vec<String>,
    groups: &[String],
) -> axum::response::Result<Value> {
    let mut succeeded = Vec::new();
    let mut failed = Vec::new();
    let mut results = Vec::with_capacity(ids.len());
    for raw in ids {
        let (mut tx, _) = super::write_access(store, actor, super::ScopedPermission::FullAccess).await?;
        let result = async {
            let id = proxies::database_uuid(&raw)
                .ok_or(Error::Storage)?
                .to_string();
            replace_on(&mut tx, &id, groups).await?;
            tx.commit().await?;
            Ok(())
        }
        .await;
        match result {
            Ok(()) => {
                results.push(json!({"account_id":raw,"success":true}));
                succeeded.push(raw);
            }
            Err(Error::Storage) => {
                results.push(json!({"account_id":raw,"success":false,"error":"internal error"}));
                failed.push(raw);
            }
            Err(e) => return Err(e.into()),
        }
    }
    Ok(
        json!({"success":succeeded.len(),"failed":failed.len(),"success_ids":succeeded,"failed_ids":failed,"results":results}),
    )
}
