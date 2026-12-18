use super::super::{Error, Result, Store, admin_order, settled_refund};
use crate::{
    payment_config::stripe_refund::{RefundReceipt, RefundStatus},
    user_directory::tickets::detail,
    wallet::{HoldSettlement, settle_refund_funds},
};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::{Acquire, Sqlite, SqliteConnection, Transaction};

#[derive(sqlx::FromRow)]
struct Record {
    order_id: String,
    user_id: String,
    ticket_id: String,
    status: String,
    next_check_us: i64,
    query_in_flight: bool,
    envelope: Vec<u8>,
}

async fn load(store: &Store, db: &mut SqliteConnection, id: &str) -> Result<(Record, Value)> {
    let r=sqlx::query_as::<_,Record>("SELECT order_id,user_id,ticket_id,status,next_check_us,query_in_flight,envelope FROM ticket_payment_refunds WHERE id=?").bind(id).fetch_one(db).await?;
    let doc = store
        .open_refund(&r.envelope, id, &r.order_id, &r.user_id)
        .map_err(|_| Error::Data)?;
    if doc["response"]["ticket_id"] != r.ticket_id || doc["response"]["status"] != r.status {
        return Err(Error::Data);
    }
    Ok((r, doc))
}

async fn save(
    store: &Store,
    db: &mut SqliteConnection,
    id: &str,
    r: &Record,
    doc: &Value,
    next: i64,
    in_flight: bool,
) -> Result<()> {
    let envelope = store
        .seal_refund(doc, id, &r.order_id, &r.user_id)
        .map_err(|_| Error::Data)?;
    sqlx::query("UPDATE ticket_payment_refunds SET status=?,envelope=?,next_check_us=?,query_in_flight=? WHERE id=?")
        .bind(doc["response"]["status"].as_str())
        .bind(envelope)
        .bind(next)
        .bind(in_flight)
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

const RETRY_INTERVAL: chrono::Duration = chrono::Duration::minutes(2);

fn now() -> DateTime<Utc> {
    DateTime::<Utc>::from(std::time::SystemTime::now())
}

pub(in crate::user_directory::payment_orders) fn can_query(
    receipt: Option<&str>,
    submitted: &Value,
    at: DateTime<Utc>,
) -> bool {
    receipt.is_some_and(|id| !id.trim().is_empty())
        || submitted
            .as_str()
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .is_some_and(|t| {
                (chrono::Duration::zero()..chrono::Duration::hours(24))
                    .contains(&at.signed_duration_since(t))
            })
}

pub(in crate::user_directory) async fn run(store: &Store, id: &str) -> Result<Value> {
    dispatch(store, id, false).await
}

pub(in crate::user_directory) async fn query(store: &Store, id: &str) -> Result<Value> {
    dispatch(store, id, true).await
}

async fn dispatch(store: &Store, id: &str, manual: bool) -> Result<Value> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let (r, mut doc) = load(store, &mut tx, id).await?;
    let started = now();
    if !matches!(r.status.as_str(), "RESERVED" | "SUBMITTING" | "PENDING")
        || r.next_check_us > started.timestamp_micros() && (r.query_in_flight || !manual)
    {
        return Ok(doc["response"].clone());
    }
    if doc.get("verified_terminal_status").is_some() {
        let result = settle_saved(store, &mut tx, id, &r, doc).await?;
        tx.commit().await?;
        return Ok(result);
    }
    let lease = (started + RETRY_INTERVAL).timestamp_micros();
    let first = r.status == "RESERVED";
    if first
        && (!doc["response"]["submitted_at"].is_null()
            || doc["response"]["provider_refund_id"]
                .as_str()
                .is_some_and(|id| !id.trim().is_empty())
            || r.query_in_flight)
    {
        return Err(Error::Data);
    }
    let order = admin_order(store, &mut tx, &r.order_id).await?;
    if order["user_id"] != r.user_id {
        return Err(Error::Data);
    }
    use super::channel::{Resolution, resolve};
    let resolution = match resolve(store, &mut tx, &order).await? {
        Resolution::Ready(channel) if doc[channel.key] != channel.binding => Resolution::Failed(
            "PROVIDER_METADATA_MISMATCH",
            "refund channel differs from the approved order".into(),
        ),
        other => other,
    };
    let channel = match resolution {
        Resolution::Ready(channel) => channel,
        Resolution::Failed(code, message) if first => {
            doc["response"]["submitted_at"] = json!(started);
            let result = apply_result(
                store,
                &mut tx,
                id,
                &r,
                doc,
                Outcome::BeforeSubmission(code, message),
            )
            .await?;
            tx.commit().await?;
            return Ok(result);
        }
        Resolution::Failed(..) | Resolution::MissingConfig => {
            save(store, &mut tx, id, &r, &doc, lease, false).await?;
            tx.commit().await?;
            return Err(reconciliation_unavailable());
        }
    };
    if first {
        doc["response"]["submitted_at"] = json!(started);
        doc["response"]["status"] = "SUBMITTING".into();
    }
    save(store, &mut tx, id, &r, &doc, lease, true).await?;
    tx.commit().await?;
    let receipt = channel.submit_or_query(&doc, first, started).await.ok();
    accept_receipt(store, id, lease, first, receipt).await
}

fn reconciliation_unavailable() -> Error {
    Error::CancelDependency(
        "REFUND_RECONCILIATION_UNAVAILABLE",
        "refund reconciliation is unavailable",
    )
}

async fn accept_receipt(
    store: &Store,
    id: &str,
    lease: i64,
    first: bool,
    receipt: Option<RefundReceipt>,
) -> Result<Value> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let (r, mut doc) = load(store, &mut tx, id).await?;
    if !r.query_in_flight
        || r.next_check_us != lease
        || !matches!(r.status.as_str(), "PENDING" | "SUBMITTING")
    {
        return Ok(doc["response"].clone());
    }
    let stamp = now();
    if !first && receipt.is_none() {
        save(
            store,
            &mut tx,
            id,
            &r,
            &doc,
            (stamp + RETRY_INTERVAL).timestamp_micros(),
            false,
        )
        .await?;
        tx.commit().await?;
        return Err(reconciliation_unavailable());
    }
    let uncertain_message = if doc["airwallex"].is_object() {
        "Airwallex refund result is unavailable"
    } else if doc["wxpay"].is_object() {
        "WeChat refund result is unavailable"
    } else if doc["alipay"].is_object() {
        "Alipay refund result is unavailable"
    } else {
        "Stripe refund result is unavailable"
    };
    let response = &mut doc["response"];
    let status = if let Some(receipt) = receipt {
        if !receipt.id.trim().is_empty() {
            response["provider_refund_id"] = receipt.id.into();
        }
        let map = response.as_object_mut().ok_or(Error::Data)?;
        map.remove("error_code");
        map.remove("error_message");
        receipt.status
    } else {
        response["error_code"] = "PROVIDER_SUBMISSION_UNCERTAIN".into();
        response["error_message"] = uncertain_message.into();
        RefundStatus::Pending
    };
    if status != RefundStatus::Pending {
        // Commit the verified provider result before any accounting write that can fail.
        doc["verified_terminal_status"] = if status == RefundStatus::Succeeded {
            "SUCCEEDED"
        } else {
            "FAILED"
        }
        .into();
        doc["response"]["status"] = "PENDING".into();
        doc["response"]["error_code"] = "REFUND_SETTLEMENT_RETRY".into();
        doc["response"]["error_message"] =
            "provider result received, local settlement pending".into();
        save(store, &mut tx, id, &r, &doc, 0, false).await?;
        tx.commit().await?;
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        let (r, doc) = load(store, &mut tx, id).await?;
        if r.status != "PENDING" {
            return Ok(doc["response"].clone());
        }
        let result = settle_saved(store, &mut tx, id, &r, doc).await?;
        tx.commit().await?;
        return Ok(result);
    }
    let result = apply_result(store, &mut tx, id, &r, doc, Outcome::Provider(status)).await?;
    tx.commit().await?;
    Ok(result)
}

async fn settle_saved(
    store: &Store,
    tx: &mut Transaction<'_, Sqlite>,
    id: &str,
    r: &Record,
    doc: Value,
) -> Result<Value> {
    if r.status != "PENDING"
        || doc["response"]["provider_refund_id"]
            .as_str()
            .is_none_or(|v| v.trim().is_empty())
    {
        return Err(Error::Data);
    }
    let status = match doc["verified_terminal_status"].as_str() {
        Some("SUCCEEDED") => RefundStatus::Succeeded,
        Some("FAILED") => RefundStatus::Failed,
        _ => return Err(Error::Data),
    };
    let mut settlement = tx.begin().await?;
    match apply_result(
        store,
        &mut settlement,
        id,
        r,
        doc.clone(),
        Outcome::Provider(status),
    )
    .await
    {
        Ok(result) => {
            settlement.commit().await?;
            Ok(result)
        }
        Err(_) => {
            settlement.rollback().await?;
            apply_result(
                store,
                tx,
                id,
                r,
                doc,
                Outcome::Provider(RefundStatus::Pending),
            )
            .await
        }
    }
}

enum Outcome {
    Provider(RefundStatus),
    BeforeSubmission(&'static str, String),
}

async fn apply_result(
    store: &Store,
    tx: &mut Transaction<'_, Sqlite>,
    id: &str,
    r: &Record,
    mut doc: Value,
    outcome: Outcome,
) -> Result<Value> {
    let (status, failure_code, failure_message) = match &outcome {
        Outcome::Provider(status) => (
            status,
            "PROVIDER_REFUND_FAILED",
            "payment provider rejected the refund",
        ),
        Outcome::BeforeSubmission(code, message) => {
            (&RefundStatus::Failed, *code, message.as_str())
        }
    };
    let mut order = admin_order(store, tx, &r.order_id).await?;
    if order["user_id"] != r.user_id {
        return Err(Error::Data);
    }
    let previous = order["status"].as_str().ok_or(Error::Data)?.to_owned();
    let stamp = now();
    let (state, event, ticket_status) = match status {
        RefundStatus::Succeeded => ("SUCCEEDED", "REFUND_COMPLETED", "RESOLVED"),
        RefundStatus::Failed => ("FAILED", "REFUND_FAILED", "PENDING_ADMIN"),
        RefundStatus::Pending => ("PENDING", "REFUND_PROCESSING", "IN_PROGRESS"),
    };
    doc["response"]["status"] = state.into();
    match status {
        RefundStatus::Pending => order["status"] = "REFUND_PENDING".into(),
        RefundStatus::Succeeded | RefundStatus::Failed => {
            let success = *status == RefundStatus::Succeeded;
            settle_refund_funds(
                tx,
                id,
                &r.order_id,
                &r.user_id,
                if success {
                    HoldSettlement::Capture
                } else {
                    HoldSettlement::Release
                },
            )
            .await
            .map_err(|_| Error::OrderUnavailable)?;
            if success {
                let response = doc["response"].as_object_mut().ok_or(Error::Data)?;
                response.remove("error_code");
                response.remove("error_message");
                settled_refund::apply_local_targets(
                    &mut order,
                    &doc["targets"],
                    doc["response"]["reason"].as_str().ok_or(Error::Data)?,
                )?;
                doc["response"]["settled_at"] = json!(stamp);
            } else {
                doc["response"]["error_message"] = failure_message.into();
                doc["response"]["error_code"] = failure_code.into();
                order["status"] = "REFUND_FAILED".into();
                order["failed_at"] = json!(stamp);
                order["failed_reason"] = failure_message.into();
            }
        }
    }
    order["updated_at"] = json!(stamp);
    store.save_fulfillment_record(tx, &order, &previous).await?;
    save(
        store,
        tx,
        id,
        r,
        &doc,
        (stamp + RETRY_INTERVAL).timestamp_micros(),
        false,
    )
    .await?;
    if r.status != state {
        let raw: String = sqlx::query_scalar(
            "SELECT document FROM support_tickets WHERE id=? AND user_id=? AND order_id=?",
        )
        .bind(&r.ticket_id)
        .bind(&r.user_id)
        .bind(&r.order_id)
        .fetch_one(&mut **tx)
        .await?;
        let mut ticket: Value = serde_json::from_str(&raw).map_err(|_| Error::Data)?;
        if ticket["refund_id"] != id {
            return Err(Error::Data);
        }
        if !matches!(ticket["status"].as_str(), Some("CLOSED" | "CANCELLED")) {
            ticket["status"] = ticket_status.into();
            if *status == RefundStatus::Succeeded {
                ticket["resolved_at"] = json!(stamp);
            }
        }
        detail::save_activity(tx, &r.ticket_id, &mut ticket, true, stamp).await?;
        detail::append_message(
            tx,
            &r.ticket_id,
            json!({"author_role":"SYSTEM","kind":"SYSTEM","event_type":event,
            "event_data":json!({"refund_id":id,"status":state}).to_string()}),
            stamp,
        )
        .await?;
    }
    Ok(doc["response"].clone())
}

pub(in crate::user_directory) async fn sweep(store: &Store) -> Result<()> {
    let at = now();
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM ticket_payment_refunds WHERE status IN ('RESERVED','SUBMITTING','PENDING')
        AND next_check_us<=? AND (status<>'RESERVED' OR created_at_us<=?)
        ORDER BY next_check_us,id LIMIT 32",
    )
    .bind(at.timestamp_micros())
    .bind((at - RETRY_INTERVAL).timestamp_micros())
    .fetch_all(&store.0)
    .await?;
    for id in ids {
        if run(store, &id).await.is_err() {
            eprintln!("Payment refund reconciliation deferred");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn terminal_receipt_survives_interrupted_local_settlement() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let store = Store::open(&path).await.unwrap();
        let user = uuid::Uuid::now_v7().to_string();
        let order = uuid::Uuid::now_v7().to_string();
        let id = "refund";
        let mut tx = store.0.begin().await.unwrap();
        sqlx::query(
            "INSERT INTO users(id,email,password_hash,role) VALUES(?,'member@example.test','fixture','user')",
        )
        .bind(&user)
        .execute(&mut *tx)
        .await
        .unwrap();
        let order_doc = json!({"id":order,"user_id":user,"status":"REFUNDING","principal_amount":2,"payment_type":"stripe","order_type":"balance"});
        store
            .store_payment_record(&mut tx, "order", &order_doc, 1, None)
            .await
            .unwrap();
        let ticket = json!({"id":"ticket","user_id":user,"order_id":order,"category":"REFUND","status":"IN_PROGRESS","refund_id":id});
        sqlx::query("INSERT INTO support_tickets(id,document,updated_us) VALUES('ticket',?,1)")
            .bind(ticket.to_string())
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::query("INSERT INTO refund_fund_reservations(refund_id,order_id,user_id,fingerprint,base_points,bonus_points,expired_offset,affiliate_points) VALUES(?,?,?,'fixture','0','0','0','0')")
            .bind(id).bind(&order).bind(&user).execute(&mut *tx).await.unwrap();
        let doc = json!({"id":id,"order_id":order,"user_id":user,"response":{"id":id,"ticket_id":"ticket","status":"SUBMITTING","reason":"fixture"},
            "targets":{"target_principal_amount":2,"target_fee_amount":0,"target_refund_fee_amount":0,"target_base_points":0,"target_bonus_points":0,"target_affiliate_points":0}});
        let envelope = store.seal_refund(&doc, id, &order, &user).unwrap();
        sqlx::query("INSERT INTO ticket_payment_refunds(id,order_id,user_id,ticket_id,attempt,status,created_at_us,envelope,next_check_us,query_in_flight) VALUES(?,?,?,'ticket',1,'SUBMITTING',1,?,2,1)")
            .bind(id).bind(&order).bind(&user).bind(envelope).execute(&mut *tx).await.unwrap();
        sqlx::query("CREATE TRIGGER interrupt_order BEFORE UPDATE ON payment_history_records WHEN NEW.status='REFUNDED' BEGIN SELECT RAISE(ABORT,'fixture'); END")
            .execute(&mut *tx).await.unwrap();
        tx.commit().await.unwrap();
        // Loss of the first response changes the order to pending; a later
        // failed query must leave that result intact and keep the reservation.
        let unknown = accept_receipt(&store, id, 2, true, None)
            .await
            .ok()
            .unwrap();
        assert_eq!(unknown["status"], "PENDING");
        assert_eq!(unknown["error_code"], "PROVIDER_SUBMISSION_UNCERTAIN");
        sqlx::query(
            "UPDATE ticket_payment_refunds SET next_check_us=3, query_in_flight=1 WHERE id=?",
        )
        .bind(id)
        .execute(&store.0)
        .await
        .unwrap();
        assert!(accept_receipt(&store, id, 3, false, None).await.is_err());
        let mut db = store.0.acquire().await.unwrap();
        let (record, after_query) = load(&store, &mut db, id).await.ok().unwrap();
        assert!(!record.query_in_flight);
        assert_eq!(after_query["response"], unknown);
        drop(db);
        sqlx::query(
            "UPDATE ticket_payment_refunds SET next_check_us=4, query_in_flight=1 WHERE id=?",
        )
        .bind(id)
        .execute(&store.0)
        .await
        .unwrap();
        let late = RefundReceipt {
            id: "late".into(),
            status: RefundStatus::Failed,
        };
        assert_eq!(
            accept_receipt(&store, id, 3, false, Some(late))
                .await
                .ok()
                .unwrap(),
            unknown
        );
        let receipt = RefundReceipt {
            id: "re_fixture".into(),
            status: RefundStatus::Succeeded,
        };
        let pending = accept_receipt(&store, id, 4, false, Some(receipt))
            .await
            .ok()
            .unwrap();
        assert_eq!(pending["status"], "PENDING");
        assert_eq!(pending["provider_refund_id"], "re_fixture");
        assert_eq!(pending["error_code"], "REFUND_SETTLEMENT_RETRY");
        let prior: Option<String> =
            sqlx::query_scalar("SELECT settlement FROM refund_fund_reservations WHERE refund_id=?")
                .bind(id)
                .fetch_one(&store.0)
                .await
                .unwrap();
        assert!(prior.is_none());
        drop(store);
        let store = Store::open(&path).await.unwrap();
        sqlx::query("DROP TRIGGER interrupt_order")
            .execute(&store.0)
            .await
            .unwrap();
        for _ in 0..2 {
            let done = query(&store, id).await.ok().unwrap();
            assert_eq!(done["status"], "SUCCEEDED");
            assert!(done.get("error_code").is_none());
        }
        let (settlement,events):(String,i64)=sqlx::query_as("SELECT settlement,(SELECT count(*) FROM support_ticket_messages WHERE ticket_id='ticket' AND document->>'event_type'='REFUND_COMPLETED') FROM refund_fund_reservations WHERE refund_id=?")
            .bind(id).fetch_one(&store.0).await.unwrap();
        assert_eq!((settlement.as_str(), events), ("capture", 1));
    }
    #[test]
    fn recovery_requires_a_receipt_after_idempotency_expires() {
        let submitted = DateTime::from_timestamp(1_000_000, 0).unwrap();
        let after = submitted + chrono::Duration::days(1);
        assert!(can_query(
            None,
            &json!(submitted),
            after - chrono::Duration::seconds(1)
        ));
        assert!(!can_query(Some(" "), &json!(submitted), after));
        assert!(can_query(Some("re_fixture"), &json!(submitted), after));
        assert!(!can_query(None, &Value::Null, after));
    }
}
