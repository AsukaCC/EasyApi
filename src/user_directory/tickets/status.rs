use super::*;
use axum::{Json, extract::rejection::JsonRejection};
use chrono::{DateTime, Utc};
use serde::Deserialize;

#[derive(Deserialize)]
pub(super) struct Change {
    status: String,
    message: Option<String>,
}

#[derive(sqlx::FromRow)]
struct RefundLink {
    local: bool,
    id: String,
    status: String,
    user_id: String,
    order_id: String,
    ticket_id: Option<String>,
}

async fn check_refund(
    store: &Store,
    db: &mut SqliteConnection,
    ticket: &mut Value,
) -> Result<Option<RefundLink>> {
    super::super::payment_orders::available(db).await?;
    let id = ticket["id"].as_str().ok_or(Error::Data)?;
    let order = ticket["order_id"].as_str();
    let record:Option<RefundLink>=sqlx::query_as("SELECT * FROM (
        SELECT 0 AS local,id,status,user_id,order_id,ticket_id,created_at_us FROM legacy_payment_refunds WHERE ticket_id=?1 OR order_id=?2
        UNION ALL SELECT 1,id,status,user_id,order_id,ticket_id,created_at_us FROM ticket_payment_refunds WHERE ticket_id=?1 OR order_id=?2
        ) ORDER BY (ticket_id IS ?1) DESC,created_at_us DESC,id DESC LIMIT 1")
        .bind(id).bind(order).fetch_optional(&mut *db).await?;
    if let Some(record) = record {
        if ticket["user_id"] != record.user_id || order.is_some_and(|o| o != record.order_id) {
            return Err(Error::Data);
        }
        return match record.status.as_str() {
            "FAILED" => Ok(None),
            "SUCCEEDED" => {
                super::super::payment_orders::settled_refund::repair_order(
                    store,
                    db,
                    &record.order_id,
                    &record.user_id,
                )
                .await?;
                if let Some(linked) = record.ticket_id {
                    let now = DateTime::<Utc>::from(std::time::SystemTime::now());
                    if linked == id {
                        ticket["refund_id"] = record.id.into();
                        ticket["refund_decision"] = "APPROVED".into();
                        ticket["resolved_at"] = json!(now);
                    } else {
                        sqlx::query("UPDATE support_tickets SET document=json_patch(document,CASE WHEN status IN ('CLOSED','CANCELLED')
                            THEN json_object('refund_id',?1,'refund_decision','APPROVED','updated_at',?2)
                            ELSE json_object('refund_id',?1,'refund_decision','APPROVED','updated_at',?2,'resolved_at',?2,'status','RESOLVED') END),
                            updated_us=?3 WHERE id=?4 AND user_id=?5 AND order_id=?6")
                            .bind(record.id).bind(now.to_rfc3339()).bind(now.timestamp_micros()).bind(linked).bind(record.user_id).bind(record.order_id).execute(&mut *db).await?;
                    }
                }
                Ok(None)
            }
            "RESERVED" | "SUBMITTING" | "PENDING" => Ok(Some(record)),
            _ => Err(Error::OrderCreate(
                StatusCode::CONFLICT,
                "REFUND_STATE_CONFLICT",
                "refund is not ready for reconciliation",
            )),
        };
    }
    let pending:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM current_payment_orders WHERE id=? AND effective_status IN ('REFUND_REQUESTED','REFUNDING','REFUND_PENDING'))")
        .bind(order).fetch_one(db).await?;
    if pending {
        return Err(Error::OrderCreate(
            StatusCode::CONFLICT,
            "REFUND_RECORD_MISSING",
            "the order is still refunding but has no recoverable refund record",
        ));
    }
    Ok(None)
}

fn ensure_open(ticket: &Value) -> Result<()> {
    if matches!(ticket["status"].as_str(), Some("CLOSED" | "CANCELLED")) {
        return Err(Error::OrderCreate(
            StatusCode::CONFLICT,
            "SUPPORT_TICKET_STATE_CONFLICT",
            "terminal ticket cannot change status",
        ));
    }
    Ok(())
}

pub(super) async fn set(
    State(store): State<Store>,
    h: HeaderMap,
    Path(raw): Path<String>,
    body: std::result::Result<Json<Change>, JsonRejection>,
) -> Result<Response> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let who = reader(&store, &mut tx, &h, true).await?;
    let Json(input) = body.map_err(|_| Error::Protected("", "Invalid request"))?;
    if input.status.is_empty() {
        return Err(Error::Protected("", "Invalid request"));
    }
    let status = input.status.trim().to_ascii_uppercase();
    if !matches!(
        status.as_str(),
        "PENDING_ADMIN" | "PENDING_USER" | "IN_PROGRESS" | "RESOLVED" | "CLOSED"
    ) {
        return Err(Error::Protected(
            "INVALID_TICKET_STATUS",
            "invalid ticket status",
        ));
    }
    let id = raw.trim();
    let mut ticket = detail::load(&mut tx, id, &who, true).await?;
    ensure_open(&ticket)?;
    if ticket["category"] == "REFUND"
        && matches!(status.as_str(), "RESOLVED" | "CLOSED")
        && let Some(refund) = check_refund(&store, &mut tx, &mut ticket).await?
    {
        tx.commit().await?;
        if refund.local {
            super::super::payment_orders::ticket_refund::dispatch::query(&store, &refund.id)
                .await?;
        } else {
            super::super::payment_orders::imported_refund::for_ticket(
                &store,
                &refund.id,
                &refund.order_id,
            )
            .await?;
        }
        tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        let admin = reader(&store, &mut tx, &h, true).await?;
        ticket = detail::load(&mut tx, id, &admin, true).await?;
        ensure_open(&ticket)?;
        if check_refund(&store, &mut tx, &mut ticket).await?.is_some() {
            return Err(Error::OrderCreate(
                StatusCode::CONFLICT,
                "REFUND_STILL_PENDING",
                "the payment provider still reports this refund as pending",
            ));
        }
    }
    let now = DateTime::<Utc>::from(std::time::SystemTime::now());
    ticket["status"] = json!(status);
    match status.as_str() {
        "RESOLVED" => ticket["resolved_at"] = json!(now),
        "CLOSED" => ticket["closed_at"] = json!(now),
        _ => (),
    }
    record_event(
        &mut tx,
        &mut ticket,
        &who,
        input.message.as_deref(),
        "STATUS_CHANGED",
        json!({"status":status}),
        now,
    )
    .await?;
    let result = detail::render(&store, &mut tx, ticket, true).await?;
    tx.commit().await?;
    Ok(success(result))
}

pub(super) async fn record_event(
    db: &mut SqliteConnection,
    ticket: &mut Value,
    admin: &str,
    message: Option<&str>,
    event: &str,
    data: Value,
    now: DateTime<Utc>,
) -> Result<()> {
    let id = ticket["id"].as_str().ok_or(Error::Data)?.to_owned();
    let mut event_time = now;
    if let Some(body) = message.map(str::trim).filter(|s| !s.is_empty()) {
        detail::append_message(
            db,
            &id,
            json!({"author_id":admin,"author_role":"ADMIN","kind":"COMMENT","body":body}),
            now,
        )
        .await?;
        event_time = (now + chrono::Duration::microseconds(1))
            .max(DateTime::<Utc>::from(std::time::SystemTime::now()));
    }
    detail::save_activity(db, &id, ticket, true, event_time).await?;
    detail::append_message(db,&id,json!({"author_role":"SYSTEM","kind":"SYSTEM","event_type":event,"event_data":data.to_string()}),event_time).await
}
