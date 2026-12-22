use super::{
    AdminCredential, Error, Result, ScopedPermission, account_id, batch_ids, edit::scoped,
    record_change, write_access,
};
use crate::{Store, proxies};
use axum::{
    body::Bytes,
    extract::{Path, Query, State, rejection::BytesRejection},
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

async fn archive_member(db: &mut SqliteConnection, id: &str, token: &str) -> Result<()> {
    let changed = sqlx::query(
        "UPDATE upstream_accounts SET deleted_at=strftime('%Y-%m-%dT%H:%M:%fZ','now'),archive_token=?
         WHERE id=? AND deleted_at IS NULL",
    )
    .bind(token)
    .bind(id)
    .execute(&mut *db)
    .await?;
    if changed.rows_affected() == 0 {
        return Err(Error::AccountNotFound);
    }
    let mut groups: Vec<String> = sqlx::query_scalar(
        "SELECT group_id FROM upstream_account_groups WHERE account_id=?",
    )
    .bind(id)
    .fetch_all(&mut *db)
    .await?;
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
    let active: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM managed_upstream_accounts WHERE id=? AND deleted_at IS NULL)",
    )
    .bind(id)
    .fetch_one(&mut *db)
    .await?;
    if !active {
        return Err(Error::AccountNotFound);
    }
    let token = uuid::Uuid::new_v4().to_string();
    let shadows: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM managed_upstream_accounts
        WHERE parent_account_id=? AND quota_dimension='spark' AND deleted_at IS NULL",
    )
    .bind(id)
    .fetch_all(&mut *db)
    .await?;
    for shadow in shadows {
        archive_member(db, &shadow, &token).await?;
    }
    archive_member(db, id, &token).await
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
        json!({"message":"Account archived successfully"})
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

async fn archive_selected(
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
            Err(Error::AccountNotFound) => {
                for id in members {
                    failures.insert(id, "account not found");
                }
            }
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
        archive_selected(&store, &actor, ids).await?,
    ))
}

#[derive(serde::Deserialize, Default)]
#[serde(default)]
pub(super) struct Filters {
    page: Option<i64>,
    page_size: Option<i64>,
    search: String,
}

async fn archived_page(
    db: &mut SqliteConnection,
    store: &Store,
    zone: chrono_tz::Tz,
    filters: Filters,
) -> Result<Value> {
    let size = filters.page_size.unwrap_or(20).clamp(1, 100);
    let search = filters.search.trim();
    let total: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM managed_upstream_accounts
         WHERE deleted_at IS NOT NULL AND (instr(lower(name),lower(?1)) OR instr(id,lower(?1)))",
    )
    .bind(search)
    .fetch_one(&mut *db)
    .await?;
    let pages = ((total + size - 1) / size).max(1);
    let page = filters.page.unwrap_or(1).clamp(1, pages);
    let rows = sqlx::query_as::<_, (String, String, String, String, String, Option<String>, Option<String>, Option<Vec<u8>>)>(
        "SELECT a.id,a.name,a.account_type,a.deleted_at,a.archive_token,p.name,d.subscription_tier,d.envelope
         FROM managed_upstream_accounts a LEFT JOIN managed_upstream_accounts p ON p.id=a.parent_account_id
         LEFT JOIN upstream_account_data d ON d.account_id=a.id
         WHERE a.deleted_at IS NOT NULL AND (instr(lower(a.name),lower(?1)) OR instr(a.id,lower(?1)))
         ORDER BY a.deleted_at DESC,a.id DESC LIMIT ?2 OFFSET ?3",
    )
    .bind(search)
    .bind(size)
    .bind((page - 1) * size)
    .fetch_all(&mut *db)
    .await?;
    let mut items = Vec::with_capacity(rows.len());
    for (id, name, kind, time, token, parent, tier, envelope) in rows {
        let saved = envelope.as_deref()
            .and_then(|bytes| super::crypto::open(&store.1, &id, bytes).ok())
            .and_then(|fields| fields.extra)
            .and_then(|mut extra| extra.remove("model_fingerprint"));
        let fingerprint = super::fingerprint::archived_result(db, store, &id, saved).await?;
        let profit = crate::usage_history::archived_profit(db, &id, zone).await;
        items.push(json!({
            "id": id, "name": name, "type": kind, "archived_at": time,
            "archive_token": token, "parent_name": parent, "subscription_tier": tier,
            "model_fingerprint": fingerprint, "profit": profit,
        }));
    }
    Ok(json!({"items":items,"total":total,"page":page,"page_size":size,"pages":pages}))
}

pub(super) async fn list(
    State(store): State<Store>,
    actor: super::FullAdmin,
    Query(filters): Query<Filters>,
    axum::Extension(zone): axum::Extension<chrono_tz::Tz>,
) -> Result<Response> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    actor.owner(&mut tx).await?;
    let page = archived_page(&mut tx, &store, zone, filters).await?;
    tx.commit().await?;
    Ok(super::fingerprint::private(page))
}

#[derive(serde::Deserialize)]
pub(super) struct ArchiveVersion {
    archive_token: String,
}

fn conflict(reason: &'static str, message: &'static str) -> Error {
    Error::ProxyFailure(StatusCode::CONFLICT, reason, message)
}

async fn archived_target(db: &mut SqliteConnection, id: &str, token: &str) -> Result<Option<String>> {
    sqlx::query_scalar::<_, Option<String>>(
        "SELECT parent_account_id FROM managed_upstream_accounts
         WHERE id=? AND deleted_at IS NOT NULL AND archive_token=?",
    )
    .bind(id)
    .bind(token)
    .fetch_optional(db)
    .await?
    .ok_or_else(|| conflict("ARCHIVE_CHANGED", "Account archive has changed"))
}

pub(super) async fn profile(
    State(store): State<Store>,
    actor: super::FullAdmin,
    Path(raw): Path<String>,
    Query(version): Query<ArchiveVersion>,
) -> Result<Response> {
    let id = account_id(&raw)?;
    let mut tx = store.0.begin().await?;
    actor.owner(&mut tx).await?;
    let parent = archived_target(&mut tx, &id, &version.archive_token).await?;
    let (kind, envelope): (String, Vec<u8>) = sqlx::query_as(
        "SELECT a.account_type,d.envelope FROM upstream_accounts a
         JOIN upstream_account_data d ON d.account_id=a.id WHERE a.id=?",
    )
    .bind(&id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Error::AccountNotFound)?;
    let fields = super::crypto::open(&store.1, &id, &envelope)?;
    let mut profile = json!({"notes": fields.notes});
    if kind == "apikey" {
        profile["base_url"] = fields.credentials.get("base_url").cloned().unwrap_or_default();
        profile["has_api_key"] = json!(fields.credentials.get("api_key")
            .and_then(Value::as_str).is_some_and(|s| !s.is_empty()));
    } else if parent.is_none() {
        let mut login = super::login_records::login_fields(&fields.credentials);
        if login["login_username"] == "" {
            login["login_username"] = fields.credentials.get("email").cloned().unwrap_or_default();
        }
        profile["login"] = login;
    }
    tx.commit().await?;
    Ok(super::fingerprint::private(profile))
}

async fn restore_on(db: &mut SqliteConnection, id: &str, token: &str) -> Result<()> {
    if let Some(parent) = archived_target(db, id, token).await? {
        let active: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM managed_upstream_accounts WHERE id=? AND deleted_at IS NULL)",
        )
        .bind(parent)
        .fetch_one(&mut *db)
        .await?;
        if !active {
            return Err(conflict("ARCHIVED_PARENT", "Restore the parent account first"));
        }
    }
    // Restore only shadows that were archived together with this parent.
    let restored: Vec<String> = sqlx::query_scalar(
        "UPDATE upstream_accounts SET deleted_at=NULL, archive_token=NULL
         WHERE id IN (SELECT id FROM managed_upstream_accounts WHERE id=?1 OR parent_account_id=?1)
         AND deleted_at IS NOT NULL AND archive_token=?2 RETURNING id",
    )
    .bind(id)
    .bind(token)
    .fetch_all(&mut *db)
    .await
    .map_err(|err| {
        if err.as_database_error().is_some_and(|e| e.is_unique_violation()) {
            conflict("RESTORE_CONFLICT", "An active account conflicts with this archive")
        } else {
            Error::from(err)
        }
    })?;
    super::notify_bulk_change(db, &restored).await
}

async fn purge_on(db: &mut SqliteConnection, id: &str, token: &str) -> Result<()> {
    archived_target(db, id, token).await?;
    let (children, unsettled): (bool, bool) = sqlx::query_as(
        "SELECT EXISTS(SELECT 1 FROM upstream_accounts WHERE parent_account_id=?1),
                EXISTS(SELECT 1 FROM message_calls WHERE account_id=?1 AND state<>'settled')",
    )
    .bind(id)
    .fetch_one(&mut *db)
    .await?;
    if children {
        return Err(conflict("ACCOUNT_HAS_SHADOWS", "Delete archived shadows first"));
    }
    if unsettled {
        return Err(conflict("ACCOUNT_UNSETTLED", "Account has unsettled requests"));
    }
    sqlx::query("DELETE FROM account_session_samples WHERE account_id=?")
        .bind(id)
        .execute(&mut *db)
        .await?;
    sqlx::query("DELETE FROM account_import_origins WHERE account_id=?")
        .bind(id)
        .execute(&mut *db)
        .await?;
    // The foreign keys cascade credentials, group links, plans and runtime state.
    let removed = sqlx::query(
        "DELETE FROM upstream_accounts WHERE id=? AND deleted_at IS NOT NULL AND archive_token=?",
    )
    .bind(id)
    .bind(token)
    .execute(&mut *db)
    .await?;
    if removed.rows_affected() != 1 {
        return Err(Error::AccountNotFound);
    }
    record_change(db, id).await
}

pub(super) async fn restore(
    State(store): State<Store>,
    actor: super::FullAdmin,
    Path(raw): Path<String>,
    Query(version): Query<ArchiveVersion>,
) -> Result<Response> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    actor.authorize_write(&mut tx).await?;
    restore_on(&mut tx, &account_id(&raw)?, &version.archive_token).await?;
    tx.commit().await?;
    Ok(proxies::success(json!({"restored":true})))
}

pub(super) async fn purge(
    State(store): State<Store>,
    actor: super::FullAdmin,
    Path(raw): Path<String>,
    Query(version): Query<ArchiveVersion>,
) -> Result<Response> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    actor.authorize_write(&mut tx).await?;
    purge_on(&mut tx, &account_id(&raw)?, &version.archive_token).await?;
    tx.commit().await?;
    Ok(proxies::success(json!({"deleted":true})))
}
