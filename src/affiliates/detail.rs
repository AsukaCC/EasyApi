use super::{code, progress::timestamp, reward_config};
use crate::{Store, auth::Error, wallet::Amount};
use axum::{
    Extension, Json,
    extract::State,
    http::HeaderMap,
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Datelike, Utc};
use chrono_tz::Tz;
use futures_util::TryStreamExt;
use serde_json::{Value, json};
use sqlx::{Acquire, SqliteConnection};

#[derive(sqlx::FromRow)]
pub(super) struct Profile {
    aff_code: String,
    pub(super) created_us: i64,
    pub(super) inviter_id: Option<String>,
    aff_count: i64,
    aff_quota: String,
    pub(super) aff_frozen_quota: String,
    pub(super) aff_history_quota: String,
    pub(super) aff_rebate_rate_percent: Option<String>,
    regeneration_period_us: Option<i64>,
    aff_code_regeneration_count: i64,
}

fn amount(value: &str) -> Result<Amount, Error> {
    Amount::canonical(value).ok_or(Error::Unavailable)
}

pub(super) async fn ensure_profile(
    db: &mut SqliteConnection,
    user: &str,
    now: i64,
) -> Result<Profile, Error> {
    let read =
        || sqlx::query_as::<_, Profile>("SELECT * FROM user_affiliates WHERE user_id=?").bind(user);
    if let Some(row) = read().fetch_optional(&mut *db).await? {
        return Ok(row);
    }
    for _ in 0..12 {
        let result = sqlx::query(
            "INSERT INTO user_affiliates(user_id,aff_code,created_us,updated_us) VALUES(?,?,?,?)",
        )
        .bind(user)
        .bind(code::random_code()?)
        .bind(now)
        .bind(now)
        .execute(&mut *db)
        .await;
        match result {
            Ok(_) => return Ok(read().fetch_one(db).await?),
            Err(sqlx::Error::Database(e)) if e.is_unique_violation() => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Err(Error::Unavailable)
}

pub(super) async fn thaw(db: &mut SqliteConnection, user: &str, now: i64) -> Result<(), Error> {
    let mut total = Amount::default();
    let mut rows=sqlx::query_as::<_,(String,String)>("SELECT amount,reversed_amount FROM user_affiliate_ledger WHERE user_id=? AND frozen_until_us<=?")
        .bind(user).bind(now).fetch(&mut *db);
    while let Some((raw, reversed)) = rows.try_next().await? {
        let net = amount(&raw)?
            .stored_sub(amount(&reversed)?)
            .ok_or(Error::Unavailable)?;
        total
            .add(net.max(Amount::default()))
            .ok_or(Error::Unavailable)?;
    }
    drop(rows);
    sqlx::query("UPDATE user_affiliate_ledger SET frozen_until_us=NULL,updated_us=?2 WHERE user_id=?1 AND frozen_until_us<=?2")
        .bind(user).bind(now).execute(&mut *db).await?;
    if total > Amount::default()
        && let Some((available, frozen)) = sqlx::query_as::<_, (String, String)>(
            "SELECT aff_quota,aff_frozen_quota FROM user_affiliates WHERE user_id=?",
        )
        .bind(user)
        .fetch_optional(&mut *db)
        .await?
    {
        let mut available = amount(&available)?;
        available.add(total).ok_or(Error::Unavailable)?;
        let stored = available.text();
        amount(&stored)?;
        let frozen = amount(&frozen)?
            .stored_sub(total)
            .ok_or(Error::Unavailable)?
            .max(Amount::default());
        sqlx::query("UPDATE user_affiliates SET aff_quota=?,aff_frozen_quota=?,updated_us=? WHERE user_id=?")
            .bind(stored).bind(frozen.text()).bind(now).bind(user).execute(db).await?;
    }
    Ok(())
}

fn masked_email(raw: &str) -> String {
    let email = raw.trim();
    if email.is_empty() {
        return String::new();
    }
    let Some((local, domain)) = email
        .split_once('@')
        .filter(|(l, d)| !l.is_empty() && !d.is_empty())
    else {
        return "***".into();
    };
    let (name, suffix) = domain
        .rfind('.')
        .filter(|&i| i > 0 && i + 1 < domain.len())
        .map_or((domain, ""), |i| domain.split_at(i));
    format!(
        "{}***@{}***{}",
        local.chars().next().unwrap(),
        name.chars().next().unwrap(),
        suffix
    )
}

async fn invitees(db: &mut SqliteConnection, user: &str) -> Result<Vec<Value>, Error> {
    let mut items: Vec<Value> = Vec::new();
    let mut last = None;
    let mut sum = Amount::default();
    let mut rows=sqlx::query_as::<_,(String,String,String,i64,Option<String>)>(
        "WITH recent AS (
             SELECT user_id,coalesce(inviter_bound_us,created_us) AS bound FROM user_affiliates
             WHERE inviter_id=?1 ORDER BY bound DESC,user_id LIMIT 100
         ) SELECT r.user_id,u.email,u.username,r.bound,l.amount FROM recent r JOIN users u ON u.id=r.user_id
         LEFT JOIN user_affiliate_ledger l ON l.source_user_id=r.user_id AND l.user_id IN (?1,r.user_id) AND l.action='accrue'
         ORDER BY r.bound DESC,r.user_id"
    ).bind(user).fetch(db);
    while let Some((id, email, username, bound, raw)) = rows.try_next().await? {
        if last.as_ref() != Some(&id) {
            items.push(json!({"user_id":id,"email":masked_email(&email),"username":username,"created_at":timestamp(bound)?,"total_rebate":0}));
            last = Some(id);
            sum = Amount::default();
        }
        if let Some(raw) = raw {
            sum.add(amount(&raw)?).ok_or(Error::Unavailable)?;
            items.last_mut().expect("invitee was inserted")["total_rebate"] = json!(sum.number());
        }
    }
    Ok(items)
}

pub(super) async fn available_quota(
    db: &mut SqliteConnection,
    user: &str,
    quota: &str,
) -> Result<Amount, Error> {
    let mut available = amount(quota)?;
    let mut reserves=sqlx::query_scalar::<_,String>("SELECT reserved_reversal_amount FROM user_affiliate_ledger WHERE user_id=? AND action='accrue' AND reserved_reversal_amount<>'0.00000000'").bind(user).fetch(&mut *db);
    while let Some(raw) = reserves.try_next().await? {
        available = available
            .stored_sub(amount(&raw)?)
            .ok_or(Error::Unavailable)?;
    }
    drop(reserves);
    Ok(available.max(Amount::default()))
}

pub(super) async fn read(
    db: &mut SqliteConnection,
    user: &str,
    now: DateTime<Tz>,
) -> Result<Value, Error> {
    let now_us = now.timestamp_micros();
    let mut savepoint = db.begin().await?;
    if thaw(&mut savepoint, user, now_us).await.is_ok() {
        savepoint.commit().await?;
    } else {
        savepoint.rollback().await?;
    }
    let row = ensure_profile(db, user, now_us).await?;
    let available = available_quota(db, user, &row.aff_quota).await?;
    let global: Option<String> =
        sqlx::query_scalar("SELECT value FROM affiliate_reward_settings WHERE name=?")
            .bind(Store::AFFILIATE_RATE)
            .fetch_optional(&mut *db)
            .await?;
    let rate = [row.aff_rebate_rate_percent, global]
        .into_iter()
        .flatten()
        .find_map(|s| s.trim().parse::<f64>().ok().filter(|v| v.is_finite()))
        .unwrap_or(20.0)
        .clamp(0.0, 100.0);
    let (_, reset) = code::month(now)?;
    let same_month = row
        .regeneration_period_us
        .and_then(DateTime::from_timestamp_micros)
        .map(|dt| dt.with_timezone(&now.timezone()))
        .is_some_and(|dt| (dt.year(), dt.month()) == (now.year(), now.month()));
    let used = if same_month {
        row.aff_code_regeneration_count.clamp(0, code::LIMIT)
    } else {
        0
    };
    let [_, (points, days)] = reward_config(db).await?;
    let mut detail = json!({"user_id":user,"aff_code":row.aff_code,"can_bind_inviter":row.inviter_id.is_none(),
        "aff_count":row.aff_count,"aff_quota":available.max(Amount::default()).number(),
        "aff_frozen_quota":amount(&row.aff_frozen_quota)?.number(),"aff_history_quota":amount(&row.aff_history_quota)?.number(),
        "effective_rebate_rate_percent":rate,"rebate_recipient":"inviter","code_regeneration_limit":code::LIMIT,
        "code_regeneration_used":used,"code_regeneration_remaining":code::LIMIT-used,"code_regeneration_reset_at":reset,
        "invitees":invitees(db,user).await?,"invitee_binding_reward_points":Amount::from_units(points).ok_or(Error::Unavailable)?.number(),
        "invitee_binding_reward_validity_days":days});
    if let Some(id) = row.inviter_id {
        detail["inviter_id"] = json!(id);
    }
    Ok(detail)
}

pub(super) async fn get(
    State(store): State<Store>,
    Extension(zone): Extension<Tz>,
    headers: HeaderMap,
) -> Result<Response, Error> {
    let mut db = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let user = match code::owner(&store, &mut db, &headers).await {
        Ok(user) => user,
        Err(response) => return Ok(response),
    };
    let now = DateTime::<Utc>::from(std::time::SystemTime::now()).with_timezone(&zone);
    let detail = read(&mut db, &user, now).await?;
    db.commit().await?;
    Ok(Json(json!({"code":0,"message":"success","data":detail})).into_response())
}
