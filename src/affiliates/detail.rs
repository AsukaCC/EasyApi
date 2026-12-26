use super::{code, policy, reward_config, timestamp};
use crate::{Store, auth::Error, wallet::Amount};
use axum::{
    Extension, Json,
    extract::{RawQuery, State},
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
    pub(super) inviter_id: Option<String>,
    pub(super) binding_reward_version: i64,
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
    let mut rows=sqlx::query_as::<_,(String,String)>("SELECT amount,reversed_amount FROM user_affiliate_ledger WHERE user_id=? AND action='accrue' AND frozen_until_us<=?")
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
    sqlx::query("UPDATE user_affiliate_ledger SET frozen_until_us=NULL,updated_us=?2 WHERE user_id=?1 AND action='accrue' AND frozen_until_us<=?2")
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

async fn invitees(
    db: &mut SqliteConnection,
    user: &str,
    limit: i64,
    offset: i64,
) -> Result<Vec<Value>, Error> {
    let mut items: Vec<Value> = Vec::new();
    let mut last = None;
    let mut sum = Amount::default();
    let mut rows=sqlx::query_as::<_,(String,String,String,i64,Option<String>)>(
        "WITH recent AS (
             SELECT user_id,inviter_bound_us,coalesce(inviter_bound_us,created_us) AS bound FROM user_affiliates
             WHERE inviter_id=?1 ORDER BY bound DESC,user_id LIMIT ?2 OFFSET ?3
         ) SELECT r.user_id,u.email,u.username,r.bound,l.amount FROM recent r JOIN users u ON u.id=r.user_id
         LEFT JOIN user_affiliate_ledger l ON l.source_user_id=r.user_id AND (l.user_id=?1 OR (l.user_id=r.user_id AND coalesce(r.inviter_bound_us,0)<=l.created_us)) AND l.action='accrue'
         ORDER BY r.bound DESC,r.user_id"
    ).bind(user).bind(limit).bind(offset).fetch(db);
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

pub(super) async fn read(
    db: &mut SqliteConnection,
    user: &str,
    now: DateTime<Tz>,
    pagination: Option<(i64, i64)>,
) -> Result<Value, Error> {
    let now_us = now.timestamp_micros();
    let mut row = ensure_profile(db, user, now_us).await?;
    // Cover the gap between the cutoff and the next scheduled pass. A failed
    // settlement must neither hide the invitation page nor commit a partial thaw.
    if row.aff_quota != "0.00000000" || row.aff_frozen_quota != "0.00000000" {
        let mut savepoint = db.begin().await?;
        if super::transfer::transfer(&mut savepoint, user, now_us)
            .await
            .is_ok()
        {
            savepoint.commit().await?;
            row = ensure_profile(db, user, now_us).await?;
        } else {
            savepoint.rollback().await?;
        }
    }
    let available = crate::wallet::available_affiliate_quota(db, user, &row.aff_quota, None)
        .await
        .map_err(|_| Error::Unavailable)?;
    let rules = policy::read(db).await?;
    let rate = if rules.configured(db).await? {
        rules.effective_rate(row.aff_rebate_rate_percent.as_deref())
    } else {
        Amount::default()
    };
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
    let points = if row.binding_reward_version > 0 {
        Amount::default()
    } else {
        reward_config(db).await?[1]
    };
    let (page, size, total) = if let Some((requested, size)) = pagination {
        let total =
            sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM user_affiliates WHERE inviter_id=?")
                .bind(user)
                .fetch_one(&mut *db)
                .await?;
        let last = (total - 1).max(0) / size + 1;
        (requested.min(last), size, Some(total))
    } else {
        // Keep the legacy response for binding and clients without pagination.
        (1, 100, None)
    };
    let mut detail = json!({"user_id":user,"aff_code":row.aff_code,"can_bind_inviter":row.inviter_id.is_none(),
        "aff_count":row.aff_count,"aff_quota":available.max(Amount::default()).number(),
        "aff_frozen_quota":amount(&row.aff_frozen_quota)?.number(),"aff_history_quota":amount(&row.aff_history_quota)?.number(),
        "effective_rebate_rate_percent":rate.number(),"rebate_recipient":"inviter","code_regeneration_limit":code::LIMIT,
        "code_regeneration_used":used,"code_regeneration_remaining":code::LIMIT-used,"code_regeneration_reset_at":reset,
        "invitees":invitees(db,user,size,(page-1)*size).await?,"invitee_binding_reward_points":points.number()});
    if let Some(total) = total {
        detail["invitees_pagination"] = json!({"total":total,"page":page,"page_size":size});
    }
    if let Some(id) = row.inviter_id {
        detail["inviter_id"] = json!(id);
    }
    Ok(detail)
}

pub(super) async fn get(
    State(store): State<Store>,
    Extension(zone): Extension<Tz>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Result<Response, Error> {
    let mut db = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let user = match code::owner(&store, &mut db, &headers).await {
        Ok(user) => user,
        Err(response) => return Ok(response),
    };
    let now = DateTime::<Utc>::from(std::time::SystemTime::now()).with_timezone(&zone);
    let params = crate::usage_history::ListParams::parse(query.as_deref().unwrap_or_default());
    let pagination = ["page", "page_size", "limit"]
        .iter()
        .any(|key| params.get(key).is_some())
        .then(|| crate::usage_history::list_pagination(&params, 100));
    let detail = read(&mut db, &user, now, pagination).await?;
    db.commit().await?;
    Ok(Json(json!({"code":0,"message":"success","data":detail})).into_response())
}
