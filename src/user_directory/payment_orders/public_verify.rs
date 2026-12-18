use super::{Error, Record, Result, Store, available, success};
use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
    response::Response,
};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
pub(in crate::user_directory) struct Request {
    out_trade_no: String,
}

pub(in crate::user_directory) async fn verify(
    State(store): State<Store>,
    body: std::result::Result<Json<Request>, JsonRejection>,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    let row = lookup(&mut tx, body).await?;
    let doc = row.open_internal(&store)?;
    let trade = &doc["out_trade_no"];
    let status = doc["status"].as_str().ok_or(Error::OrderUnavailable)?;
    let paid = matches!(
        status,
        "PAID"
            | "COMPLETED"
            | "REFUND_REQUESTED"
            | "REFUNDING"
            | "REFUND_PENDING"
            | "PARTIALLY_REFUNDED"
            | "REFUNDED"
            | "REFUND_FAILED"
    );
    let mut result = json!({"out_trade_no":trade,"status":status,"paid":paid,"created_at":doc["created_at"],"expires_at":doc["expires_at"]});
    for key in ["paid_at", "completed_at"] {
        if let Some(stamp) = doc[key].as_str() {
            result[key] = stamp.into();
        }
    }
    tx.commit().await?;
    Ok(success(result))
}

pub(in crate::user_directory) async fn member(
    State(store): State<Store>,
    h: axum::http::HeaderMap,
    zone: chrono_tz::Tz,
    body: std::result::Result<Json<Request>, JsonRejection>,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    let owner = super::member::subject(&store, &mut tx, &h).await?;
    let row = lookup(&mut tx, body).await?;
    let mut dto = row.member_dto(&store, &owner)?;
    tx.commit().await?;
    if super::reconcile::refresh(&store, &dto, zone).await? {
        let mut tx = store.0.begin().await?;
        let owner = super::member::subject(&store, &mut tx, &h).await?;
        dto = super::member::read_on(
            &store,
            &mut tx,
            dto["id"].as_str().ok_or(Error::Data)?,
            &owner,
        )
        .await?;
        tx.commit().await?;
    }
    Ok(success(dto))
}

async fn lookup(
    db: &mut sqlx::SqliteConnection,
    body: std::result::Result<Json<Request>, JsonRejection>,
) -> Result<Record> {
    let bad = || Error::Protected("", "Invalid request: out_trade_no is required");
    let Json(request) = body.map_err(|_| bad())?;
    if request.out_trade_no.is_empty() {
        return Err(bad());
    }
    let trade = request.out_trade_no.trim();
    if trade.is_empty() {
        return Err(Error::Protected(
            "INVALID_OUT_TRADE_NO",
            "out_trade_no is required",
        ));
    }
    if trade.len() > 64
        || !trade
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return Err(Error::Protected(
            "INVALID_OUT_TRADE_NO",
            "out_trade_no is invalid",
        ));
    }
    available(db).await?;
    let mut rows = sqlx::query_as::<_, Record>(
        "SELECT * FROM current_payment_orders WHERE trade_no=? LIMIT 2",
    )
    .bind(trade)
    .fetch_all(db)
    .await?;
    if rows.len() != 1 {
        return Err(Error::OrderNotFound);
    }
    rows.pop().ok_or(Error::OrderNotFound)
}
