use super::{Error, Result, Store};
use crate::groups::{point_number, point_units};
use chrono::DateTime;
use serde_json::{Value, json};
use sqlx::{Row, SqliteConnection};

pub(in crate::user_directory) async fn for_ticket(
    store: &Store,
    db: &mut SqliteConnection,
    ticket: &Value,
    id: &str,
) -> Result<Option<Value>> {
    if let Some(envelope) = sqlx::query_scalar::<_,Vec<u8>>("SELECT envelope FROM ticket_payment_refunds WHERE id=? AND ticket_id=? AND order_id=? AND user_id=?")
        .bind(id).bind(ticket["id"].as_str()).bind(ticket["order_id"].as_str()).bind(ticket["user_id"].as_str()).fetch_optional(&mut *db).await? {
        let doc = store.open_refund(&envelope,id,ticket["order_id"].as_str().ok_or(Error::Data)?,ticket["user_id"].as_str().ok_or(Error::Data)?).map_err(|_|Error::Data)?;
        if doc["response"]["ticket_id"] != ticket["id"] {return Err(Error::Data);}
        return Ok(Some(doc["response"].clone()));
    }
    let Some(row) = sqlx::query("SELECT r.*,e.envelope FROM legacy_payment_refunds r LEFT JOIN refund_recovery_records e ON e.refund_id=r.id WHERE r.id=?")
        .bind(id)
        .fetch_optional(&mut *db)
        .await?
    else {
        return Ok(None);
    };
    let owner: &str = row.try_get("user_id")?;
    let order: &str = row.try_get("order_id")?;
    if ticket["user_id"] != owner || ticket["order_id"].as_str().is_some_and(|s| s != order) {
        return Err(Error::Data);
    }
    let unavailable = || {
        Error::CancelDependency(
            "REFUND_RECONCILIATION_UNAVAILABLE",
            "refund recovery record is unavailable",
        )
    };
    let recovery = if let Some(envelope) = row.try_get::<Option<&[u8]>, _>("envelope")? {
        store
            .open_refund(envelope, id, order, owner)
            .map_err(|_| unavailable())?
    } else {
        let raw=sqlx::query_scalar::<_,String>("SELECT document FROM ticket_refund_details WHERE ticket_id=? AND document->>'id'=? AND document->>'order_id'=?")
            .bind(ticket["id"].as_str()).bind(id).bind(order).fetch_optional(db).await?.ok_or_else(unavailable)?;
        serde_json::from_str(&raw).map_err(|_| Error::Data)?
    };
    let mut dto = json!({"id":id,"order_id":order,"source":row.try_get::<&str,_>("source")?,
        "currency":row.try_get::<&str,_>("currency")?,"status":row.try_get::<&str,_>("status")?,
        "reason":recovery["reason"].as_str().ok_or(Error::Data)?});
    if let Some(linked) = row.try_get::<Option<&str>, _>("ticket_id")? {
        dto["ticket_id"] = linked.into();
    }
    if let Some(receipt) = recovery["provider_refund_id"].as_str() {
        dto["provider_refund_id"] = receipt.into();
    }
    for key in ["error_code", "error_message"] {
        if let Some(text) = recovery[key].as_str().filter(|s| !s.is_empty()) {
            dto[key] = text.into();
        }
    }
    for (field, scale) in [
        ("requested_principal_amount", 2),
        ("principal_amount", 2),
        ("fee_amount", 2),
        ("refund_fee_rate", 2),
        ("refund_fee_amount", 2),
        ("gateway_amount", 2),
        ("base_points", 8),
        ("bonus_points", 8),
        ("bonus_expired_offset", 8),
        ("affiliate_rebate_points", 8),
    ] {
        let n = point_units(row.try_get(field)?, scale).map_err(|_| Error::Data)?;
        if n < 0 {
            return Err(Error::Data);
        }
        dto[field] = point_number(n, scale as usize).into();
    }
    for (field, column) in [
        ("created_at", "created_at_us"),
        ("submitted_at", "submitted_at_us"),
        ("settled_at", "settled_at_us"),
    ] {
        if let Some(us) = row.try_get::<Option<i64>, _>(column)? {
            dto[field] = json!(DateTime::from_timestamp_micros(us).ok_or(Error::Data)?);
        }
    }
    Ok(Some(dto))
}
