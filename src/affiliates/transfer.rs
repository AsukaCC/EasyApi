use super::{credit, detail};
use crate::{Store, auth::Error, proxies::success, wallet::Amount};
use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::json;
use sqlx::SqliteConnection;

/// All callers hold the SQLite writer lock from before thaw through the
/// wallet receipt and ledger snapshot. A concurrent pass sees the net remainder.
pub(super) async fn transfer(
    db: &mut SqliteConnection,
    user: &str,
    now: i64,
) -> Result<Option<(Amount, Amount)>, Error> {
    if !super::rebate::source_ready(db).await? {
        return Ok(None);
    }
    detail::ensure_profile(db, user, now).await?;
    detail::thaw(db, user, now).await?;
    let (quota, frozen, history): (String, String, String) = sqlx::query_as(
        "SELECT aff_quota,aff_frozen_quota,aff_history_quota FROM user_affiliates WHERE user_id=?",
    )
    .bind(user)
    .fetch_one(&mut *db)
    .await?;
    let available = crate::wallet::available_affiliate_quota(db, user, &quota, None)
        .await
        .map_err(|_| Error::Unavailable)?;
    if available == Amount::default() {
        return Ok(None);
    }
    let remaining = Amount::canonical(&quota)
        .and_then(|q| q.stored_sub(available))
        .ok_or(Error::Unavailable)?
        .text();
    let grant_id = uuid::Uuid::now_v7().to_string();
    let credited = credit::credit(
        db,
        user,
        credit::CreditSource::Transfer {
            grant_id: &grant_id,
        },
        available,
        now,
    )
    .await
    .map_err(|_| Error::Unavailable)?;
    if !credited {
        return Err(Error::Unavailable);
    }
    let (recharge, bonus): (String, String) = sqlx::query_as(
        "SELECT recharge_balance,bonus_balance FROM wallet_balances WHERE user_id=?",
    )
    .bind(user)
    .fetch_one(&mut *db)
    .await?;
    let mut balance = Amount::canonical(&recharge).ok_or(Error::Unavailable)?;
    balance
        .add(Amount::canonical(&bonus).ok_or(Error::Unavailable)?)
        .ok_or(Error::Unavailable)?;
    let balance = balance.max(Amount::default());
    // The persisted ledger snapshot, like the source NUMERIC(20,8), must fit the stored range.
    let balance = Amount::from_units(balance.units()).ok_or(Error::Unavailable)?;
    sqlx::query("UPDATE user_affiliates SET aff_quota=?,updated_us=? WHERE user_id=?")
        .bind(&remaining)
        .bind(now)
        .bind(user)
        .execute(&mut *db)
        .await?;
    sqlx::query("UPDATE users SET updated_at=? WHERE id=?")
        .bind(super::timestamp(now)?)
        .bind(user)
        .execute(&mut *db)
        .await?;
    sqlx::query("INSERT INTO user_affiliate_ledger(id,user_id,action,amount,balance_after,aff_quota_after,aff_frozen_quota_after,aff_history_quota_after,created_us,updated_us)
        VALUES(?1,?2,'transfer',?3,?4,?5,?6,?7,?8,?8)")
        .bind(uuid::Uuid::now_v7().to_string()).bind(user).bind(available.text()).bind(balance.text())
        .bind(remaining).bind(frozen).bind(history).bind(now).execute(db).await?;
    Ok(Some((available, balance)))
}

pub(super) async fn post(
    State(store): State<Store>,
    headers: HeaderMap,
) -> Result<Response, Error> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    // Previously earned points still belong to the authenticated user when
    // referral incentives are cleared. New bindings remain policy-gated.
    let user = store.panel_owner_on(&mut tx, &headers).await?;
    let now =
        chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    let Some((transferred, balance)) = transfer(&mut tx, &user, now).await? else {
        return Ok((StatusCode::BAD_REQUEST,Json(json!({"code":400,"reason":"AFFILIATE_QUOTA_EMPTY","message":"no affiliate quota available to transfer"}))).into_response());
    };
    tx.commit().await?;
    Ok(success(
        json!({"transferred_quota":transferred.number(),"balance":balance.number()}),
    ))
}
