use super::{Error, Result, success};
use crate::{
    Store,
    usage_history::{ListParams, list_pagination},
};
use axum::{
    Router,
    extract::{Path, RawQuery, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::{get, post},
};
use serde_json::{Value, json};
use sqlx::{QueryBuilder, Sqlite, SqliteConnection};
mod admin_create;
mod create;
pub(super) mod detail;
mod review;
mod status;

const NO_REFUNDABLE_AMOUNT: &str =
    "no refundable principal is available for the current point balance";

pub(super) fn router() -> Router<Store> {
    let mut routes = Router::new();
    for (prefix, admin) in [("/api/v1/tickets", false), ("/api/v1/admin/tickets", true)] {
        routes = routes
            .route(prefix, get(move |s, h, q| list(s, h, q, admin)))
            .route(
                &format!("{prefix}/{{id}}"),
                get(move |s, h, id| detail::get(s, h, id, admin)),
            )
            .route(
                &format!("{prefix}/{{id}}/messages"),
                post(move |s, h, id, body| detail::reply(s, h, id, body, admin)),
            )
            .route(
                &format!("{prefix}/summary"),
                get(move |s, h| summary(s, h, admin)),
            )
            .route(
                &format!("{prefix}/{{id}}/read"),
                post(move |s, h, id| mark_read(s, h, id, admin)),
            );
    }
    for (path, action) in [
        ("cancel", detail::Action::Cancel),
        ("close", detail::Action::Close),
        ("reopen", detail::Action::Reopen),
    ] {
        routes = routes.route(
            &format!("/api/v1/tickets/{{id}}/{path}"),
            post(move |s, h, id| detail::user_action(s, h, id, action)),
        );
    }
    routes
        .route("/api/v1/tickets", post(create::post_ticket))
        .route("/api/v1/admin/tickets", post(admin_create::post))
        .route("/api/v1/admin/tickets/{id}/status", post(status::set))
        .route(
            "/api/v1/admin/tickets/{id}/refund/review",
            post(review::refund),
        )
}

async fn reader(
    store: &Store,
    db: &mut SqliteConnection,
    h: &HeaderMap,
    admin: bool,
) -> Result<String> {
    let id = if admin {
        Store::admin_on(db, &store.admin_claims(h)?).await?.id
    } else {
        store.panel_owner_on(db, h).await?
    };
    let ready:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM installation i WHERE native_dispatch=1 OR EXISTS(SELECT 1 FROM support_ticket_import t JOIN legacy_usage_manifest u USING(source_id) WHERE t.singleton=i.singleton))").fetch_one(db).await?;
    if !ready {
        return Err(Error::OrderCreate(
            StatusCode::SERVICE_UNAVAILABLE,
            "SUPPORT_TICKET_HISTORY_UNAVAILABLE",
            "support ticket history has not been reconciled",
        ));
    }
    Ok(id)
}

async fn summary(State(store): State<Store>, h: HeaderMap, admin: bool) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    let id = reader(&store, &mut tx, &h, admin).await?;
    let (total,unread):(i64,i64)=sqlx::query_as("SELECT count(*),count(*) FILTER (WHERE activity IS NOT NULL AND (read_us IS NULL OR activity>read_us)) FROM (
        SELECT CASE WHEN ?1 THEN t.user_activity_us ELSE t.admin_activity_us END activity,r.read_us FROM support_tickets t
        LEFT JOIN support_ticket_reads r ON r.ticket_id=t.id AND r.reader_id=?2 WHERE ?1 OR t.user_id=?2)").bind(admin).bind(&id).fetch_one(&mut *tx).await?;
    let (enabled, payment) = creation_flags(&mut tx, admin).await?;
    Ok(success(
        json!({"total":total,"unread":unread,"feature_enabled":enabled,"can_create_account":enabled,"can_create_refund":enabled&&payment}),
    ))
}

async fn creation_flags(db: &mut SqliteConnection, admin: bool) -> Result<(bool, bool)> {
    Ok(sqlx::query_as("SELECT support_tickets_enabled AND (? OR support_tickets_user_visible),coalesce((SELECT public_enabled FROM payment_feature_flags),0) FROM panel_settings WHERE singleton=1")
        .bind(admin).fetch_one(db).await?)
}

async fn mark_read(
    State(store): State<Store>,
    h: HeaderMap,
    Path(ticket): Path<String>,
    admin: bool,
) -> Result<Response> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let reader = reader(&store, &mut tx, &h, admin).await?;
    let us = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    let updated = sqlx::query(
        "INSERT INTO support_ticket_reads(id,ticket_id,reader_id,read_us)
        SELECT ?1,id,?2,?3 FROM support_tickets WHERE id=?4 AND (?5 OR user_id=?2)
        ON CONFLICT(ticket_id,reader_id) DO UPDATE SET read_us=excluded.read_us",
    )
    .bind(uuid::Uuid::now_v7().to_string())
    .bind(reader)
    .bind(us)
    .bind(ticket.trim())
    .bind(admin)
    .execute(&mut *tx)
    .await?;
    if updated.rows_affected() == 0 {
        return Err(Error::OrderCreate(
            StatusCode::NOT_FOUND,
            "SUPPORT_TICKET_NOT_FOUND",
            "support ticket not found",
        ));
    }
    tx.commit().await?;
    Ok(success(json!({"message":"ok"})))
}

fn filtered<'a>(
    select: &str,
    p: &'a ListParams<'_>,
    reader: &'a str,
    admin: bool,
) -> QueryBuilder<'a, Sqlite> {
    let mut q = QueryBuilder::new(select.to_owned());
    q.push(" FROM (SELECT t.*,u.username,u.email,coalesce((CASE WHEN t.user_id=").push_bind(reader)
        .push(" THEN t.admin_activity_us ELSE t.user_activity_us END)>coalesce(r.read_us,-9223372036854775808),0) AS unread FROM support_tickets t LEFT JOIN users u ON u.id=t.user_id AND u.deleted_at IS NULL
        LEFT JOIN support_ticket_reads r ON r.ticket_id=t.id AND r.reader_id=").push_bind(reader).push(") WHERE 1=1");
    if !admin {
        q.push(" AND user_id=").push_bind(reader);
    }
    let status = p.raw("status").trim().to_ascii_uppercase();
    if matches!(
        status.as_str(),
        "PENDING_ADMIN" | "PENDING_USER" | "IN_PROGRESS" | "CANCELLED" | "CLOSED" | "RESOLVED"
    ) {
        q.push(" AND status=").push_bind(status);
    }
    let category = p.raw("category").trim().to_ascii_uppercase();
    if matches!(category.as_str(), "ACCOUNT" | "REFUND") {
        q.push(" AND category=").push_bind(category);
    }
    let flag = p.raw("unread").trim().to_ascii_lowercase();
    if matches!(flag.as_str(), "true" | "yes" | "1")
        || (!admin && matches!(flag.as_str(), "on" | "y"))
    {
        q.push(" AND unread");
    }
    let search = p.raw("search").trim();
    if !search.is_empty() {
        q.push(" AND (instr(lower(document->>'title'),lower(")
            .push_bind(search)
            .push("))>0");
        if admin {
            for field in ["email", "username"] {
                q.push(" OR instr(lower(")
                    .push(field)
                    .push("),lower(")
                    .push_bind(search)
                    .push("))>0");
            }
            q.push(" OR order_id IN (SELECT id FROM payment_history_records WHERE kind='order' AND deleted_us IS NULL AND instr(lower(trade_no),lower(").push_bind(search).push("))>0)");
        }
        q.push(")");
    }
    q
}

async fn list(
    State(store): State<Store>,
    h: HeaderMap,
    RawQuery(query): RawQuery,
    admin: bool,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    let id = reader(&store, &mut tx, &h, admin).await?;
    let p = ListParams::parse(query.as_deref().unwrap_or_default());
    let (page, size) = list_pagination(&p, 1000);
    let limit = size.min(100);
    let total: i64 = filtered("SELECT count(*)", &p, &id, admin)
        .build_query_scalar()
        .fetch_one(&mut *tx)
        .await?;
    let mut q = filtered(
        "SELECT document,unread,coalesce(username,''),coalesce(email,'')",
        &p,
        &id,
        admin,
    );
    q.push(" ORDER BY updated_us DESC,id LIMIT ")
        .push_bind(limit)
        .push(" OFFSET ")
        .push_bind((page - 1) * limit);
    let mut items = Vec::new();
    for (raw, unread, name, email) in q
        .build_query_as::<(String, bool, String, String)>()
        .fetch_all(&mut *tx)
        .await?
    {
        let mut item: Value = serde_json::from_str(&raw).map_err(|_| Error::Data)?;
        item["unread"] = unread.into();
        if !name.is_empty() {
            item["username"] = name.into();
        }
        if !email.is_empty() {
            item["email"] = email.into();
        }
        items.push(item);
    }
    Ok(success(
        json!({"items":items,"total":total,"page":page,"page_size":size,"pages":((total+size-1)/size).max(1)}),
    ))
}
