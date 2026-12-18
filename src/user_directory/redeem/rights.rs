use super::{Error, Result, Row, amount};
use crate::{
    subscription_defaults::{self, Source},
    wallet::{Amount, Balances, consume_grants},
};
use axum::http::StatusCode;
use chrono::{DateTime, Days};
use chrono_tz::Tz;
use sqlx::SqliteConnection;

pub(super) async fn apply(
    db: &mut SqliteConnection,
    row: &Row,
    owner: &str,
    at: i64,
    zone: Tz,
) -> Result<()> {
    match row.kind.as_str() {
        "balance" => wallet(db, row, owner, at).await?,
        "concurrency" => {
            let delta = i64::try_from(amount(&row.value)?.units() / 100_000_000)
                .map_err(|_| Error::RedeemStorage)?;
            let changed = sqlx::query("UPDATE users SET concurrency=max(0,concurrency+?1),updated_at=?2 WHERE id=?3 AND deleted_at IS NULL AND concurrency+?1<=2147483647")
                .bind(delta).bind(super::super::rows::stamp(at)?).bind(owner).execute(db).await?;
            if changed.rows_affected() != 1 {
                return Err(Error::RedeemStorage);
            }
        }
        "subscription" => subscription(db, row, owner, at, zone).await?,
        _ => return Err(Error::RedeemStorage),
    }
    Ok(())
}

async fn wallet(db: &mut SqliteConnection, row: &Row, owner: &str, at: i64) -> Result<()> {
    // A legacy opening alone cannot establish which bonus grants funded it or
    // whether the same voucher already appears in the old wallet journal.
    let incomplete:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM installation i WHERE i.native_dispatch=0 AND NOT EXISTS(
        SELECT 1 FROM legacy_usage_manifest u JOIN legacy_wallet_history_manifest h USING(singleton,source_id)
        JOIN legacy_point_manifest p USING(singleton,source_id) JOIN legacy_grant_manifest g USING(singleton,source_id)
        WHERE u.singleton=i.singleton AND h.records=p.records))").fetch_one(&mut *db).await?;
    if incomplete {
        return Err(Error::BalanceHistoryData);
    }
    let value = amount(&row.value)?;
    let zero = Amount::default();
    if value == zero {
        return Err(Error::RedeemStorage);
    }
    let balances: Balances = sqlx::query_as("SELECT * FROM wallet_balances WHERE user_id=?")
        .bind(owner)
        .fetch_one(&mut *db)
        .await?;
    let [r, b, ..] = balances.amounts().ok_or(Error::RedeemStorage)?;
    let (action, bonus_delta) = if value > zero {
        sqlx::query("INSERT INTO wallet_bonus_grants(id,user_id,original_amount,remaining_amount,source_type,source_id,status,created_at_us,updated_at_us) VALUES(?1,?2,?3,?3,'redeem_code',?4,'active',?5,?5)")
            .bind(uuid::Uuid::now_v7().to_string()).bind(owner).bind(value.text()).bind(&row.id).bind(at).execute(&mut *db).await?;
        ("credit", value.units())
    } else {
        let debit = Amount::from_units(-value.units()).ok_or(Error::RedeemStorage)?;
        if r.units() + b.units() < debit.units() {
            return Err(Error::Protected(
                "INSUFFICIENT_BALANCE",
                "insufficient balance",
            ));
        }
        let take = consume_grants(db, owner, debit.min(b.max(zero)), at)
            .await
            .map_err(|_| Error::RedeemStorage)?;
        ("debit", -take.units())
    };
    let checked = |n| Amount::from_units(n).ok_or(Error::RedeemStorage);
    let rd = checked(value.units() - bonus_delta)?;
    let bd = checked(bonus_delta)?;
    let after_r = checked(r.units() + rd.units())?;
    let after_b = checked(b.units() + bd.units())?;
    sqlx::query("UPDATE wallet_balances SET recharge_balance=?,bonus_balance=? WHERE user_id=?")
        .bind(after_r.text())
        .bind(after_b.text())
        .bind(owner)
        .execute(&mut *db)
        .await?;
    sqlx::query("UPDATE users SET updated_at=? WHERE id=?")
        .bind(super::super::rows::stamp(at)?)
        .bind(owner)
        .execute(&mut *db)
        .await?;
    sqlx::query("INSERT INTO redeem_wallet_events(id,user_id,source_id,action,amount,notes,created_at_us,recharge_amount,bonus_amount,recharge_before,recharge_after,bonus_before,bonus_after) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)")
        .bind(uuid::Uuid::now_v7().to_string()).bind(owner).bind(&row.id).bind(action).bind(value.text()).bind(row.notes.as_deref().unwrap_or("")).bind(at)
        .bind(rd.text()).bind(bd.text()).bind(r.text()).bind(after_r.text()).bind(b.text()).bind(after_b.text()).execute(db).await?;
    Ok(())
}

async fn subscription(
    db: &mut SqliteConnection,
    row: &Row,
    owner: &str,
    at: i64,
    zone: Tz,
) -> Result<()> {
    let group = row.group_id.as_deref().ok_or(Error::Protected(
        "REDEEM_CODE_INVALID",
        "invalid subscription redeem code: missing group_id",
    ))?;
    let incomplete:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM installation WHERE native_dispatch=0) AND NOT EXISTS(SELECT 1 FROM subscription_read_policy WHERE pending_known)").fetch_one(&mut *db).await?;
    if incomplete {
        return Err(Error::RedeemFailure(
            StatusCode::SERVICE_UNAVAILABLE,
            "SUBSCRIPTION_HISTORY_UNAVAILABLE",
            "Subscription history has not been verified".into(),
        ));
    }
    if row.validity_days < 0 {
        let (id, prior):(String,i64)=sqlx::query_as("SELECT id,expires_at_us FROM user_subscriptions WHERE user_id=? AND group_id=? AND deleted_at IS NULL").bind(owner).bind(group).fetch_optional(&mut *db).await?
            .ok_or_else(||Error::RedeemFailure(StatusCode::NOT_FOUND,"SUBSCRIPTION_NOT_FOUND","subscription not found".into()))?;
        let days = row.validity_days.unsigned_abs();
        let date = DateTime::from_timestamp_micros(prior)
            .ok_or(Error::RedeemStorage)?
            .with_timezone(&zone);
        let end = date
            .naive_local()
            .checked_sub_days(Days::new(days))
            .map(|v| crate::usage_history::wall(v, zone))
            .unwrap_or(i64::MIN);
        let notes = format!("通过兑换码 {} 退款扣减 {days} 天", row.code);
        sqlx::query("UPDATE user_subscriptions SET expires_at_us=?1,status=CASE WHEN ?2 THEN 'expired' ELSE status END,notes=CASE WHEN coalesce(notes,'')='' THEN ?3 ELSE notes||char(10)||?3 END,updated_at_us=?4 WHERE id=?5")
            .bind(end.max(at)).bind(end<=at).bind(notes).bind(at).bind(id).execute(db).await?;
        return Ok(());
    }
    let days = if row.validity_days == 0 {
        30
    } else {
        row.validity_days.min(36500)
    };
    let notes = format!("通过兑换码 {} 兑换", row.code);
    let outcome = subscription_defaults::grant(
        db,
        owner,
        group,
        days,
        zone,
        Source::Redeem {
            id: &row.id,
            notes: &notes,
        },
    )
    .await?;
    let (status, reason, message) = match outcome {
        "direct" | "pending" => return Ok(()),
        "source_used" | "reused" => return Err(Error::RedeemUsed),
        "missing_group" => (StatusCode::NOT_FOUND, "GROUP_NOT_FOUND", "group not found"),
        "standard_group" => (
            StatusCode::BAD_REQUEST,
            "GROUP_NOT_SUBSCRIPTION_TYPE",
            "group is not a subscription type",
        ),
        "inactive_group" => (
            StatusCode::CONFLICT,
            "SUBSCRIPTION_GROUP_INACTIVE",
            "subscription group is inactive",
        ),
        "missing_platform" => (
            StatusCode::BAD_REQUEST,
            "SUBSCRIPTION_PLATFORM_REQUIRED",
            "subscription group platform is required",
        ),
        "platform_pending" => (
            StatusCode::CONFLICT,
            "SUBSCRIPTION_PLATFORM_PENDING_EXISTS",
            "a pending subscription already exists for this platform",
        ),
        _ => return Err(Error::RedeemStorage),
    };
    Err(Error::RedeemFailure(status, reason, message.into()))
}
