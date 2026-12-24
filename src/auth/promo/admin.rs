use crate::{
    Store,
    auth::{Error as AuthError, scoped::AdminReader},
    usage_history::{ListParams, list_pagination},
    wallet::Amount,
};
use axum::{
    Json, Router,
    extract::{Path, RawQuery, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{DateTime, SecondsFormat};
use serde_json::{Value, json};
use sqlx::SqliteConnection;
mod usages;
mod write;

pub(crate) fn router(store: Store) -> Router {
    Router::new()
        .route("/api/v1/admin/promo-codes/{id}/usages", get(usages::list))
        .route("/api/v1/admin/promo-codes", get(list).post(write::create))
        .route(
            "/api/v1/admin/promo-codes/{id}",
            get(detail).put(write::update).delete(write::remove),
        )
        .with_state(store)
}

enum Error {
    Compliance,
    Auth(AuthError),
    InvalidRequest,
    Persist,
    InvalidId,
    Missing,
    Store,
}
impl From<sqlx::Error> for Error {
    fn from(_: sqlx::Error) -> Self {
        Self::Store
    }
}
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        match self {
            Self::Compliance=>crate::admin_compliance::locked(),
            Self::Auth(error)=>error.into_response(),
            Self::InvalidRequest=>(StatusCode::BAD_REQUEST,Json(json!({"code":400,"message":"Invalid request"}))).into_response(),
            Self::Persist=>(StatusCode::INTERNAL_SERVER_ERROR,Json(json!({"code":500,"message":"Internal server error"}))).into_response(),
            Self::InvalidId=>(StatusCode::BAD_REQUEST,Json(json!({"code":400,"message":"Invalid promo code ID"}))).into_response(),
            Self::Missing=>(StatusCode::NOT_FOUND,Json(json!({"code":404,"message":"promo code not found","reason":"PROMO_CODE_NOT_FOUND"}))).into_response(),
            Self::Store=>AuthError::Unavailable.into_response(),
        }
    }
}

#[derive(sqlx::FromRow)]
struct Row {
    id: String,
    code: String,
    bonus_amount: String,
    bonus_validity_days: i64,
    max_uses: i64,
    used_count: i64,
    status: String,
    expires_us: Option<i64>,
    notes: Option<String>,
    created_us: i64,
    updated_us: i64,
}
fn timestamp(us: i64) -> Result<String, Error> {
    let stamp = DateTime::from_timestamp_micros(us)
        .ok_or(Error::Store)?
        .to_rfc3339_opts(SecondsFormat::AutoSi, true);
    if let Some((seconds, fraction)) = stamp.trim_end_matches('Z').split_once('.') {
        return Ok(format!("{seconds}.{}Z", fraction.trim_end_matches('0')));
    }
    Ok(stamp)
}
impl Row {
    fn response(self) -> Result<Value, Error> {
        Ok(
            json!({"id":self.id,"code":self.code,"bonus_amount":Amount::from_decimal_text(&self.bonus_amount).ok_or(Error::Store)?.number(),
            "bonus_validity_days":self.bonus_validity_days,"max_uses":self.max_uses,"used_count":self.used_count,"status":self.status,
            "expires_at":self.expires_us.map(timestamp).transpose()?,"notes":self.notes.unwrap_or_default(),
            "created_at":timestamp(self.created_us)?,"updated_at":timestamp(self.updated_us)?}),
        )
    }
}

async fn find(db: &mut SqliteConnection, id: &str) -> Result<Row, Error> {
    sqlx::query_as("SELECT * FROM promo_codes WHERE id=?")
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or(Error::Missing)
}
async fn detail(
    _: AdminReader,
    State(store): State<Store>,
    Path(id): Path<String>,
) -> Result<Json<Value>, Error> {
    let id = uuid::Uuid::parse_str(id.trim())
        .map_err(|_| Error::InvalidId)?
        .to_string();
    Ok(super::success(
        find(&mut *store.0.acquire().await?, &id)
            .await?
            .response()?,
    ))
}

struct Filter<'a> {
    status: &'a str,
    search: &'a str,
    field: &'static str,
    ascending: bool,
    page: i64,
    size: i64,
}
impl<'a> Filter<'a> {
    fn parse(params: &'a ListParams<'_>) -> Self {
        let search = params.raw("search").trim();
        let search = &search[..search.floor_char_boundary(search.len().min(100))];
        let field = match params
            .get("sort_by")
            .unwrap_or("created_at")
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "created_at" => "created_us",
            "code" => "code",
            "status" => "status",
            "expires_at" => "expires_us",
            "bonus_amount" => "bonus_amount COLLATE promo_amount",
            _ => "id",
        };
        let (page, size) = list_pagination(params, 1000);
        Self {
            status: params.raw("status"),
            search,
            field,
            ascending: params.raw("sort_order").trim().eq_ignore_ascii_case("asc"),
            page,
            size,
        }
    }
    async fn query(&self, db: &mut SqliteConnection) -> Result<Value, Error> {
        // Use literal substrings, including % and _. The recursive positions handle Unicode codes
        // with the same case-insensitive collation as registration preview.
        const FILTER:&str=" FROM promo_codes WHERE (?1='' OR status=?1) AND (?2='' OR instr(lower(code),lower(?2))>0 OR
            (length(code)<>length(CAST(code AS BLOB)) AND EXISTS (
            WITH RECURSIVE starts(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM starts WHERE i<length(code))
            SELECT 1 FROM starts WHERE substr(code,i,length(?2))=?2 COLLATE promo_fold)))";
        let total: i64 = sqlx::query_scalar(&format!("SELECT count(*){FILTER}"))
            .bind(self.status)
            .bind(self.search)
            .fetch_one(&mut *db)
            .await?;
        let direction = if self.ascending { "ASC" } else { "DESC" };
        let nulls = if self.ascending {
            "NULLS LAST"
        } else {
            "NULLS FIRST"
        };
        let query = format!(
            "SELECT *{FILTER} ORDER BY {} {direction} {nulls}, id {direction} LIMIT ?3 OFFSET ?4",
            self.field
        );
        let rows: Vec<Row> = sqlx::query_as(&query)
            .bind(self.status)
            .bind(self.search)
            .bind(self.size)
            .bind((self.page - 1) * self.size)
            .fetch_all(db)
            .await?;
        let items = rows
            .into_iter()
            .map(Row::response)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(
            json!({"items":items,"page":self.page,"page_size":self.size,"total":total,"pages":1+(total-1).max(0)/self.size}),
        )
    }
}
async fn list(
    _: AdminReader,
    State(store): State<Store>,
    RawQuery(raw): RawQuery,
) -> Result<Json<Value>, Error> {
    let params = ListParams::parse(raw.as_deref().unwrap_or(""));
    let mut tx = store.0.begin().await?;
    let page = Filter::parse(&params).query(&mut tx).await?;
    tx.commit().await?;
    Ok(super::success(page))
}

pub(crate) fn compare_amount(a: &str, b: &str) -> std::cmp::Ordering {
    Amount::from_decimal_text(a).cmp(&Amount::from_decimal_text(b))
}
