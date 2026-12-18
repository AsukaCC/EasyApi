use super::{
    AdminCredential, Error, Result, ScopedPermission, account_id, batch_ids, edit::scoped,
    record_change, write_access,
};
use crate::{Store, proxies};
use axum::{
    body::Bytes,
    extract::{Path, State, rejection::BytesRejection},
    http::StatusCode,
    response::{Response, Result as HttpResult},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;
use std::collections::{BTreeMap, HashMap, HashSet};

fn internal_error() -> Error {
    Error::ProxyFailure(StatusCode::INTERNAL_SERVER_ERROR, "", "internal error")
}

fn service_error(error: Error) -> Error {
    match error {
        Error::Storage => internal_error(),
        other => other,
    }
}

async fn archive_member(db: &mut SqliteConnection, id: &str) -> Result<()> {
    let mut groups: Vec<String> = sqlx::query_scalar(
        "DELETE FROM upstream_account_groups WHERE account_id=? RETURNING group_id",
    )
    .bind(id)
    .fetch_all(&mut *db)
    .await?;
    sqlx::query("DELETE FROM scheduled_test_plans WHERE account_id=?")
        .bind(id)
        .execute(&mut *db)
        .await?;
    sqlx::query("UPDATE upstream_accounts SET deleted_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=? AND deleted_at IS NULL")
        .bind(id).execute(&mut *db).await?;
    if groups.is_empty() {
        return record_change(db, id).await;
    }
    // A pending ordinary change cannot substitute for invalidating former groups.
    groups.sort_unstable();
    let payload = json!({"group_ids":groups}).to_string();
    let key = format!(
        "account_changed:{id}:{:x}",
        Sha256::digest(payload.as_bytes())
    );
    sqlx::query("INSERT INTO account_scheduler_events(event_type,account_id,payload,dedup_key)
        VALUES('account_changed',?,?,?) ON CONFLICT(dedup_key) WHERE dedup_key IS NOT NULL DO NOTHING")
        .bind(id).bind(payload).bind(key).execute(db).await?;
    Ok(())
}

async fn archive_on(db: &mut SqliteConnection, id: &str) -> Result<()> {
    let historical: bool = sqlx::query_scalar("SELECT EXISTS(SELECT id FROM upstream_accounts WHERE id=? EXCEPT SELECT id FROM managed_upstream_accounts WHERE id=?)")
        .bind(id).bind(id).fetch_one(&mut *db).await?;
    if historical {
        return Err(Error::AccountNotFound);
    }
    let shadows: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM managed_upstream_accounts
        WHERE parent_account_id=? AND quota_dimension='spark' AND deleted_at IS NULL",
    )
    .bind(id)
    .fetch_all(&mut *db)
    .await?;
    for shadow in shadows {
        archive_member(db, &shadow).await?;
    }
    archive_member(db, id).await
}

pub(super) async fn single(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(raw): Path<String>,
) -> HttpResult<Response> {
    let (mut tx, policy) = write_access(&store, &actor, ScopedPermission::AccountDelete).await?;
    let commit_error = if policy.is_some() {
        scoped::public_error
    } else {
        service_error
    };
    let data = if let Some(policy) = policy {
        let (id, status) = scoped::authorize_action(&mut tx, &raw, &policy, "accounts.delete")
            .await
            .map_err(scoped::public_error)?;
        archive_on(&mut tx, &id)
            .await
            .map_err(scoped::public_error)?;
        json!({"id":id,"status":status})
    } else {
        archive_on(&mut tx, &account_id(&raw)?)
            .await
            .map_err(service_error)?;
        json!({"message":"Account deleted successfully"})
    };
    tx.commit()
        .await
        .map_err(Error::from)
        .map_err(commit_error)?;
    Ok(proxies::success(data))
}

type Parents = BTreeMap<String, Option<String>>;

async fn selected_accounts(db: &mut SqliteConnection, ids: &[String]) -> Result<Parents> {
    if ids.iter().any(|id| proxies::database_uuid(id).is_none()) {
        return Err(internal_error());
    }
    // The original repository returns canonical strings; the batch handler matches
    // those against the exact input spelling. Valid UUID aliases are missing here.
    let rows = sqlx::query_as::<_, (String, Option<String>)>(
        "SELECT a.id,a.parent_account_id FROM json_each(?) input JOIN managed_upstream_accounts a
        ON a.id=input.value WHERE a.deleted_at IS NULL",
    )
    .bind(serde_json::to_string(ids).map_err(|_| Error::Storage)?)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().collect())
}

fn families(parents: &Parents) -> BTreeMap<&str, Vec<&str>> {
    let mut roots = HashMap::<&str, Option<&str>>::new();
    let mut families = BTreeMap::<&str, Vec<&str>>::new();
    for id in parents.keys().map(String::as_str) {
        let mut seen = HashSet::new();
        let mut current = id;
        let root = loop {
            if let Some(known) = roots.get(current) {
                break *known;
            }
            if !seen.insert(current) {
                break None;
            }
            match parents[current].as_deref() {
                Some(parent) if parents.contains_key(parent) => current = parent,
                _ => break Some(current),
            }
        };
        for member in seen {
            roots.insert(member, root);
        }
        // Like the Go handler, each input reaching a cycle is its own root.
        families.entry(root.unwrap_or(id)).or_default().push(id);
    }
    families
}

async fn delete_selected(
    store: &Store,
    actor: &AdminCredential,
    mut ids: Vec<String>,
) -> HttpResult<Value> {
    let mut tx = store.0.begin().await.map_err(|_| internal_error())?;
    super::write_policy_on(&mut tx, actor, ScopedPermission::FullAccess).await?;
    ids.retain(|id| !id.is_empty());
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() {
        return Err(Error::Bad("account_ids is required").into());
    }
    let parents = selected_accounts(&mut tx, &ids)
        .await
        .map_err(service_error)?;
    tx.commit().await.map_err(|_| internal_error())?;
    let mut failures = BTreeMap::new();
    for id in &ids {
        if !parents.contains_key(id) {
            failures.insert(id.as_str(), "account not found");
        }
    }
    let mut success = Vec::new();
    for (root, members) in families(&parents) {
        match super::write_batch_item(store, actor, async |db| archive_on(db, root).await).await? {
            Ok(()) => success.extend(members),
            Err(Error::Storage) => {
                for id in members {
                    failures.insert(id, "internal error");
                }
            }
            Err(error) => return Err(error.into()),
        }
    }
    success.sort_unstable();
    let errors: Vec<_> = failures
        .iter()
        .map(|(id, error)| json!({"account_id":id,"error":error}))
        .collect();
    Ok(
        json!({"total":ids.len(),"success":success.len(),"failed":failures.len(),
        "success_ids":success,"failed_ids":failures.keys().collect::<Vec<_>>(),"errors":errors}),
    )
}

pub(super) async fn batch(
    State(store): State<Store>,
    actor: AdminCredential,
    body: std::result::Result<Bytes, BytesRejection>,
) -> HttpResult<Response> {
    let ids = batch_ids::parse(&proxies::body_bytes(body)?)?;
    Ok(proxies::success(
        delete_selected(&store, &actor, ids).await?,
    ))
}
