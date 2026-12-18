use super::{Error, Result, Row, Store, now, success};
use axum::{
    Extension, Json,
    extract::{State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use chrono_tz::Tz;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use sqlx::{Connection, SqliteConnection};
use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
};

#[derive(Clone, Default)]
pub(super) struct Locks {
    active: Arc<Mutex<HashSet<[u8; 32]>>>,
}
pub(super) struct Guard {
    locks: Locks,
    key: [u8; 32],
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.locks
            .active
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&self.key);
    }
}
impl Locks {
    pub(super) fn acquire(&self, code: &str) -> Result<Guard> {
        let key = Sha256::digest(code.as_bytes()).into();
        if !self
            .active
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(key)
        {
            return Err(Error::RedeemFailure(
                StatusCode::CONFLICT,
                "REDEEM_CODE_LOCKED",
                "redeem code is being processed, please try again".into(),
            ));
        }
        Ok(Guard {
            locks: self.clone(),
            key,
        })
    }
}
#[derive(Deserialize)]
pub(super) struct Input {
    code: String,
}

async fn check_rate(db: &mut SqliteConnection, owner: &str, at: i64) -> Result<()> {
    let limited:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM redeem_failures WHERE user_id=? AND attempts>=20 AND expires_us>?)")
        .bind(owner).bind(at).fetch_one(db).await?;
    if limited {
        return Err(Error::RedeemFailure(
            StatusCode::TOO_MANY_REQUESTS,
            "REDEEM_RATE_LIMITED",
            "too many failed attempts, please try again later".into(),
        ));
    }
    Ok(())
}

pub(super) async fn member(
    State(store): State<Store>,
    headers: HeaderMap,
    Extension(locks): Extension<Locks>,
    body: std::result::Result<Json<Input>, JsonRejection>,
    zone: Tz,
) -> Result<Response> {
    let mut read = store.0.begin().await?;
    let owner = store.panel_owner_on(&mut read, &headers).await?;
    let Json(input) =
        body.map_err(|_| Error::Protected("", "Invalid request: invalid redeem code"))?;
    if input.code.is_empty() {
        return Err(Error::Protected("", "Invalid request: code is required"));
    }
    check_rate(&mut read, &owner, now()).await?;
    read.commit().await?;
    let _guard = locks.acquire(&input.code)?;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let owner = store.panel_owner_on(&mut tx, &headers).await?;
    let row = attempt(&mut tx, &owner, &input.code, zone).await;
    // attempt rolls back the rights savepoint on errors and retains only the failure counter.
    let result = match row {
        Ok(row) => Ok(success(row.base_value(now())?)),
        Err(Error::Data) => return Err(Error::Data),
        Err(e) => Err(e),
    };
    tx.commit().await?;
    result
}

pub(super) async fn attempt(
    db: &mut SqliteConnection,
    owner: &str,
    code: &str,
    zone: Tz,
) -> Result<Row> {
    let at = now();
    check_rate(db, owner, at).await?;
    let mut save = db.begin().await?;
    let outcome = apply(&mut save, owner, code, at, zone).await;
    match outcome {
        Ok(row) => {
            save.commit().await?;
            Ok(row)
        }
        Err(err) => {
            save.rollback().await?;
            if matches!(
                &err,
                Error::RedeemMissing
                    | Error::RedeemUsed
                    | Error::RedeemFailure(_, "REDEEM_CODE_EXPIRED", _)
            ) {
                sqlx::query("INSERT INTO redeem_failures(user_id,attempts,expires_us) SELECT id,1,?2+3600000000 FROM users WHERE id=?1
                    ON CONFLICT(user_id) DO UPDATE SET attempts=CASE WHEN expires_us<=?2 THEN 1 ELSE attempts+1 END,expires_us=excluded.expires_us")
                    .bind(owner).bind(at).execute(db).await?;
            }
            Err(err)
        }
    }
}

async fn apply(
    db: &mut SqliteConnection,
    owner: &str,
    code: &str,
    at: i64,
    zone: Tz,
) -> Result<Row> {
    let row: Row = sqlx::query_as("SELECT * FROM redeem_codes WHERE code=?")
        .bind(code)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(Error::RedeemMissing)?;
    if row.status == "expired" || row.status == "unused" && row.expires_us.is_some_and(|t| t <= at)
    {
        return Err(Error::RedeemFailure(
            StatusCode::CONFLICT,
            "REDEEM_CODE_EXPIRED",
            "redeem code expired".into(),
        ));
    }
    if row.status != "unused" || row.used_by.is_some() || row.used_us.is_some() {
        return Err(Error::RedeemUsed);
    }
    match row.kind.as_str() {
        "subscription" if row.group_id.is_none() => {
            return Err(Error::Protected(
                "REDEEM_CODE_INVALID",
                "invalid subscription redeem code: missing group_id",
            ));
        }
        "balance" | "concurrency" | "subscription" => (),
        kind => {
            return Err(Error::RedeemFailure(
                StatusCode::BAD_REQUEST,
                "REDEEM_CODE_UNSUPPORTED_TYPE",
                if kind == "invitation" {
                    "invitation codes can only be used during registration".into()
                } else {
                    format!("unsupported redeem type: {kind}")
                },
            ));
        }
    }
    let active: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE id=? AND deleted_at IS NULL)")
            .bind(owner)
            .fetch_one(&mut *db)
            .await?;
    if !active {
        return Err(Error::NotFound);
    }
    let credit = Sha256::digest(format!("wallet-redeem:{}", row.id));
    let debit = Sha256::digest(format!("wallet-redeem-debit:{}", row.id));
    let used:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM consumed_redeem_ids WHERE id=?1)
        OR EXISTS(SELECT 1 FROM legacy_wallet_idempotency WHERE digest IN (?2,?3))
        OR EXISTS(SELECT 1 FROM pending_subscriptions WHERE source_type='redeem_code' AND source_id<>'' AND source_id=?1)
        OR EXISTS(SELECT 1 FROM wallet_bonus_grants WHERE source_type='redeem_code' AND source_id=?1)
        OR EXISTS(SELECT 1 FROM legacy_wallet_history h JOIN legacy_point_details p USING(id) WHERE h.source_id=?1 AND p.source_type='redeem_code')")
        .bind(&row.id).bind(&credit[..]).bind(&debit[..]).fetch_one(&mut *db).await?;
    if used {
        return Err(Error::RedeemUsed);
    }
    super::rights::apply(db, &row, owner, at, zone).await?;
    let updated:Row=sqlx::query_as("UPDATE redeem_codes SET status='used',used_by=?,used_us=? WHERE id=? AND status='unused' RETURNING *")
        .bind(owner).bind(at).bind(&row.id).fetch_optional(db).await?.ok_or(Error::RedeemUsed)?;
    updated.base_value(at)?;
    Ok(updated)
}
