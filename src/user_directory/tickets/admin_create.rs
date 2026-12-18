use super::*;
use axum::{Json, extract::rejection::JsonRejection};
use chrono::{DateTime, Utc};
use serde::Deserialize;

#[derive(Deserialize)]
pub(super) struct Request {
    order_id: String,
    approved_principal_amount: Option<serde_json::Number>,
    message: String,
}

pub(super) async fn post(
    State(store): State<Store>,
    h: HeaderMap,
    body: std::result::Result<Json<Request>, JsonRejection>,
) -> Result<Response> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let admin = reader(&store, &mut tx, &h, true).await?;
    let Json(input) = body.map_err(|_| Error::Protected("", "Invalid request"))?;
    let order_id = input.order_id.trim();
    let message = input.message.trim();
    if input.order_id.is_empty() || input.message.is_empty() {
        return Err(Error::Protected("", "Invalid request"));
    }
    let (enabled, payment) = creation_flags(&mut tx, true).await?;
    if !enabled || !payment {
        return Err(Error::OrderCreate(
            StatusCode::FORBIDDEN,
            "SUPPORT_TICKET_REFUND_DISABLED",
            "refund support tickets are disabled",
        ));
    }
    if order_id.is_empty() {
        return Err(Error::Protected("ORDER_REQUIRED", "order_id is required"));
    }
    if message.is_empty() || message.chars().count() > 4000 {
        return Err(Error::Protected(
            "INVALID_TICKET_MESSAGE",
            "refund reason is required and must be at most 4000 characters",
        ));
    }
    detail::history_ready(&mut tx).await?;
    super::super::payment_orders::available(&mut tx).await?;
    let order = super::super::payment_orders::admin_order(&store, &mut tx, order_id).await?;
    let owner = order["user_id"].as_str().ok_or(Error::Data)?;
    super::super::payment_orders::refund_quote::calculate(
        &store,
        &mut tx,
        order_id,
        owner,
        input.approved_principal_amount.as_ref(),
    )
    .await?;
    let active: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM support_tickets WHERE category='REFUND' AND order_id=? AND status IN ('PENDING_ADMIN','PENDING_USER','IN_PROGRESS'))",
    )
    .bind(order_id)
    .fetch_one(&mut *tx)
    .await?;
    if active {
        return Err(Error::OrderCreate(
            StatusCode::CONFLICT,
            "ACTIVE_REFUND_TICKET_EXISTS",
            "an active refund ticket already exists for this order",
        ));
    }
    let now = DateTime::<Utc>::from(std::time::SystemTime::now());
    let id = uuid::Uuid::now_v7().to_string();
    let ticket = json!({
        "id":id,"user_id":owner,"category":"REFUND","status":"PENDING_ADMIN",
        "origin":"ADMIN","title":format!("Refund request for order #{order_id}"),
        "order_id":order_id,"refund_decision":"PENDING","created_at":now,
        "updated_at":now,"last_admin_activity_at":now
    });
    sqlx::query(
        "INSERT INTO support_tickets(id,document,updated_us,admin_activity_us) VALUES(?,?,?,?)",
    )
    .bind(&id)
    .bind(ticket.to_string())
    .bind(now.timestamp_micros())
    .execute(&mut *tx)
    .await?;
    detail::append_message(
        &mut tx,
        &id,
        json!({"author_id":admin,"author_role":"ADMIN","kind":"COMMENT","body":message}),
        now,
    )
    .await?;
    sqlx::query("INSERT INTO support_ticket_reads(id,ticket_id,reader_id,read_us) VALUES(?,?,?,?)")
        .bind(uuid::Uuid::now_v7().to_string())
        .bind(&id)
        .bind(&admin)
        .bind(now.timestamp_micros())
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    review::apply(
        &store,
        &h,
        &id,
        review::Review {
            decision: "APPROVE".into(),
            approved_principal_amount: input.approved_principal_amount,
            message: Some(message.into()),
        },
    )
    .await
}
