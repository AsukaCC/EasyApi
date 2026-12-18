use super::{policy, progress::timestamp};
use crate::{
    Store,
    auth::{Error, scoped::AdminReader},
    usage_history::{ListParams, list_pagination, midnight},
    user_directory::ilike_pattern,
    wallet::Amount,
};
use axum::{
    Extension, Json,
    extract::{Path, RawQuery, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use chrono::{DateTime, NaiveDate, Utc};
use chrono_tz::Tz;
use serde_json::{Value, json};
use sqlx::SqliteConnection;

mod invites;
mod overview;
mod rebates;
pub(super) use invites::invites;
use overview::user_overview;
pub(super) use rebates::rebates;

fn amount(raw: &str) -> Result<Amount, Error> {
    Amount::from_decimal_text(raw).ok_or(Error::Unavailable)
}

fn date_bound(raw: &str, zone: Tz, end: bool) -> Option<i64> {
    let raw = raw.trim();
    if let Ok(date) = DateTime::parse_from_rfc3339(raw) {
        let us = date.timestamp_micros();
        return Some(us + i64::from(!end && !date.timestamp_subsec_nanos().is_multiple_of(1000)));
    }
    let date = NaiveDate::parse_from_str(raw, "%Y-%m-%d").ok()?;
    if raw.len() != 10 {
        return None;
    }
    if end {
        midnight(date.succ_opt()?, zone).checked_sub(1)
    } else {
        Some(midnight(date, zone))
    }
}

struct Filter {
    pattern: Option<String>,
    start: Option<i64>,
    end: Option<i64>,
    page: i64,
    size: i64,
}

impl Filter {
    fn new(p: &ListParams<'_>, zone: Tz) -> Self {
        let zone = p.raw("timezone").parse().unwrap_or(zone);
        let (page, size) = list_pagination(p, 1000);
        let search = p.raw("search").trim();
        Self {
            pattern: (!search.is_empty()).then(|| ilike_pattern(search)),
            start: date_bound(p.raw("start_at"), zone, false),
            end: date_bound(p.raw("end_at"), zone, true),
            page,
            size: size.min(100),
        }
    }
    fn response(&self, total: i64, items: Vec<Value>) -> Json<Value> {
        let pages = (total / self.size + i64::from(total % self.size != 0)).max(1);
        Json(
            json!({"code":0,"message":"success","data":{"items":items,"total":total,
            "page":self.page,"page_size":self.size,"pages":pages}}),
        )
    }
}

#[derive(sqlx::FromRow)]
struct Transfer {
    id: String,
    user_id: String,
    email: String,
    username: String,
    amount: String,
    balance_after: Option<String>,
    aff_quota_after: Option<String>,
    aff_frozen_quota_after: Option<String>,
    aff_history_quota_after: Option<String>,
    created_us: i64,
}

impl Transfer {
    fn item(self) -> Result<Value, Error> {
        let snapshots = [
            ("balance_after", self.balance_after),
            ("available_quota_after", self.aff_quota_after),
            ("frozen_quota_after", self.aff_frozen_quota_after),
            ("history_quota_after", self.aff_history_quota_after),
        ];
        let mut item = json!({"ledger_id":self.id,"user_id":self.user_id,"user_email":self.email,
            "username":self.username,"amount":amount(&self.amount)?.number(),"created_at":timestamp(self.created_us)?,
            "snapshot_available":snapshots.iter().all(|(_, raw)|raw.is_some())});
        for (key, raw) in snapshots {
            if let Some(raw) = raw {
                item[key] = json!(amount(&raw)?.number());
            }
        }
        Ok(item)
    }
}

async fn transfer_page(
    db: &mut SqliteConnection,
    f: &Filter,
    params: &ListParams<'_>,
) -> Result<Json<Value>, Error> {
    const FROM: &str = " FROM user_affiliate_ledger l JOIN users u ON u.id=l.user_id
        WHERE l.action='transfer' AND (?1 IS NULL OR l.created_us>=?1) AND (?2 IS NULL OR l.created_us<=?2)
        AND (?3 IS NULL OR u.email REGEXP ?3 OR u.username REGEXP ?3 OR u.id REGEXP ?3)";
    let column = match params.raw("sort_by").trim() {
        "user" => "u.email",
        "amount" => "l.amount COLLATE promo_amount",
        "balance_after" => "l.balance_after COLLATE promo_amount",
        "available_quota_after" => "l.aff_quota_after COLLATE promo_amount",
        "frozen_quota_after" => "l.aff_frozen_quota_after COLLATE promo_amount",
        "history_quota_after" => "l.aff_history_quota_after COLLATE promo_amount",
        _ => "l.created_us",
    };
    let direction = if params.raw("sort_order") == "asc" {
        "ASC"
    } else {
        "DESC"
    };
    let total = sqlx::query_scalar(&format!("SELECT count(*){FROM}"))
        .bind(f.start)
        .bind(f.end)
        .bind(&f.pattern)
        .fetch_one(&mut *db)
        .await?;
    let sql = format!(
        "SELECT l.*,u.email,u.username{FROM} ORDER BY {column} {direction} NULLS LAST,l.id LIMIT ?4 OFFSET ?5"
    );
    let rows = sqlx::query_as::<_, Transfer>(&sql)
        .bind(f.start)
        .bind(f.end)
        .bind(&f.pattern)
        .bind(f.size)
        .bind((f.page - 1) * f.size)
        .fetch_all(db)
        .await?;
    Ok(f.response(
        total,
        rows.into_iter()
            .map(Transfer::item)
            .collect::<Result<_, _>>()?,
    ))
}

pub(super) async fn transfers(
    State(store): State<Store>,
    _: AdminReader,
    Extension(zone): Extension<Tz>,
    RawQuery(raw): RawQuery,
) -> Result<Json<Value>, Error> {
    let p = ListParams::parse(raw.as_deref().unwrap_or(""));
    let mut tx = store.0.begin().await?;
    let result = transfer_page(&mut tx, &Filter::new(&p, zone), &p).await?;
    tx.commit().await?;
    Ok(result)
}

pub(super) async fn overview(
    State(store): State<Store>,
    _: AdminReader,
    Path(id): Path<String>,
) -> Result<Response, Error> {
    let Ok(id) = uuid::Uuid::parse_str(id.trim()) else {
        return Ok((
            StatusCode::BAD_REQUEST,
            Json(json!({"code":400,"message":"Invalid user_id"})),
        )
            .into_response());
    };
    let mut tx = store.0.begin().await?;
    let now = DateTime::<Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    let result = user_overview(&mut tx, &id.to_string(), now).await?;
    tx.commit().await?;
    Ok(match result {
        Some(v) => Json(json!({"code":0,"message":"success","data":v})).into_response(),
        None => (
            StatusCode::NOT_FOUND,
            Json(json!({"code":404,"reason":"USER_NOT_FOUND","message":"user not found"})),
        )
            .into_response(),
    })
}
