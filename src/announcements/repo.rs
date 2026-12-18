use super::{AdminCredential, ScopedPermission, UserAnnouncement};
use crate::auth::Error;
use crate::usage_history::{ListParams, list_pagination};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::{Row, SqlitePool, sqlite::SqliteRow};

pub(super) fn timestamp(us: i64) -> Result<String, Error> {
    let time = DateTime::<Utc>::from_timestamp_micros(us).ok_or(Error::Unavailable)?;
    let fraction = format!("{:06}", time.timestamp_subsec_micros());
    let digits = fraction.trim_end_matches('0');
    let base = time.format("%Y-%m-%dT%H:%M:%S");
    Ok(if digits.is_empty() {
        format!("{base}Z")
    } else {
        format!("{base}.{digits}Z")
    })
}

pub(super) async fn public_banners(
    pool: &SqlitePool,
    now: i64,
) -> Result<Vec<UserAnnouncement>, Error> {
    // The upstream candidate limit includes silent, popup and targeted announcements.
    let active = super::inbox::ACTIVE;
    let rows = sqlx::query(&format!(
        "WITH active AS (
        SELECT * FROM announcements WHERE {active}
        ORDER BY id DESC LIMIT 200)
        SELECT id,title,content,notify_mode,starts_at_us,ends_at_us,created_at_us,updated_at_us
        FROM active WHERE notify_mode='banner' AND (json_type(targeting,'$.any_of') IS NULL
            OR json_type(targeting,'$.any_of')='null' OR
            (json_type(targeting,'$.any_of')='array' AND json_array_length(targeting,'$.any_of')=0))
        ORDER BY id DESC"
    ))
    .bind(now)
    .fetch_all(pool)
    .await?;
    rows.iter().map(announcement).collect()
}

pub(super) fn announcement(row: &SqliteRow) -> Result<UserAnnouncement, Error> {
    Ok(UserAnnouncement {
        id: row.try_get("id")?,
        title: row.try_get("title")?,
        content: row.try_get("content")?,
        notify_mode: row.try_get("notify_mode")?,
        starts_at: row
            .try_get::<Option<i64>, _>("starts_at_us")?
            .map(timestamp)
            .transpose()?,
        ends_at: row
            .try_get::<Option<i64>, _>("ends_at_us")?
            .map(timestamp)
            .transpose()?,
        created_at: timestamp(row.try_get("created_at_us")?)?,
        updated_at: timestamp(row.try_get("updated_at_us")?)?,
    })
}

pub(super) async fn admin_page(
    pool: &SqlitePool,
    actor: &AdminCredential,
    params: &ListParams<'_>,
) -> Result<Value, Error> {
    let mut tx = pool.begin().await?;
    actor
        .actor_on(&mut tx, ScopedPermission::AnnouncementRead)
        .await?;
    let (page, size) = list_pagination(params, 1000);
    let ascending = params.raw("sort_order").trim().eq_ignore_ascii_case("asc");
    let (column, ascending) = match params.raw("sort_by").trim().to_ascii_lowercase().as_str() {
        "title" => ("title", ascending),
        "status" => ("status", ascending),
        "notify_mode" => ("notify_mode", ascending),
        "starts_at" => ("starts_at_us", ascending),
        "ends_at" => ("ends_at_us", ascending),
        "id" => ("id", ascending),
        "" | "created_at" => ("created_at_us", ascending),
        _ => ("created_at_us", false),
    };
    let (direction, nulls) = if ascending {
        ("ASC", "LAST")
    } else {
        ("DESC", "FIRST")
    };
    let status = params.raw("status").trim();
    let term = params.raw("search").trim();
    // Postgres rejects a UTF-8 parameter cut midway through a character.
    let term = term.get(..term.len().min(200)).ok_or(Error::Unavailable)?;
    let pattern = (!term.is_empty()).then(|| format!("(?i){}", regex::escape(term)));
    let filters = " FROM announcements WHERE (?1='' OR status=?1)
        AND (?2 IS NULL OR title REGEXP ?2 OR content REGEXP ?2)";
    let total: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*){filters}"))
        .bind(status)
        .bind(&pattern)
        .fetch_one(&mut *tx)
        .await?;
    let rows = sqlx::query(&format!("SELECT *{filters} ORDER BY {column} {direction} NULLS {nulls}, id {direction} LIMIT ?3 OFFSET ?4"))
        .bind(status).bind(&pattern).bind(size).bind((page-1)*size).fetch_all(&mut *tx).await?;
    tx.commit().await?;
    let items = rows.iter().map(admin_item).collect::<Result<Vec<_>, _>>()?;
    Ok(
        json!({"items":items,"total":total,"page":page,"page_size":size,"pages":1.max((total+size-1)/size)}),
    )
}

fn admin_item(row: &SqliteRow) -> Result<Value, Error> {
    let mut item = json!(announcement(row)?);
    item["status"] = json!(row.try_get::<String, _>("status")?);
    let raw = row.try_get::<Option<String>, _>("targeting")?;
    let targeting: Value =
        serde_json::from_str(raw.as_deref().unwrap_or("{}")).map_err(|_| Error::Unavailable)?;
    item["targeting"] = match targeting.get("any_of").and_then(Value::as_array) {
        Some(groups) if !groups.is_empty() => json!({"any_of":groups}),
        _ => json!({}),
    };
    for key in ["created_by", "updated_by"] {
        if let Some(id) = row.try_get::<Option<String>, _>(key)? {
            item[key] = json!(id);
        }
    }
    Ok(item)
}

pub(super) async fn detail(
    pool: &SqlitePool,
    actor: &AdminCredential,
    raw: &str,
) -> Result<Option<Value>, super::ItemError> {
    let mut tx = pool.begin().await?;
    actor
        .actor_on(&mut tx, ScopedPermission::AnnouncementRead)
        .await?;
    let id = super::announcement_id(raw)?;
    let row = sqlx::query("SELECT * FROM announcements WHERE id=?")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(row.as_ref().map(admin_item).transpose()?)
}

pub(super) async fn delete(
    store: &crate::Store,
    credential: &AdminCredential,
    id: &str,
) -> Result<(), super::ItemError> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    authorize(&mut tx, credential, ScopedPermission::AnnouncementDelete).await?;
    sqlx::query("DELETE FROM announcements WHERE id=?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

async fn authorize(
    tx: &mut sqlx::SqliteConnection,
    credential: &AdminCredential,
    permission: ScopedPermission,
) -> Result<String, super::ItemError> {
    let actor = credential.actor_on(tx, permission).await?;
    if !crate::admin_compliance::accepted_on(tx, &actor).await? {
        return Err(super::ItemError::Locked);
    }
    Ok(actor)
}

pub(super) async fn create(
    store: &crate::Store,
    credential: &AdminCredential,
    item: &super::create::Announcement,
) -> Result<Value, super::ItemError> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let actor = authorize(&mut tx, credential, ScopedPermission::AnnouncementWrite).await?;
    let now = DateTime::<Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    let row = sqlx::query("INSERT INTO announcements(id,title,content,status,notify_mode,targeting,starts_at_us,ends_at_us,created_by,updated_by,created_at_us,updated_at_us)
        VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?9,?10,?10) RETURNING *")
        .bind(uuid::Uuid::now_v7().to_string()).bind(&item.title).bind(&item.content)
        .bind(&item.status).bind(&item.mode).bind(item.targeting.to_string()).bind(item.starts).bind(item.ends).bind(actor).bind(now)
        .fetch_one(&mut *tx).await?;
    let saved = admin_item(&row)?;
    tx.commit().await?;
    Ok(saved)
}

pub(super) async fn update(
    store: &crate::Store,
    credential: &AdminCredential,
    id: &str,
    patch: super::create::Request,
) -> Result<Value, super::ItemError> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let actor = authorize(&mut tx, credential, ScopedPermission::AnnouncementWrite).await?;
    let row = sqlx::query("SELECT * FROM announcements WHERE id=?")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(super::ItemError::Missing)?;
    let raw: Option<String> = row.try_get("targeting")?;
    let item = patch.apply(super::create::Announcement {
        title: row.try_get("title")?,
        content: row.try_get("content")?,
        status: row.try_get("status")?,
        mode: row.try_get("notify_mode")?,
        starts: row.try_get("starts_at_us")?,
        ends: row.try_get("ends_at_us")?,
        targeting: serde_json::from_str(raw.as_deref().unwrap_or("{}"))
            .map_err(|_| Error::Unavailable)?,
    })?;
    let now = DateTime::<Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    let updated=sqlx::query("UPDATE announcements SET title=?,content=?,status=?,notify_mode=?,starts_at_us=?,ends_at_us=?,targeting=?,updated_by=?,updated_at_us=? WHERE id=? RETURNING *")
        .bind(item.title).bind(item.content).bind(item.status).bind(item.mode).bind(item.starts).bind(item.ends)
        .bind(item.targeting.to_string()).bind(actor).bind(now).bind(id).fetch_one(&mut *tx).await?;
    let saved = admin_item(&updated)?;
    tx.commit().await?;
    Ok(saved)
}
