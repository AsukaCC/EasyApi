use super::super::payment_orders::ticket_refund::{RefundRequest, dispatch, prepare};
use super::*;
use axum::{Json, extract::rejection::JsonRejection};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::Number;
use sqlx::Acquire;

#[derive(Deserialize)]
pub(super) struct Review {
    pub(super) decision: String,
    pub(super) approved_principal_amount: Option<Number>,
    pub(super) message: Option<String>,
}

pub(super) async fn refund(
    State(store): State<Store>,
    h: HeaderMap,
    Path(raw): Path<String>,
    body: std::result::Result<Json<Review>, JsonRejection>,
) -> Result<Response> {
    store.admin_claims(&h)?;
    let Json(request) = body.map_err(|_| Error::Protected("", "Invalid request"))?;
    apply(&store, &h, raw.trim(), request).await
}

pub(super) async fn apply(
    store: &Store,
    h: &HeaderMap,
    raw: &str,
    request: Review,
) -> Result<Response> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let reviewer = reader(store, &mut tx, h, true).await?;
    if request.decision.is_empty() {
        return Err(Error::Protected("", "Invalid request"));
    }
    let mut ticket = detail::load(&mut tx, raw.trim(), &reviewer, true).await?;
    if ticket["category"] != "REFUND" || ticket["order_id"].is_null() {
        return Err(Error::Protected(
            "INVALID_TICKET_CATEGORY",
            "ticket is not a refund ticket",
        ));
    }
    let decision = request.decision.trim().to_ascii_uppercase();
    if decision != "REJECT" {
        let amount = match decision.as_str() {
            "RETRY" => {
                if ticket["status"] != "PENDING_ADMIN"
                    || ticket["approved_principal_amount"].is_null()
                {
                    return Err(Error::Protected(
                        "REFUND_RETRY_NOT_ALLOWED",
                        "only a failed approved refund can be retried",
                    ));
                }
                ticket["approved_principal_amount"].as_number()
            }
            "APPROVE" => request.approved_principal_amount.as_ref(),
            _ => None,
        };
        let amount = amount
            .filter(|n| crate::groups::point_units(n.as_str(), 2).is_ok_and(|cents| cents > 0))
            .cloned()
            .ok_or(Error::Protected(
                "INVALID_REFUND_DECISION",
                "approval requires a positive amount with at most 2 decimal places",
            ))?;
        let order = ticket["order_id"].as_str().ok_or(Error::Data)?;
        let owner = ticket["user_id"].as_str().ok_or(Error::Data)?;
        let preparation = super::super::payment_orders::refund_quote::calculate(
            store,
            &mut tx,
            order,
            owner,
            Some(&amount),
        )
        .await;
        let outcome = match preparation {
            Err(error) => Err(error),
            Ok(quote) if quote["blocked_reason"] == "INSUFFICIENT_POINTS" => Err(Error::Protected(
                "NO_REFUNDABLE_AMOUNT",
                NO_REFUNDABLE_AMOUNT,
            )),
            Ok(quote) => {
                let mut guard = tx.begin().await?;
                let approval = RefundRequest::Approval {
                    reviewer: &reviewer,
                    amount: &amount,
                    message: request.message.as_deref(),
                };
                match prepare(store, &mut guard, &ticket, approval, &quote).await {
                    Ok(Some(refund)) => {
                        guard.commit().await?;
                        Ok(refund)
                    }
                    Ok(None) => {
                        guard.rollback().await?;
                        Err(Error::OrderCreate(
                            StatusCode::SERVICE_UNAVAILABLE,
                            "REFUND_PROCESSING_UNAVAILABLE",
                            "refund processing is unavailable",
                        ))
                    }
                    Err(error) => {
                        guard.rollback().await?;
                        Err(error)
                    }
                }
            }
        };
        let now = DateTime::<Utc>::from(std::time::SystemTime::now());
        ticket["approved_principal_amount"] = Value::Number(amount);
        ticket["reviewer_id"] = json!(reviewer);
        ticket["reviewed_at"] = json!(now);
        ticket["refund_decision"] = "APPROVED".into();
        ticket["status"] = "PENDING_ADMIN".into();
        let refund = match outcome {
            Ok(refund) => refund,
            Err(error) => {
                detail::save_activity(&mut tx, raw.trim(), &mut ticket, true, now).await?;
                tx.commit().await?;
                return Err(error);
            }
        };
        ticket["refund_id"] = refund["id"].clone();
        let reserved = refund["status"] == "RESERVED";
        if reserved {
            ticket["status"] = "IN_PROGRESS".into();
            detail::save_activity(&mut tx, raw.trim(), &mut ticket, true, now).await?;
        } else {
            status::record_event(
                &mut tx,
                &mut ticket,
                &reviewer,
                None,
                "REFUND_FAILED",
                json!({"refund_id":refund["id"],"status":"FAILED"}),
                now,
            )
            .await?;
        }
        let approved = json!({"amount":ticket["approved_principal_amount"]});
        status::record_event(
            &mut tx,
            &mut ticket,
            &reviewer,
            request.message.as_deref(),
            "REFUND_APPROVED",
            approved,
            now + chrono::Duration::microseconds(1),
        )
        .await?;
        tx.commit().await?;
        if reserved {
            let refund = dispatch::run(store, refund["id"].as_str().ok_or(Error::Data)?).await?;
            let mut tx = store.0.begin().await?;
            let ticket = detail::load(&mut tx, raw.trim(), &reviewer, true).await?;
            tx.commit().await?;
            return Ok(success(json!({"ticket":ticket,"refund":refund})));
        }
        return Ok(success(json!({"ticket":ticket,"refund":refund})));
    }
    let now = DateTime::<Utc>::from(std::time::SystemTime::now());
    ticket["refund_decision"] = "REJECTED".into();
    ticket["status"] = "RESOLVED".into();
    ticket["reviewer_id"] = json!(reviewer);
    ticket["reviewed_at"] = json!(now);
    ticket["resolved_at"] = json!(now);
    status::record_event(
        &mut tx,
        &mut ticket,
        &reviewer,
        request.message.as_deref(),
        "REFUND_REJECTED",
        json!({}),
        now,
    )
    .await?;
    tx.commit().await?;
    Ok(success(json!({"ticket":ticket})))
}
