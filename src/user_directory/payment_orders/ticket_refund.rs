use super::{Error, Result, Store};
use crate::{
    groups::{point_number, point_units},
    wallet::{Amount, HoldSettlement, RefundHold, reserve_refund_funds, settle_refund_funds},
};
use chrono::{DateTime, Utc};
use serde_json::{Number, Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Sqlite, Transaction};
mod channel;
pub(in crate::user_directory) mod dispatch;

pub(in crate::user_directory) enum RefundRequest<'a> {
    Approval {
        reviewer: &'a str,
        amount: &'a Number,
        message: Option<&'a str>,
    },
    SelfService {
        message: &'a str,
    },
}

fn fixed(doc: &Value, key: &str, scale: u32) -> Result<i128> {
    match &doc[key] {
        Value::Null => Ok(0),
        Value::Number(n) => point_units(n.as_str(), scale).map_err(|_| Error::Data),
        _ => Err(Error::Data),
    }
}

pub(in crate::user_directory) async fn prepare(
    store: &Store,
    tx: &mut Transaction<'_, Sqlite>,
    ticket_doc: &Value,
    request: RefundRequest<'_>,
    quote: &Value,
) -> Result<Option<Value>> {
    let owner = ticket_doc["user_id"].as_str().ok_or(Error::Data)?;
    let order = ticket_doc["order_id"].as_str().ok_or(Error::Data)?;
    let ticket = ticket_doc["id"].as_str().ok_or(Error::Data)?;
    let mut doc = super::admin_order(store, tx, order).await?;
    if doc["user_id"] != owner || quote["order_id"] != order {
        return Err(Error::Data);
    }
    let mut channels = json!({"stripe":null,"alipay":null,"wxpay":null,"airwallex":null});
    let failure = match channel::resolve(store, tx, &doc).await? {
        channel::Resolution::Ready(channel) => {
            channels[channel.key] = channel.binding;
            None
        }
        channel::Resolution::Failed(code, message) => Some((code, message)),
        channel::Resolution::MissingConfig => return Ok(None),
    };

    let attempt:i64=sqlx::query_scalar("SELECT 1+(SELECT count(*) FROM legacy_payment_refunds WHERE ticket_id=?1)+(SELECT count(*) FROM ticket_payment_refunds WHERE ticket_id=?1)")
        .bind(ticket).fetch_one(&mut **tx).await?;
    let (source, reason, principal, key, reviewer) = match request {
        RefundRequest::Approval {
            reviewer,
            amount,
            message,
        } => {
            let asked = point_units(amount.as_str(), 2).map_err(|_| Error::Data)?;
            (
                "TICKET",
                message
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("approved support ticket refund"),
                format!("{}.{:02}", asked / 100, asked % 100),
                format!("support-ticket:{ticket}:{attempt}"),
                Some(reviewer),
            )
        }
        RefundRequest::SelfService { message } => {
            if quote["self_service_eligible"] != true
                || ticket_doc["origin"] != "USER"
                || attempt != 1
            {
                return Err(Error::Data);
            }
            (
                "SELF_SERVICE",
                message,
                "ALL".to_owned(),
                format!("support-ticket-auto:{ticket}"),
                None,
            )
        }
    };
    let fingerprint = hex::encode(Sha256::digest(
        [order, owner, source, ticket, &principal, reason].join("\0"),
    ));
    let id = uuid::Uuid::now_v7().to_string();
    let points = |key| Amount::from_units(fixed(quote, key, 8)?).ok_or(Error::Data);
    let hold = RefundHold {
        user_id: owner,
        order_id: order,
        refund_id: &id,
        fingerprint: &fingerprint,
        source_grant_id: doc["bonus_grant_id"].as_str(),
        base: points("base_points")?,
        bonus: points("bonus_points")?,
        expired_offset: points("bonus_expired_offset")?,
    };
    reserve_refund_funds(tx, &hold, points("affiliate_rebate_points")?)
        .await
        .map_err(|_| Error::OrderUnavailable)?;
    let now = DateTime::<Utc>::from(std::time::SystemTime::now());
    let status = if failure.is_some() {
        "FAILED"
    } else {
        "RESERVED"
    };
    let mut response = json!({"id":id,"order_id":order,"ticket_id":ticket,"source":source,"status":status,
        "currency":"CNY","reason":reason,"created_at":now});
    if let Some((code, error)) = &failure {
        settle_refund_funds(tx, &id, order, owner, HoldSettlement::Release)
            .await
            .map_err(|_| Error::OrderUnavailable)?;
        response["error_code"] = json!(code);
        response["error_message"] = json!(error);
        response["submitted_at"] = json!(now);
    }
    for field in [
        "requested_principal_amount",
        "principal_amount",
        "fee_amount",
        "refund_fee_rate",
        "refund_fee_amount",
        "gateway_amount",
        "base_points",
        "bonus_points",
        "bonus_expired_offset",
        "affiliate_rebate_points",
    ] {
        response[field] = quote.get(field).ok_or(Error::Data)?.clone();
    }
    let mut targets = json!({});
    for (target, previous, delta, scale) in [
        (
            "target_principal_amount",
            "refunded_principal_amount",
            "principal_amount",
            2,
        ),
        ("target_fee_amount", "refunded_fee_amount", "fee_amount", 2),
        (
            "target_base_points",
            "reversed_base_points",
            "base_points",
            8,
        ),
        (
            "target_bonus_points",
            "reversed_bonus_points",
            "bonus_points",
            8,
        ),
        (
            "target_affiliate_points",
            "reversed_affiliate_points",
            "affiliate_rebate_points",
            8,
        ),
    ] {
        targets[target] = point_number(
            fixed(&doc, previous, scale)? + fixed(quote, delta, scale)?,
            scale as usize,
        )
        .into();
    }
    targets["target_refund_fee_amount"] = point_number(
        fixed(&doc, "refunded_principal_amount", 2)? + fixed(&doc, "refunded_fee_amount", 2)?
            - fixed(&doc, "refunded_gateway_amount", 2)?
            + fixed(quote, "refund_fee_amount", 2)?,
        2,
    )
    .into();
    let mut recovery = json!({"id":id,"user_id":owner,"order_id":order,"response":response,"targets":targets,
        "idempotency_key":key,"request_fingerprint":fingerprint,"provider_request_id":format!("refund-{id}"),"requested_by":reviewer});
    recovery
        .as_object_mut()
        .ok_or(Error::Data)?
        .append(channels.as_object_mut().ok_or(Error::Data)?);
    let envelope = store
        .seal_refund(&recovery, &id, order, owner)
        .map_err(|_| Error::Data)?;
    sqlx::query("INSERT INTO ticket_payment_refunds(id,order_id,user_id,ticket_id,attempt,status,created_at_us,envelope) VALUES(?,?,?,?,?,?,?,?)")
        .bind(&id).bind(order).bind(owner).bind(ticket).bind(attempt).bind(status).bind(now.timestamp_micros()).bind(envelope).execute(&mut **tx).await?;
    let previous = doc["status"].as_str().ok_or(Error::Data)?.to_owned();
    doc["status"] = if failure.is_some() {
        "REFUND_FAILED"
    } else {
        "REFUNDING"
    }
    .into();
    doc["refund_requested_at"] = json!(now);
    doc["refund_request_reason"] = reason.into();
    if let Some(reviewer) = reviewer {
        doc["refund_requested_by"] = reviewer.into();
    }
    if let Some((_, error)) = failure {
        doc["failed_at"] = json!(now);
        doc["failed_reason"] = error.into();
    }
    doc["updated_at"] = json!(now);
    store.save_fulfillment_record(tx, &doc, &previous).await?;
    Ok(Some(response))
}
