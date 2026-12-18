use super::{Error, Result, success, user_id};
use crate::auth::scoped::{AdminCredential, ScopedPermission};
use crate::{Store, usage_history::midnight};
use axum::{
    extract::{Path, State},
    http::HeaderMap,
    response::Response,
};
use chrono::{DateTime, Datelike, Days, Duration, SecondsFormat, Utc};
use chrono_tz::Tz;
use serde_json::{Number, Value, json};
use sqlx::SqliteConnection;
pub(super) mod write;

struct Window(Option<String>, String, Option<i64>);

#[derive(sqlx::FromRow)]
struct Quota {
    platform: String,
    daily_limit_usd: Option<String>,
    weekly_limit_usd: Option<String>,
    monthly_limit_usd: Option<String>,
    daily_usage_usd: String,
    weekly_usage_usd: String,
    monthly_usage_usd: String,
    daily_window_start: Option<i64>,
    weekly_window_start: Option<i64>,
    monthly_window_start: Option<i64>,
}

fn timestamp(us: i64) -> Result<DateTime<Utc>> {
    DateTime::from_timestamp_micros(us).ok_or(Error::Data)
}

impl Window {
    fn render(
        self,
        out: &mut Value,
        name: &str,
        bounds: Option<(i64, i64)>,
        now: DateTime<Utc>,
        zone: Tz,
        admin: bool,
    ) -> Result<()> {
        let Self(limit, usage, start) = self;
        let start = start.map(timestamp).transpose()?;
        let mut resets = None;
        let mut expired = false;
        if let Some(t) = start {
            match bounds {
                Some((begin, end)) => {
                    expired = t.timestamp_micros() < begin;
                    resets = Some(
                        timestamp(end)?
                            .with_timezone(&zone)
                            .to_rfc3339_opts(SecondsFormat::Secs, true),
                    );
                }
                None => {
                    let end = t
                        .checked_add_signed(Duration::days(30))
                        .ok_or(Error::Data)?;
                    expired = now >= end;
                    resets = Some(end.to_rfc3339_opts(SecondsFormat::Secs, true));
                }
            }
        }
        let usage = if expired {
            Number::from(0)
        } else {
            usage.parse().map_err(|_| Error::Data)?
        };
        let limit = limit
            .map(|s| s.parse::<Number>())
            .transpose()
            .map_err(|_| Error::Data)?;
        for unit in ["points", "usd"] {
            out[format!("{name}_usage_{unit}")] = json!(usage);
            out[format!("{name}_limit_{unit}")] = json!(limit);
        }
        out[format!("{name}_window_resets_at")] = json!(resets.filter(|_| !expired));
        if admin {
            out[format!("{name}_window_start")] =
                json!(start.map(|t| t.to_rfc3339_opts(SecondsFormat::Secs, true)));
        }
        Ok(())
    }
}

async fn check_source(db: &mut SqliteConnection) -> Result<()> {
    let available: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM installation i
        LEFT JOIN legacy_usage_manifest h USING(singleton)
        LEFT JOIN legacy_platform_quota_manifest q USING(singleton)
        WHERE (i.native_dispatch=1 AND h.source_id IS NULL AND q.source_id IS NULL)
           OR (i.native_dispatch=0 AND h.source_id=q.source_id))",
    )
    .fetch_one(&mut *db)
    .await?;
    if !available {
        return Err(Error::Data);
    }
    Ok(())
}

async fn read(db: &mut SqliteConnection, id: &str, zone: Tz, admin: bool) -> Result<Value> {
    check_source(db).await?;
    let records = sqlx::query_as::<_, Quota>(
        "SELECT platform,
        daily_limit_usd, weekly_limit_usd, monthly_limit_usd,
        daily_usage_usd, weekly_usage_usd, monthly_usage_usd,
        daily_window_start, weekly_window_start, monthly_window_start
        FROM user_platform_quotas WHERE user_id=? AND deleted_at IS NULL ORDER BY id",
    )
    .bind(id)
    .fetch_all(db)
    .await?;
    let now = DateTime::<Utc>::from(std::time::SystemTime::now());
    let today = now.with_timezone(&zone).date_naive();
    let monday = today - Days::new(today.weekday().num_days_from_monday().into());
    let bounds = |date, days| Some((midnight(date, zone), midnight(date + Days::new(days), zone)));
    let mut rows = Vec::with_capacity(records.len());
    for r in records {
        let mut row = json!({"platform":r.platform});
        Window(r.daily_limit_usd, r.daily_usage_usd, r.daily_window_start).render(
            &mut row,
            "daily",
            bounds(today, 1),
            now,
            zone,
            admin,
        )?;
        Window(
            r.weekly_limit_usd,
            r.weekly_usage_usd,
            r.weekly_window_start,
        )
        .render(&mut row, "weekly", bounds(monday, 7), now, zone, admin)?;
        Window(
            r.monthly_limit_usd,
            r.monthly_usage_usd,
            r.monthly_window_start,
        )
        .render(&mut row, "monthly", None, now, zone, admin)?;
        rows.push(row);
    }
    Ok(json!({"platform_quotas":rows}))
}

pub(super) async fn member(
    State(store): State<Store>,
    headers: HeaderMap,
    zone: Tz,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    let id = store.panel_owner_on(&mut tx, &headers).await?;
    let value = read(&mut tx, &id, zone, false).await?;
    tx.commit().await?;
    Ok(success(value))
}

pub(super) async fn admin(
    State(store): State<Store>,
    Path(raw): Path<String>,
    credential: AdminCredential,
    zone: Tz,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    credential
        .actor_on(&mut tx, ScopedPermission::UserQuotasRead)
        .await?;
    let id = user_id(&raw).map_err(|_| Error::Protected("", "invalid user id"))?;
    check_user(&mut tx, &id).await?;
    let value = read(&mut tx, &id, zone, true).await?;
    tx.commit().await?;
    Ok(success(value))
}

async fn check_user(db: &mut SqliteConnection, id: &str) -> Result<()> {
    if !sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM users WHERE id=? AND deleted_at IS NULL)",
    )
    .bind(id)
    .fetch_one(db)
    .await?
    {
        return Err(Error::NotFound);
    }
    Ok(())
}
