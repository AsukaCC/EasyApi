use super::{ItemError, create::Targeting, repo};
use crate::{Store, auth::Error, usage_history::ListParams};
use axum::{
    Json,
    extract::{Path, RawQuery, State},
    http::HeaderMap,
};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::{Row, SqliteConnection, sqlite::SqliteRow};
use std::collections::HashSet;

pub(super) struct Audience {
    user: String,
    subscriptions: HashSet<String>,
    pub(super) balance: serde_json::Number,
    pub(super) tier: Option<(String, i64)>,
}

impl Audience {
    pub(super) async fn load(
        db: &mut SqliteConnection,
        user: String,
        now: i64,
        zone: chrono_tz::Tz,
    ) -> Result<Self, ItemError> {
        let wallet = sqlx::query_as::<_, crate::wallet::Balances>(
            "SELECT * FROM wallet_balances WHERE user_id=?",
        )
        .bind(&user)
        .fetch_one(&mut *db)
        .await?;
        let balance = wallet
            .summary()
            .and_then(|v| v["available_balance"].as_number().cloned())
            .ok_or(Error::Unavailable)?;
        let subscriptions=sqlx::query_scalar("SELECT group_id FROM user_subscriptions WHERE user_id=? AND deleted_at IS NULL AND status='active' AND expires_at_us>?")
            .bind(&user).bind(now).fetch_all(&mut *db).await?.into_iter().collect();
        let tier = crate::groups::current_tier(
            db,
            &user,
            DateTime::from_timestamp_micros(now)
                .ok_or(Error::Unavailable)?
                .with_timezone(&zone),
        )
        .await;
        Ok(Self {
            user,
            subscriptions,
            balance,
            tier,
        })
    }

    pub(super) fn visible(&self, row: &SqliteRow) -> Result<bool, ItemError> {
        if row.try_get::<String, _>("notify_mode")? == "silent" {
            return Ok(true);
        }
        let raw: Option<String> = row.try_get("targeting")?;
        let target: Targeting =
            serde_json::from_str(raw.as_deref().unwrap_or("{}")).map_err(|_| Error::Unavailable)?;
        Ok(target.matches(
            &self.user,
            self.balance.as_f64().ok_or(Error::Unavailable)?,
            &self.subscriptions,
            self.tier.as_ref().map(|t| t.0.as_str()),
        ))
    }
}

pub(super) const ACTIVE: &str = "status='active' AND (notify_mode='silent' OR ((starts_at_us IS NULL OR starts_at_us<=?1) AND (ends_at_us IS NULL OR ends_at_us>?1)))";

pub(super) async fn list(
    State(store): State<Store>,
    headers: HeaderMap,
    RawQuery(raw): RawQuery,
    zone: chrono_tz::Tz,
) -> Result<Json<Value>, ItemError> {
    let params = ListParams::parse(raw.as_deref().unwrap_or(""));
    let unread = matches!(
        params
            .raw("unread_only")
            .trim()
            .to_ascii_lowercase()
            .as_str(),
        "1" | "true" | "yes" | "y" | "on"
    );
    let items = visible_items(&store, &headers, unread, zone).await?;
    Ok(Json(json!({"code":0,"message":"success","data":items})))
}

async fn visible_items(
    store: &Store,
    headers: &HeaderMap,
    unread: bool,
    zone: chrono_tz::Tz,
) -> Result<Vec<Value>, ItemError> {
    let mut tx = store.0.begin().await?;
    let owner = store.panel_owner_on(&mut tx, headers).await?;
    let now = DateTime::<Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    let query=format!("WITH active AS (SELECT * FROM announcements WHERE {ACTIVE} ORDER BY id DESC LIMIT 200)
        SELECT a.*, r.read_at_us FROM active a LEFT JOIN announcement_reads r ON r.announcement_id=a.id AND r.user_id=?2
        WHERE ?3=0 OR r.read_at_us IS NULL ORDER BY r.read_at_us IS NOT NULL,a.id DESC");
    let rows = sqlx::query(&query)
        .bind(now)
        .bind(&owner)
        .bind(unread)
        .fetch_all(&mut *tx)
        .await?;
    let mut items = Vec::with_capacity(rows.len());
    if !rows.is_empty() {
        let audience = Audience::load(&mut tx, owner, now, zone).await?;
        for row in rows {
            if audience.visible(&row)? {
                let mut item = json!(repo::announcement(&row)?);
                if let Some(us) = row.try_get::<Option<i64>, _>("read_at_us")? {
                    item["read_at"] = json!(repo::timestamp(us)?);
                }
                items.push(item);
            }
        }
    }
    tx.commit().await?;
    Ok(items)
}

pub(super) async fn mark(
    State(store): State<Store>,
    headers: HeaderMap,
    Path(raw): Path<String>,
    zone: chrono_tz::Tz,
) -> Result<Json<Value>, ItemError> {
    record_read(&store, &headers, &raw, zone).await?;
    Ok(Json(
        json!({"code":0,"message":"success","data":{"message":"ok"}}),
    ))
}

async fn record_read(
    store: &Store,
    headers: &HeaderMap,
    raw: &str,
    zone: chrono_tz::Tz,
) -> Result<(), ItemError> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let owner = store.panel_owner_on(&mut tx, headers).await?;
    let id = super::announcement_id(raw)?;
    let now = DateTime::<Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    let query = format!("SELECT notify_mode,targeting FROM announcements WHERE {ACTIVE} AND id=?2");
    let row = sqlx::query(&query)
        .bind(now)
        .bind(&id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(ItemError::Missing)?;
    let audience = Audience::load(&mut tx, owner, now, zone).await?;
    if !audience.visible(&row)? {
        return Err(ItemError::Missing);
    }
    sqlx::query("INSERT INTO announcement_reads(user_id,announcement_id,read_at_us) VALUES(?,?,?) ON CONFLICT(user_id,announcement_id) DO NOTHING")
        .bind(audience.user).bind(id).bind(now).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}
