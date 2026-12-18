use super::super::payment_orders::ticket_refund::{RefundRequest, dispatch, prepare};
use super::*;
use axum::{Json, extract::rejection::JsonRejection};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use sqlx::Acquire;

#[derive(Deserialize)]
pub(super) struct Request {
    category: String,
    message: String,
    title: Option<String>,
    api_key_id: Option<String>,
    order_id: Option<String>,
}

pub(super) async fn post_ticket(
    State(store): State<Store>,
    h: HeaderMap,
    body: std::result::Result<Json<Request>, JsonRejection>,
) -> Result<Response> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let owner = reader(&store, &mut tx, &h, false).await?;
    let Json(input) = body.map_err(|_| Error::Protected("", "Invalid request"))?;
    if input.category.is_empty() || input.message.is_empty() {
        return Err(Error::Protected("", "Invalid request"));
    }
    let body = input.message.trim();
    if body.is_empty() || body.chars().count() > 4000 {
        return Err(Error::Protected(
            "INVALID_TICKET_MESSAGE",
            "ticket message is required and must be at most 4000 characters",
        ));
    }
    let (enabled, payment) = creation_flags(&mut tx, false).await?;
    let category = input.category.trim().to_ascii_uppercase();
    let mut auto_quote = None;
    let mut ticket = match category.as_str() {
        "ACCOUNT" if enabled => account_fields(&mut tx, &owner, &input).await?,
        "ACCOUNT" => {
            return Err(Error::OrderCreate(
                StatusCode::FORBIDDEN,
                "SUPPORT_TICKET_ACCOUNT_DISABLED",
                "account support tickets are disabled",
            ));
        }
        "REFUND" if !enabled || !payment => {
            return Err(Error::OrderCreate(
                StatusCode::FORBIDDEN,
                "SUPPORT_TICKET_REFUND_DISABLED",
                "refund support tickets are disabled",
            ));
        }
        "REFUND"
            if input
                .order_id
                .as_deref()
                .unwrap_or_default()
                .trim()
                .is_empty() =>
        {
            return Err(Error::Protected(
                "ORDER_REQUIRED",
                "order_id is required for refund tickets",
            ));
        }
        "REFUND" => {
            let order = input.order_id.as_deref().unwrap_or_default().trim();
            let quote = super::super::payment_orders::refund_quote::calculate(
                &store, &mut tx, order, &owner, None,
            )
            .await?;
            let exists:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM support_tickets WHERE category='REFUND' AND order_id=? AND status IN ('PENDING_ADMIN','PENDING_USER','IN_PROGRESS'))")
                .bind(order).fetch_one(&mut *tx).await?;
            if exists {
                return Err(Error::OrderCreate(
                    StatusCode::CONFLICT,
                    "ACTIVE_REFUND_TICKET_EXISTS",
                    "an active refund ticket already exists for this order",
                ));
            }
            if quote["self_service_eligible"] == true {
                auto_quote = Some(quote);
            }
            json!({"title":format!("Refund request for order #{order}"),"order_id":order,"refund_decision":"PENDING"})
        }
        _ => {
            return Err(Error::Protected(
                "INVALID_TICKET_CATEGORY",
                "category must be ACCOUNT or REFUND",
            ));
        }
    };
    detail::history_ready(&mut tx).await?;
    let now = DateTime::<Utc>::from(std::time::SystemTime::now());
    let id = uuid::Uuid::now_v7().to_string();
    ticket["id"] = json!(id);
    ticket["user_id"] = json!(owner);
    ticket["category"] = json!(category);
    ticket["status"] = "PENDING_ADMIN".into();
    ticket["origin"] = "USER".into();
    ticket["created_at"] = json!(now);
    ticket["updated_at"] = json!(now);
    ticket["last_user_activity_at"] = json!(now);
    sqlx::query(
        "INSERT INTO support_tickets(id,document,updated_us,user_activity_us) VALUES(?1,?2,?3,?3)",
    )
    .bind(&id)
    .bind(ticket.to_string())
    .bind(now.timestamp_micros())
    .execute(&mut *tx)
    .await?;
    detail::append_message(
        &mut tx,
        &id,
        json!({"author_id":owner,"author_role":"USER","kind":"COMMENT","body":body}),
        now,
    )
    .await?;
    sqlx::query("INSERT INTO support_ticket_reads(id,ticket_id,reader_id,read_us) VALUES(?,?,?,?)")
        .bind(uuid::Uuid::now_v7().to_string())
        .bind(&id)
        .bind(&owner)
        .bind(now.timestamp_micros())
        .execute(&mut *tx)
        .await?;
    if let Some(quote) = auto_quote {
        let event_time = (now + chrono::Duration::microseconds(1))
            .max(DateTime::<Utc>::from(std::time::SystemTime::now()));
        let prepared = if quote["blocked_reason"] == "INSUFFICIENT_POINTS" {
            Err(Error::Protected(
                "NO_REFUNDABLE_AMOUNT",
                NO_REFUNDABLE_AMOUNT,
            ))
        } else {
            let mut guard = tx.begin().await?;
            let result = prepare(
                &store,
                &mut guard,
                &ticket,
                RefundRequest::SelfService { message: body },
                &quote,
            )
            .await;
            match result {
                Ok(Some(refund)) => {
                    guard.commit().await?;
                    Ok(refund)
                }
                other => {
                    guard.rollback().await?;
                    Err(other.err().unwrap_or(Error::OrderCreate(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "REFUND_PROCESSING_UNAVAILABLE",
                        "automatic refund processing is unavailable",
                    )))
                }
            }
        };
        let mut queued = None;
        match prepared {
            Ok(refund) => {
                let refund_id = refund["id"].as_str().ok_or(Error::Data)?;
                ticket["refund_id"] = refund_id.into();
                ticket["refund_decision"] = "APPROVED".into();
                if refund["status"] == "RESERVED" {
                    ticket["status"] = "IN_PROGRESS".into();
                    queued = Some(refund_id.to_owned());
                } else {
                    detail::append_message(&mut tx,&id,json!({"author_role":"SYSTEM","kind":"SYSTEM","event_type":"REFUND_FAILED","event_data":json!({"refund_id":refund_id,"status":"FAILED"}).to_string()}),event_time).await?;
                }
            }
            Err(err) => {
                let (code, reason, message) = match err {
                    Error::Protected(reason, message) => (400, reason, message),
                    Error::OrderCreate(code, reason, message) => (code.as_u16(), reason, message),
                    _ => (
                        503,
                        "REFUND_PROCESSING_UNAVAILABLE",
                        "automatic refund processing is unavailable",
                    ),
                };
                let text = format!(
                    "error: code={code} reason={reason:?} message={message:?} metadata=map[]"
                );
                detail::append_message(&mut tx,&id,json!({"author_role":"SYSTEM","kind":"SYSTEM","event_type":"REFUND_AUTO_FAILED","event_data":json!({"message":text}).to_string()}),event_time).await?;
            }
        }
        detail::save_activity(&mut tx, &id, &mut ticket, true, event_time).await?;
        if let Some(refund_id) = queued {
            tx.commit().await?;
            // The persisted reservation is also picked up by the recovery worker.
            if dispatch::run(&store, &refund_id).await.is_err() {
                eprintln!("Self-service refund reconciliation deferred");
            }
            let mut tx = store.0.begin().await?;
            let ticket = detail::load(&mut tx, &id, &owner, false).await?;
            let result = detail::render(&store, &mut tx, ticket, false).await?;
            tx.commit().await?;
            return Ok(success(result));
        }
    }
    let result = detail::render(&store, &mut tx, ticket, false).await?;
    tx.commit().await?;
    Ok(success(result))
}

async fn account_fields(db: &mut SqliteConnection, owner: &str, input: &Request) -> Result<Value> {
    let title = input.title.as_deref().unwrap_or_default().trim();
    if title.is_empty() || title.chars().count() > 120 {
        return Err(Error::Protected(
            "INVALID_TICKET_TITLE",
            "title is required and must be at most 120 characters",
        ));
    }
    let mut ticket = json!({"title":title,"refund_decision":"NONE"});
    if let Some(key) = input
        .api_key_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let (name,group,group_name):(String,Option<String>,Option<String>)=sqlx::query_as("SELECT k.name,k.group_id,g.name FROM personal_keys k LEFT JOIN groups g ON g.id=k.group_id AND g.deleted_at IS NULL WHERE k.id=? AND k.user_id=? AND k.deleted_at IS NULL")
            .bind(key).bind(owner).fetch_optional(db).await?.ok_or(Error::OrderCreate(StatusCode::NOT_FOUND,"API_KEY_NOT_FOUND","API key not found"))?;
        ticket["api_key_id"] = key.into();
        if !name.is_empty() {
            ticket["api_key_name_snapshot"] = name.into();
        }
        if let Some(group) = group {
            ticket["group_id"] = group.into();
        }
        if let Some(name) = group_name.filter(|s| !s.is_empty()) {
            ticket["group_name_snapshot"] = name.into();
        }
    }
    Ok(ticket)
}
