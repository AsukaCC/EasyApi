use super::{Error, FullAdmin, Result, crypto, refresh, success};
use crate::Store;
use axum::{Json, extract::State, response::Response};
use futures_util::{StreamExt, stream};
use serde::Deserialize;
use serde_json::json;
use sqlx::SqliteConnection;
use std::time::Duration;

#[derive(Deserialize)]
pub(super) struct Settings {
    enabled: bool,
}

#[derive(Deserialize)]
pub(super) struct Selection {
    account_ids: Vec<String>,
}

#[derive(sqlx::FromRow)]
struct Inspection {
    enabled: bool,
    running: bool,
    requested: bool,
    finished_at: Option<i64>,
    inspected: i64,
    repaired: i64,
    failed: i64,
}

pub(super) async fn status(State(store): State<Store>, admin: FullAdmin) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    admin.owner(&mut tx).await?;
    let last: Inspection = sqlx::query_as("SELECT * FROM account_pool_monitor WHERE singleton=1")
        .fetch_one(&mut *tx)
        .await?;
    let (total, available, errors, inactive, cooling): (i64, i64, i64, i64, i64) = sqlx::query_as(
        "SELECT count(*),
          count(*) FILTER (WHERE d.status='active' AND d.schedulable
            AND d.fingerprint_cooldown_until_us IS NULL
            AND coalesce(d.rate_limit_reset_at,0)<=unixepoch()
            AND coalesce(d.temp_unschedulable_until,0)<=unixepoch()
            AND coalesce(d.overload_until,0)<=unixepoch()
            AND (d.expires_at IS NULL OR d.expires_at>unixepoch() OR NOT d.auto_pause)),
          count(*) FILTER (WHERE d.status='error' AND d.fingerprint_cooldown_until_us IS NULL),
          count(*) FILTER (WHERE d.status='inactive' AND d.fingerprint_cooldown_until_us IS NULL),
          count(*) FILTER (WHERE d.fingerprint_cooldown_until_us IS NOT NULL)
         FROM managed_upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id
         WHERE a.deleted_at IS NULL",
    )
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(success(json!({
        "total":total,"available":available,"errors":errors,"inactive":inactive,"cooldown":cooling,
        "enabled":last.enabled,"running":last.running || last.requested,
        "finished_at":last.finished_at,"inspected":last.inspected,
        "repaired":last.repaired,"failed":last.failed
    })))
}

pub(super) async fn configure(
    State(store): State<Store>,
    admin: FullAdmin,
    Json(input): Json<Settings>,
) -> Result<Response> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    admin.authorize_write(&mut tx).await?;
    sqlx::query("UPDATE account_pool_monitor SET enabled=? WHERE singleton=1")
        .bind(input.enabled)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(success(json!({"enabled":input.enabled})))
}

pub(super) async fn inspect(State(store): State<Store>, admin: FullAdmin) -> Result<Response> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    admin.authorize_write(&mut tx).await?;
    sqlx::query("UPDATE account_pool_monitor SET requested=1 WHERE singleton=1 AND running=0")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(success(json!({"running":true})))
}

pub(super) fn recoverable(message: &str) -> bool {
    let message = message.to_lowercase();
    (message.contains("401")
        || message.contains("token expired")
        || message.contains("token_expired"))
        && ![
            "revoked",
            "invalidated",
            "permanent",
            "disabled",
            "banned",
            "deactivated",
            "suspended",
        ]
        .iter()
        .any(|word| message.contains(word))
}

pub(super) async fn check_target(db: &mut SqliteConnection, id: &str) -> Result<()> {
    let valid: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM managed_upstream_accounts a
         JOIN upstream_account_data d ON d.account_id=a.id
         WHERE a.id=? AND a.account_type='oauth' AND a.parent_account_id IS NULL
           AND a.deleted_at IS NULL AND d.status='error' AND d.schedulable=1
           AND d.fingerprint_cooldown_until_us IS NULL
           AND (d.expires_at IS NULL OR d.expires_at>unixepoch() OR NOT d.auto_pause)
           AND coalesce(d.rate_limit_reset_at,0)<=unixepoch())",
    )
    .bind(id)
    .fetch_one(db)
    .await?;
    if !valid {
        return Err(Error::AccountNotFound);
    }
    Ok(())
}

async fn scan(store: &Store) -> Result<()> {
    let rows: Vec<(String, String, String, bool)> = sqlx::query_as(
        "SELECT a.id,a.account_type,d.status,a.parent_account_id IS NULL AND d.schedulable AND d.fingerprint_cooldown_until_us IS NULL
         FROM managed_upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id
         WHERE a.deleted_at IS NULL",
    )
    .fetch_all(&store.0)
    .await?;
    let inspected = rows.len() as i64;
    let targets = rows
        .into_iter()
        .filter(|(_, kind, status, eligible)| *eligible && kind == "oauth" && status == "error");
    let mut pending = stream::iter(targets)
        .map(|(id, ..)| async move { refresh::inspect_account(store, &id).await })
        .buffer_unordered(4);
    let mut repaired = 0;
    let mut failed = 0;
    while let Some(result) = pending.next().await {
        match result {
            Ok(()) => repaired += 1,
            Err(Error::AccountNotFound) => (),
            Err(_) => failed += 1,
        }
    }
    sqlx::query(
        "UPDATE account_pool_monitor SET running=0,finished_at=unixepoch(),
        inspected=?,repaired=?,failed=? WHERE singleton=1",
    )
    .bind(inspected)
    .bind(repaired)
    .bind(failed)
    .execute(&store.0)
    .await?;
    Ok(())
}

impl Store {
    pub async fn run_pool_monitor(&self) {
        // A single worker owns this state. Resume a scan interrupted by a restart.
        let mut tick = tokio::time::interval(Duration::from_secs(5));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tick.tick().await;
            let due = sqlx::query_scalar::<_, bool>(
                "SELECT requested OR running OR (enabled AND coalesce(finished_at,0)<=unixepoch()-300)
                 FROM account_pool_monitor WHERE singleton=1",
            ).fetch_one(&self.0).await;
            if !matches!(due, Ok(true)) {
                continue;
            }
            let claimed = sqlx::query("UPDATE account_pool_monitor SET requested=0,running=1
                WHERE singleton=1 AND (requested OR running OR (enabled AND coalesce(finished_at,0)<=unixepoch()-300))")
                .execute(&self.0).await;
            if claimed.is_ok_and(|change| change.rows_affected() == 1) && scan(self).await.is_err()
            {
                self.log_warning("accounts.monitor", "Account pool inspection deferred");
                tokio::time::sleep(Duration::from_secs(300)).await;
            }
        }
    }
}

async fn disconnect(store: &Store, admin: &FullAdmin, id: &str) -> Result<()> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    admin.authorize_write(&mut tx).await?;
    let envelope: Vec<u8> = sqlx::query_scalar(
        "SELECT d.envelope FROM managed_upstream_accounts a
         JOIN upstream_account_data d ON d.account_id=a.id
         WHERE a.id=? AND a.deleted_at IS NULL AND a.parent_account_id IS NULL AND a.account_type='oauth'",
    ).bind(id).fetch_optional(&mut *tx).await?.ok_or(Error::AccountNotFound)?;
    if refresh::busy(&mut tx, id).await? {
        return Err(Error::Conflict);
    }
    let mut fields = crypto::open(&store.1, id, &envelope)?;
    refresh::openai::clear_oauth(&mut fields.credentials);
    for key in [
        "access_token",
        "session_token",
        "session_key",
        "cookie",
        "api_key",
        "auth_mode",
        "openai_auth_mode",
        "personal_access_token",
    ] {
        fields.credentials.remove(key);
    }
    fields.error_message.clear();
    refresh::persist(&mut tx, store, id, "openai", "oauth", &mut fields).await?;
    sqlx::query("UPDATE upstream_account_data SET status='inactive' WHERE account_id=?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

pub(super) async fn logout(
    State(store): State<Store>,
    admin: FullAdmin,
    Json(input): Json<Selection>,
) -> Result<Response> {
    let mut ids = input.account_ids;
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() || ids.len() > 500 {
        return Err(Error::Bad("Select 1 to 500 accounts"));
    }
    let mut failed = Vec::new();
    for id in &ids {
        match disconnect(&store, &admin, id).await {
            Ok(()) => (),
            Err(Error::AccountNotFound | Error::Conflict) => failed.push(id),
            Err(error) => return Err(error),
        }
    }
    Ok(success(
        json!({"success":ids.len()-failed.len(),"failed_ids":failed}),
    ))
}
