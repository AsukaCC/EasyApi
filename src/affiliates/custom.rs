use super::{code, detail};
use crate::{
    Store,
    auth::{
        self,
        scoped::{AdminCredential, AdminReader, ScopedPermission},
    },
    decimal::Decimal,
    proxies::success,
    usage_history::{ListParams, list_pagination},
    user_directory::ilike_pattern,
};
use axum::{
    Json,
    body::Bytes,
    extract::{Path, RawQuery, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Number, Value, json};
use sqlx::{Sqlite, SqliteConnection, Transaction};

mod write;
pub(super) use write::{batch, reset, update, update_inviter};

pub(super) enum Fault {
    Auth(auth::Error),
    Compliance,
    Http(StatusCode, &'static str, &'static str),
}
impl From<sqlx::Error> for Fault {
    fn from(e: sqlx::Error) -> Self {
        Self::from(auth::Error::from(e))
    }
}
impl From<auth::Error> for Fault {
    fn from(e: auth::Error) -> Self {
        match e {
            auth::Error::Unavailable => {
                Self::Http(StatusCode::INTERNAL_SERVER_ERROR, "", "internal error")
            }
            other => Self::Auth(other),
        }
    }
}
impl IntoResponse for Fault {
    fn into_response(self) -> Response {
        match self {
            Self::Auth(e) => e.into_response(),
            Self::Compliance => crate::admin_compliance::locked(),
            Self::Http(status, reason, msg) => {
                let mut data = json!({"code":status.as_u16(),"message":msg});
                if !reason.is_empty() {
                    data["reason"] = reason.into();
                }
                (status, Json(data)).into_response()
            }
        }
    }
}
type Result<T> = std::result::Result<T, Fault>;
fn bad(msg: &'static str) -> Fault {
    Fault::Http(StatusCode::BAD_REQUEST, "", msg)
}

async fn custom_page(db: &mut SqliteConnection, p: &ListParams<'_>) -> Result<Value> {
    let (page, size) = list_pagination(p, 1000);
    // The legacy repository limits its fetch size independently of the response envelope.
    let fetch_size = if size > 200 { 20 } else { size };
    let pattern = ilike_pattern(p.raw("search").trim());
    const FROM: &str = " FROM user_affiliates a JOIN users u ON u.id=a.user_id
        WHERE (a.aff_code_custom OR a.aff_rebate_rate_percent IS NOT NULL)
        AND (u.email REGEXP ?1 OR u.username REGEXP ?1)";
    let total: i64 = sqlx::query_scalar(&format!("SELECT count(*){FROM}"))
        .bind(&pattern)
        .fetch_one(&mut *db)
        .await?;
    let sql=format!("SELECT u.id,u.email,u.username,a.aff_code,a.aff_code_custom,a.aff_rebate_rate_percent,a.aff_count{FROM}
        ORDER BY a.updated_us DESC,a.user_id LIMIT ?2 OFFSET ?3");
    let rows =
        sqlx::query_as::<_, (String, String, String, String, bool, Option<String>, i64)>(&sql)
            .bind(pattern)
            .bind(fetch_size)
            .bind((page - 1) * fetch_size)
            .fetch_all(db)
            .await?;
    let mut items = Vec::with_capacity(rows.len());
    for (id, email, username, code, custom, rate, count) in rows {
        let mut item = json!({"user_id":id,"email":email,"username":username,"aff_code":code,"aff_code_custom":custom,"aff_count":count});
        if let Some(rate) = rate {
            item["aff_rebate_rate_percent"] =
                Value::Number(rate.parse().map_err(|_| auth::Error::Unavailable)?);
        }
        items.push(item);
    }
    Ok(
        json!({"items":items,"page":page,"page_size":size,"total":total,
        "pages":(total/size+i64::from(total%size!=0)).max(1)}),
    )
}
pub(super) async fn list(
    State(store): State<Store>,
    _: AdminReader,
    RawQuery(raw): RawQuery,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    let data = custom_page(&mut tx, &ListParams::parse(raw.as_deref().unwrap_or(""))).await?;
    tx.commit().await?;
    Ok(success(data))
}

async fn lookup_users(store: &Store, db: &mut SqliteConnection, q: &str) -> Result<Vec<Value>> {
    if q.is_empty() {
        return Ok(vec![]);
    }
    let owners = crate::personal_keys::owner_matches(db, &store.1, q, false)
        .await
        .map_err(|_| auth::Error::Unavailable)?;
    let pattern = format!("(?is){}", regex::escape(q));
    let rows=sqlx::query_as::<_,(String,String,String)>("SELECT u.id,u.email,u.username FROM users u
        JOIN user_directory_profiles d ON d.user_id=u.id WHERE u.deleted_at IS NULL AND
        (u.email REGEXP ?1 OR u.username REGEXP ?1 OR d.notes REGEXP ?1 OR u.id IN (SELECT value FROM json_each(?2)))
        ORDER BY u.email,u.id LIMIT 20").bind(pattern).bind(json!(owners).to_string()).fetch_all(db).await?;
    Ok(rows
        .into_iter()
        .map(|(id, email, username)| json!({"id":id,"email":email,"username":username}))
        .collect())
}

// Inviter selection uses public account identifiers only. Never search notes or keys.
async fn lookup_inviters(db: &mut SqliteConnection, raw: &str) -> Result<Vec<Value>> {
    let query = raw.trim();
    if query.is_empty() || query.len() > 320 {
        return Ok(vec![]);
    }
    let pattern = format!("(?is){}", regex::escape(query));
    let rows = sqlx::query_as::<_, (String, String, String)>(
        "SELECT u.id,u.email,u.username FROM users u
         LEFT JOIN user_affiliates a ON a.user_id=u.id
         WHERE u.deleted_at IS NULL AND u.status='active'
         AND (u.email REGEXP ?1 OR u.username REGEXP ?1 OR u.id=?2 OR a.aff_code=upper(?2))
         ORDER BY CASE WHEN u.id=?2 OR a.aff_code=upper(?2) THEN 0
                       WHEN u.email=?2 COLLATE NOCASE THEN 1 ELSE 2 END,u.email,u.id LIMIT 20",
    )
    .bind(pattern)
    .bind(query)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, email, username)| json!({"id":id,"email":email,"username":username}))
        .collect())
}

pub(super) async fn lookup(
    State(store): State<Store>,
    _: AdminReader,
    RawQuery(raw): RawQuery,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    let p = ListParams::parse(raw.as_deref().unwrap_or(""));
    let users = if p.raw("purpose") == "inviter" {
        lookup_inviters(&mut tx, p.raw("q")).await?
    } else {
        lookup_users(&store, &mut tx, p.raw("q")).await?
    };
    tx.commit().await?;
    Ok(success(json!(users)))
}
