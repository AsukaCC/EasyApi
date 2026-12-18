use super::{Error, Result, Store, admin_order, refund_detail, settled_refund, ticket_refund};
use crate::{
    groups::point_units,
    payment_config::stripe_refund::{RefundReceipt, RefundStatus, StripeRefund},
    wallet::{HoldSettlement, settle_imported_affiliate_reversal, settle_imported_refund_points},
};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::{Acquire, Sqlite, Transaction};

fn unavailable() -> Error {
    Error::CancelDependency(
        "REFUND_RECONCILIATION_UNAVAILABLE",
        "refund reconciliation is unavailable",
    )
}

fn zero_points(base: &str, bonus: &str, offset: &str) -> bool {
    matches!((point_units(base,8),point_units(bonus,8),point_units(offset,8)),(Ok(0),Ok(b),Ok(o)) if b>=0 && b==o)
}

#[derive(sqlx::FromRow)]
struct Record {
    user_id: String,
    ticket_id: Option<String>,
    wallet_hold_id: Option<String>,
    status: String,
    base_points: String,
    bonus_points: String,
    bonus_expired_offset: String,
    gateway_amount: String,
    currency: String,
    created_at_us: i64,
    submitted_at_us: Option<i64>,
    updated_at_us: i64,
}

async fn load(tx: &mut Transaction<'_, Sqlite>, id: &str, order: &str) -> Result<Record> {
    sqlx::query_as("SELECT user_id,ticket_id,wallet_hold_id,status,base_points,bonus_points,bonus_expired_offset,gateway_amount,currency,created_at_us,submitted_at_us,updated_at_us FROM legacy_payment_refunds WHERE id=? AND order_id=?")
        .bind(id).bind(order).fetch_one(&mut **tx).await.map_err(Into::into)
}

async fn response(
    store: &Store,
    tx: &mut Transaction<'_, Sqlite>,
    id: &str,
    order: &str,
    r: &Record,
) -> Result<Value> {
    let identity = json!({"id":r.ticket_id,"user_id":r.user_id,"order_id":order});
    refund_detail::for_ticket(store, tx, &identity, id)
        .await?
        .ok_or_else(unavailable)
}

pub(super) async fn query(store: &Store, id: &str, order: &str) -> Result<Value> {
    reconcile(store, id, order, Trigger::Order).await
}

pub(in crate::user_directory) async fn for_ticket(
    store: &Store,
    id: &str,
    order: &str,
) -> Result<Value> {
    // Explicit ticket reconciliation may claim a new reservation immediately.
    reconcile(store, id, order, Trigger::Ticket).await
}

const RETRY_INTERVAL: chrono::Duration = chrono::Duration::minutes(2);

#[derive(Clone, Copy)]
enum Trigger {
    Order,
    Ticket,
    Background(i64),
}

impl Trigger {
    fn ready(self, record: &Record) -> bool {
        match (record.status.as_str(), self) {
            ("RESERVED", Self::Background(cutoff)) => record.created_at_us <= cutoff,
            ("RESERVED", Self::Ticket) => true,
            ("SUBMITTING", Self::Background(cutoff)) => {
                record.submitted_at_us.is_none_or(|t| t <= cutoff)
            }
            ("SUBMITTING" | "PENDING", _) => true,
            _ => false,
        }
    }

    fn deferred(self, recovery: &Value, now: DateTime<Utc>) -> Result<bool> {
        let Some(attempt) = recovery.get("provider_attempt") else {
            return Ok(false);
        };
        let until = attempt["until_us"].as_i64().ok_or_else(unavailable)?;
        let active = attempt["in_flight"].as_bool().ok_or_else(unavailable)?;
        Ok(now.timestamp_micros() < until && (active || matches!(self, Self::Background(_))))
    }
}

enum Resolution {
    Provider(RefundReceipt),
    SubmissionUncertain,
    BeforeSubmission(&'static str, String),
}

// A migrated PENDING or SUBMITTING refund can be queried before this service
// has ever sent it. Pin the channel on that first query without changing the
// original submission time used for provider idempotency windows.
async fn claim(
    store: &Store,
    tx: &mut Transaction<'_, Sqlite>,
    record: &mut Record,
    recovery: &mut Value,
    field: &str,
    channel: Value,
    now: DateTime<Utc>,
) -> Result<()> {
    if super::refund_recovery::CHANNEL_FIELDS
        .iter()
        .any(|key| *key != field && recovery.get(*key).is_some())
    {
        return Err(unavailable());
    }
    let first = record.status == "RESERVED";
    if recovery.get(field).is_some_and(|saved| saved != &channel) {
        return Err(unavailable());
    }
    if first {
        if recovery["provider_request_id"]
            .as_str()
            .is_none_or(|s| s.trim().is_empty())
        {
            return Err(unavailable());
        }
        record.status = "SUBMITTING".into();
        record.submitted_at_us = Some(now.timestamp_micros());
        recovery["first_local_submission_us"] = now.timestamp_micros().into();
    }
    recovery[field] = channel;
    recovery["provider_attempt"] =
        json!({"until_us":(now + RETRY_INTERVAL).timestamp_micros(), "in_flight":true});
    let id = recovery["id"].as_str().ok_or(Error::Data)?;
    let order = recovery["order_id"].as_str().ok_or(Error::Data)?;
    record.updated_at_us = now
        .timestamp_micros()
        .max(record.updated_at_us.checked_add(1).ok_or(Error::Data)?);
    save_recovery(store, tx, id, order, &record.user_id, recovery).await?;
    sqlx::query(
        "UPDATE legacy_payment_refunds SET status=?,submitted_at_us=?,updated_at_us=? WHERE id=?",
    )
    .bind(&record.status)
    .bind(record.submitted_at_us)
    .bind(record.updated_at_us)
    .bind(id)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn save_recovery(
    store: &Store,
    tx: &mut Transaction<'_, Sqlite>,
    id: &str,
    order: &str,
    owner: &str,
    recovery: &Value,
) -> Result<()> {
    let envelope = store
        .seal_refund(recovery, id, order, owner)
        .map_err(|_| unavailable())?;
    sqlx::query("UPDATE refund_recovery_records SET envelope=? WHERE refund_id=?")
        .bind(envelope)
        .bind(id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn reconcile(store: &Store, id: &str, order: &str, trigger: Trigger) -> Result<Value> {
    use crate::user_directory::provider_directory::managed;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let mut record = load(&mut tx, id, order).await?;
    if !trigger.ready(&record) {
        return response(store, &mut tx, id, order, &record).await;
    }
    let doc = admin_order(store, &mut tx, order).await?;
    if doc["user_id"] != record.user_id {
        return Err(Error::Data);
    }
    let mut recovery = store
        .refund_recovery(&mut tx, id, order, &record.user_id)
        .await
        .map_err(|_| unavailable())?;
    if recovery.get("verified_terminal_status").is_some() {
        let result = settle_verified(store, &mut tx, id, order, &record, recovery).await?;
        tx.commit().await?;
        return Ok(result);
    }
    let now = DateTime::<Utc>::from(std::time::SystemTime::now());
    if trigger.deferred(&recovery, now)? {
        return response(store, &mut tx, id, order, &record).await;
    }
    let first = record.status == "RESERVED";
    let binding = if first
        && doc["payment_trade_no"]
            .as_str()
            .is_none_or(|s| s.trim().is_empty())
    {
        Err((
            "MISSING_TRADE_NO",
            "payment order has no provider trade number",
        ))
    } else {
        super::provider_binding::refund(store, &mut tx, &doc)
            .await?
            .map_err(|message| ("PROVIDER_UNAVAILABLE", message))
    };
    let official_config = match &binding {
        Ok(provider)
            if matches!(
                provider.key.as_str(),
                "airwallex" | "alipay" | "wxpay" | "stripe"
            ) =>
        {
            Some(
                managed::official_config(store, &mut tx, &provider.id, &provider.key)
                    .await?
                    .ok_or_else(unavailable)?,
            )
        }
        _ => None,
    };
    let official_failure = official_config.as_ref().and_then(|config| {
        config.official_refund_failure(&doc["__archive_v1"]["provider_snapshot"])
    });
    if !first && official_failure.is_some() {
        // An earlier request may already have reached this merchant.
        return Err(unavailable());
    }
    if first {
        if record.submitted_at_us.is_some()
            || recovery.get("first_local_submission_us").is_some()
            || recovery["provider_refund_id"]
                .as_str()
                .is_some_and(|s| !s.trim().is_empty())
        {
            return Err(unavailable());
        }
        let failure = match &binding {
            Ok(provider) if provider.key == "easypay" => {
                managed::easypay_refund_failure(
                    store,
                    &mut tx,
                    &provider.id,
                    doc["__archive_v1"]["provider_snapshot"]["merchant_id"]
                        .as_str()
                        .unwrap_or_default(),
                )
                .await?
            }
            Ok(_) => official_failure,
            Err((code, message)) => Some((*code, (*message).to_owned())),
        };
        if let Some((code, message)) = failure {
            finish(
                store,
                &mut tx,
                id,
                order,
                &record,
                recovery,
                Resolution::BeforeSubmission(code, message),
            )
            .await?;
            let result = response(store, &mut tx, id, order, &record).await?;
            tx.commit().await?;
            return Ok(result);
        }
    }
    let snapshot = &doc["__archive_v1"]["provider_snapshot"];
    let binding = binding.map_err(|_| unavailable())?;
    let instance = binding.id.as_str();
    let provider = binding.key.as_str();
    if provider == "easypay"
        && !first
        && managed::easypay_query_config(store, &mut tx, instance)
            .await?
            .is_some()
    {
        return Err(Error::Protected(
            "REFUND_QUERY_UNSUPPORTED",
            "this payment provider does not support refund status query",
        ));
    }
    if doc["payment_trade_no"]
        .as_str()
        .is_none_or(|s| s.trim().is_empty())
    {
        return Err(unavailable());
    }
    if provider == "airwallex" {
        if doc["currency"] != record.currency {
            return Err(unavailable());
        }
        let config = official_config.ok_or_else(unavailable)?;
        let bound = super::airwallex::refund::Order::bind(&doc, instance, &config)
            .map_err(|_| unavailable())?;
        let channel = serde_json::to_value(&bound).map_err(|_| unavailable())?;
        claim(
            store,
            &mut tx,
            &mut record,
            &mut recovery,
            "airwallex_order",
            channel,
            now,
        )
        .await?;
        tx.commit().await?;
        let receipt = bound
            .perform(
                &config,
                &record.gateway_amount,
                recovery["provider_request_id"].as_str().unwrap_or(""),
                recovery["provider_refund_id"].as_str().unwrap_or(""),
                if first {
                    recovery["reason"].as_str().unwrap_or("")
                } else {
                    "refund status recovery"
                },
            )
            .await
            .ok();
        return accept_receipt(store, id, order, &record, first, receipt).await;
    }
    if provider == "wxpay" {
        use super::wxpay::refund::{Call, Order};
        if record.currency != "CNY" {
            return Err(unavailable());
        }
        let config = official_config.ok_or_else(unavailable)?;
        let bound = Order::bind(&doc, instance, &config).map_err(|_| unavailable())?;
        let channel = json!({"instance":instance,"order":bound});
        claim(
            store,
            &mut tx,
            &mut record,
            &mut recovery,
            "wxpay_order",
            channel,
            now,
        )
        .await?;
        tx.commit().await?;
        let receipt = bound
            .perform(
                &config,
                Call {
                    amount: &record.gateway_amount,
                    request: recovery["provider_request_id"].as_str().unwrap_or(""),
                    saved: recovery["provider_refund_id"].as_str().unwrap_or(""),
                    reason: recovery["reason"].as_str().unwrap_or(""),
                    first,
                },
            )
            .await
            .ok();
        return accept_receipt(store, id, order, &record, first, receipt).await;
    }
    if provider == "alipay" {
        use super::alipay::refund;
        if record.currency != "CNY" || doc["currency"] != "CNY" {
            return Err(unavailable());
        }
        let config = official_config.ok_or_else(unavailable)?;
        let app = config.field("appId").trim();
        if app.is_empty()
            || snapshot["merchant_app_id"]
                .as_str()
                .is_some_and(|v| !v.trim().is_empty() && !v.trim().eq_ignore_ascii_case(app))
        {
            return Err(unavailable());
        }
        let external = doc["out_trade_no"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(unavailable)?;
        let request_id = refund::request_identity(
            recovery["provider_request_id"].as_str().unwrap_or(""),
            recovery["provider_refund_id"].as_str().unwrap_or(""),
            first,
        )
        .ok_or_else(unavailable)?
        .to_owned();
        claim(
            store,
            &mut tx,
            &mut record,
            &mut recovery,
            "alipay_app_id",
            app.into(),
            now,
        )
        .await?;
        tx.commit().await?;
        let receipt = refund::perform(
            &config,
            app,
            external,
            &request_id,
            &record.gateway_amount,
            recovery["reason"].as_str().unwrap_or(""),
            first,
        )
        .await
        .ok();
        return accept_receipt(store, id, order, &record, first, receipt).await;
    }
    if provider != "stripe" {
        return Err(unavailable());
    }
    let mut config = official_config.ok_or_else(unavailable)?;
    let currency = config.refund_currency();
    let secret = config.take_stripe_order_secret().ok_or_else(unavailable)?;
    let channel = json!({"instance": instance, "payment_intent":doc["payment_trade_no"], "currency":currency});
    claim(
        store,
        &mut tx,
        &mut record,
        &mut recovery,
        "stripe_order",
        channel,
        now,
    )
    .await?;
    let call = StripeRefund {
        payment_intent: doc["payment_trade_no"].as_str().ok_or_else(unavailable)?,
        request_id: recovery["provider_request_id"].as_str().unwrap_or_default(),
        amount: &record.gateway_amount,
        currency: &currency,
    };
    let receipt_id = recovery["provider_refund_id"].as_str();
    // Upstream can refresh submitted_at while retrying. Only a locally claimed
    // reservation has a proven first submission time independent of creation.
    let first_submission = record.submitted_at_us.map(|t| {
        t.min(
            recovery["first_local_submission_us"]
                .as_i64()
                .unwrap_or(record.created_at_us),
        )
    });
    let submitted = json!(first_submission.and_then(DateTime::from_timestamp_micros));
    if !ticket_refund::dispatch::can_query(receipt_id, &submitted, now) {
        return Err(unavailable());
    }
    tx.commit().await?;
    let receipt = call.submit_or_query(&secret, receipt_id).await.ok();
    accept_receipt(store, id, order, &record, first, receipt).await
}

async fn accept_receipt(
    store: &Store,
    id: &str,
    order: &str,
    record: &Record,
    first: bool,
    receipt: Option<RefundReceipt>,
) -> Result<Value> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let current = load(&mut tx, id, order).await?;
    if current.user_id != record.user_id {
        return Err(Error::Data);
    }
    if record.updated_at_us != current.updated_at_us || current.status != record.status {
        return response(store, &mut tx, id, order, &current).await;
    }
    let mut recovery = store
        .refund_recovery(&mut tx, id, order, &current.user_id)
        .await
        .map_err(|_| unavailable())?;
    if recovery["provider_attempt"]["in_flight"] != true {
        return response(store, &mut tx, id, order, &current).await;
    }
    if receipt.is_none() && !first {
        // A failed query leaves the previous result and all holds intact. An
        // operator can retry immediately; the worker waits out the interval.
        recovery["provider_attempt"]["in_flight"] = false.into();
        save_recovery(store, &mut tx, id, order, &current.user_id, &recovery).await?;
        tx.commit().await?;
        return Err(unavailable());
    }
    recovery
        .as_object_mut()
        .ok_or(Error::Data)?
        .remove("provider_attempt");
    let receipt = match receipt {
        Some(receipt) if receipt.status != RefundStatus::Pending => receipt,
        pending => {
            let result = pending.map_or(Resolution::SubmissionUncertain, Resolution::Provider);
            finish(store, &mut tx, id, order, &current, recovery, result).await?;
            let result = response(store, &mut tx, id, order, &current).await?;
            tx.commit().await?;
            return Ok(result);
        }
    };
    // Keep the verified receipt even if a later wallet or order write rolls back.
    recovery["verified_terminal_status"] = if receipt.status == RefundStatus::Succeeded {
        "SUCCEEDED"
    } else {
        "FAILED"
    }
    .into();
    recovery["provider_refund_id"] = receipt.id.into();
    recovery["error_code"] = "REFUND_SETTLEMENT_RETRY".into();
    recovery["error_message"] = "provider result received, local settlement pending".into();
    save_recovery(store, &mut tx, id, order, &current.user_id, &recovery).await?;
    sqlx::query("UPDATE legacy_payment_refunds SET status='PENDING',updated_at_us=? WHERE id=?")
        .bind(
            current
                .updated_at_us
                .checked_add(1)
                .ok_or(Error::Data)?
                .max(DateTime::<Utc>::from(std::time::SystemTime::now()).timestamp_micros()),
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let current = load(&mut tx, id, order).await?;
    if current.status != "PENDING" {
        return response(store, &mut tx, id, order, &current).await;
    }
    let result = settle_verified(store, &mut tx, id, order, &current, recovery).await?;
    tx.commit().await?;
    Ok(result)
}

async fn settle_verified(
    store: &Store,
    tx: &mut Transaction<'_, Sqlite>,
    id: &str,
    order: &str,
    r: &Record,
    recovery: Value,
) -> Result<Value> {
    if r.status != "PENDING" {
        return Err(Error::Data);
    }
    let status = match recovery["verified_terminal_status"].as_str() {
        Some("SUCCEEDED") => RefundStatus::Succeeded,
        Some("FAILED") => RefundStatus::Failed,
        _ => return Err(Error::Data),
    };
    let receipt = RefundReceipt {
        id: recovery["provider_refund_id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or(Error::Data)?
            .into(),
        status,
    };
    let mut settlement = tx.begin().await?;
    if finish(
        store,
        &mut settlement,
        id,
        order,
        r,
        recovery,
        Resolution::Provider(receipt),
    )
    .await
    .is_ok()
    {
        settlement.commit().await?;
    } else {
        settlement.rollback().await?;
        let mut doc = admin_order(store, tx, order).await?;
        if doc["user_id"] != r.user_id {
            return Err(Error::Data);
        }
        let previous = doc["status"].as_str().ok_or(Error::Data)?.to_owned();
        if previous != "REFUND_PENDING" {
            doc["status"] = "REFUND_PENDING".into();
            doc["updated_at"] = json!(DateTime::<Utc>::from(std::time::SystemTime::now()));
            store.save_fulfillment_record(tx, &doc, &previous).await?;
        }
    }
    response(store, tx, id, order, r).await
}

async fn due_batch(
    db: &sqlx::SqlitePool,
    cursor: &(i64, String),
    stale_before: i64,
) -> sqlx::Result<Vec<(i64, String, String)>> {
    sqlx::query_as("SELECT created_at_us,id,order_id FROM legacy_payment_refunds
        WHERE status IN ('RESERVED','SUBMITTING','PENDING') AND (created_at_us,id)>(?,?) AND (status='PENDING' OR (status='RESERVED' AND created_at_us<=?)
        OR (status='SUBMITTING' AND (submitted_at_us IS NULL OR submitted_at_us<=?)))
        ORDER BY created_at_us,id LIMIT 25")
        .bind(cursor.0).bind(&cursor.1).bind(stale_before).bind(stale_before).fetch_all(db).await
}

pub(super) async fn sweep(store: &Store, cursor: &mut (i64, String)) -> Result<()> {
    let cutoff =
        (DateTime::<Utc>::from(std::time::SystemTime::now()) - RETRY_INTERVAL).timestamp_micros();
    let rows = due_batch(&store.0, cursor, cutoff).await?;
    let last_batch = rows.len() < 25;
    for (created, id, order) in rows {
        *cursor = (created, id.clone());
        if reconcile(store, &id, &order, Trigger::Background(cutoff))
            .await
            .is_err()
        {
            eprintln!("Imported payment refund reconciliation deferred");
        }
    }
    if last_batch {
        *cursor = (i64::MIN, String::new());
    }
    Ok(())
}

async fn finish(
    store: &Store,
    tx: &mut Transaction<'_, Sqlite>,
    id: &str,
    order: &str,
    r: &Record,
    mut recovery: Value,
    result: Resolution,
) -> Result<()> {
    let now = DateTime::<Utc>::from(std::time::SystemTime::now());
    let before_submission = matches!(result, Resolution::BeforeSubmission(..));
    let uncertain = matches!(result, Resolution::SubmissionUncertain);
    let (status, code, message) = match result {
        Resolution::SubmissionUncertain => (
            RefundStatus::Pending,
            "PROVIDER_SUBMISSION_UNCERTAIN",
            "payment provider refund result is unavailable".to_owned(),
        ),
        Resolution::Provider(receipt) => {
            if !receipt.id.trim().is_empty() {
                recovery["provider_refund_id"] = receipt.id.into();
            }
            (
                receipt.status,
                "PROVIDER_REFUND_FAILED",
                "payment provider reported a failed refund".to_owned(),
            )
        }
        Resolution::BeforeSubmission(code, message) => {
            recovery
                .as_object_mut()
                .ok_or(Error::Data)?
                .remove("provider_refund_id");
            (RefundStatus::Failed, code, message)
        }
    };
    let (state, order_state, ticket_state) = match status {
        RefundStatus::Succeeded => ("SUCCEEDED", None, "RESOLVED"),
        RefundStatus::Failed => ("FAILED", Some("REFUND_FAILED"), "PENDING_ADMIN"),
        RefundStatus::Pending => ("PENDING", Some("REFUND_PENDING"), "IN_PROGRESS"),
    };
    let success = status == RefundStatus::Succeeded;
    if status != RefundStatus::Pending {
        let action = if success {
            HoldSettlement::Capture
        } else {
            HoldSettlement::Release
        };
        if r.wallet_hold_id.is_some() {
            settle_imported_refund_points(tx, id, order, &r.user_id, action)
                .await
                .map_err(|_| unavailable())?;
        } else if !zero_points(&r.base_points, &r.bonus_points, &r.bonus_expired_offset) {
            return Err(unavailable());
        }
        settle_imported_affiliate_reversal(tx, id, order, &r.user_id, action)
            .await
            .map_err(|_| unavailable())?;
    }
    if status == RefundStatus::Failed || uncertain {
        recovery["error_code"] = code.into();
        recovery["error_message"] = json!(message);
    } else {
        let map = recovery.as_object_mut().ok_or(Error::Data)?;
        map.remove("error_code");
        map.remove("error_message");
    }
    save_recovery(store, tx, id, order, &r.user_id, &recovery).await?;
    sqlx::query("UPDATE legacy_payment_refunds SET status=?,updated_at_us=?,settled_at_us=CASE WHEN ? THEN ? ELSE settled_at_us END,submitted_at_us=coalesce(submitted_at_us,?) WHERE id=?")
        .bind(state).bind(now.timestamp_micros().max(r.updated_at_us.checked_add(1).ok_or(Error::Data)?)).bind(success).bind(now.timestamp_micros()).bind(before_submission.then_some(now.timestamp_micros())).bind(id).execute(&mut **tx).await?;
    if let Some(order_status) = order_state {
        let mut doc = admin_order(store, tx, order).await?;
        if doc["user_id"] != r.user_id {
            return Err(Error::Data);
        }
        let previous = doc["status"].as_str().ok_or(Error::Data)?.to_owned();
        doc["status"] = order_status.into();
        doc["updated_at"] = json!(now);
        if status == RefundStatus::Failed {
            doc["failed_at"] = json!(now);
            doc["failed_reason"] = message.into();
        } else {
            let map = doc.as_object_mut().ok_or(Error::Data)?;
            map.remove("failed_at");
            map.remove("failed_reason");
        }
        store.save_fulfillment_record(tx, &doc, &previous).await?;
    } else {
        settled_refund::repair_order(store, tx, order, &r.user_id).await?;
    }
    if let Some(ticket) = r.ticket_id.as_deref() {
        let raw: Option<String> = sqlx::query_scalar(
            "SELECT document FROM support_tickets WHERE id=? AND user_id=? AND order_id=?",
        )
        .bind(ticket)
        .bind(&r.user_id)
        .bind(order)
        .fetch_optional(&mut **tx)
        .await?;
        if let Some(raw) = raw {
            let mut doc: Value = serde_json::from_str(&raw).map_err(|_| Error::Data)?;
            if status == RefundStatus::Failed
                && !matches!(
                    doc["status"].as_str(),
                    Some("IN_PROGRESS" | "PENDING_ADMIN")
                )
            {
                return Ok(());
            }
            doc["refund_id"] = id.into();
            doc["refund_decision"] = "APPROVED".into();
            if !matches!(doc["status"].as_str(), Some("CLOSED" | "CANCELLED")) {
                doc["status"] = ticket_state.into();
                if success {
                    doc["resolved_at"] = json!(now);
                }
            }
            crate::user_directory::tickets::detail::save_activity(tx, ticket, &mut doc, true, now)
                .await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    async fn reserved_fixture(
        path: &std::path::Path,
        submitted: Option<i64>,
    ) -> (Store, String, String) {
        let store = Store::open(path).await.unwrap();
        let user = uuid::Uuid::now_v7().to_string();
        let order = uuid::Uuid::now_v7().to_string();
        let mut tx = store.0.begin().await.unwrap();
        sqlx::query(
            "INSERT INTO users(id,email,password_hash,role) VALUES(?,'owner@example.test','fixture','user')",
        )
        .bind(&user)
        .execute(&mut *tx)
        .await
        .unwrap();
        store.store_payment_record(&mut tx,"order",&json!({"id":order,"user_id":user,"status":"REFUNDING","order_type":"balance","payment_type":"stripe","principal_amount":2}),1,None).await.unwrap();
        sqlx::query(
            "UPDATE wallet_balances SET frozen_recharge_balance='2.00000000' WHERE user_id=?",
        )
        .bind(&user)
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query("INSERT INTO legacy_wallet_holds VALUES('hold',?,'payment_refund','refund','held','2.00000000','0.00000000','2.00000000','0.00000000','0.00000000','0.00000000',1,1)")
            .bind(&user).execute(&mut *tx).await.unwrap();
        sqlx::query("INSERT INTO legacy_hold_openings VALUES(?,'0.00000000','2.00000000','0.00000000','2.00000000',1)")
            .bind(&user).execute(&mut *tx).await.unwrap();
        sqlx::query("INSERT INTO legacy_payment_refunds VALUES('refund',?,?,NULL,'hold','ADMIN','RESERVED','CNY','2','2','0','0','0','2','2.00000000','0.00000000','0.00000000','0.00000000','2','0','0','2.00000000','0.00000000','0.00000000',?,NULL,1,1,NULL)")
            .bind(&order).bind(&user).bind(submitted).execute(&mut *tx).await.unwrap();
        let recovery = json!({"id":"refund","order_id":order,"user_id":user,"reason":"fixture","provider_request_id":"fixture_request"});
        let envelope = store
            .seal_refund(&recovery, "refund", &order, &user)
            .unwrap();
        sqlx::query("INSERT INTO refund_recovery_records VALUES('refund',?)")
            .bind(envelope)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        (store, user, order)
    }

    #[tokio::test]
    async fn reserved_refund_without_trade_number_releases_hold_once() {
        let dir = tempfile::tempdir().unwrap();
        let (store, user, order) = reserved_fixture(&dir.path().join("db"), Some(1)).await;
        assert!(
            reconcile(&store, "refund", &order, Trigger::Background(1))
                .await
                .is_err()
        );
        sqlx::query("UPDATE legacy_payment_refunds SET submitted_at_us=NULL WHERE id='refund'")
            .execute(&store.0)
            .await
            .unwrap();
        sqlx::query("CREATE TRIGGER interrupt_order BEFORE UPDATE ON payment_history_records WHEN NEW.status='REFUND_FAILED' BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&store.0).await.unwrap();
        assert!(
            reconcile(&store, "refund", &order, Trigger::Background(1))
                .await
                .is_err()
        );
        let frozen: String = sqlx::query_scalar(
            "SELECT frozen_recharge_balance FROM wallet_balances WHERE user_id=?",
        )
        .bind(&user)
        .fetch_one(&store.0)
        .await
        .unwrap();
        assert_eq!(frozen, "2.00000000");
        sqlx::query("DROP TRIGGER interrupt_order")
            .execute(&store.0)
            .await
            .unwrap();
        for _ in 0..2 {
            let failed = reconcile(&store, "refund", &order, Trigger::Background(1))
                .await
                .ok()
                .unwrap();
            assert_eq!(failed["status"], "FAILED");
            assert_eq!(failed["error_code"], "MISSING_TRADE_NO");
            assert!(failed.get("provider_refund_id").is_none());
            assert!(failed["submitted_at"].is_string());
        }
        let (available, frozen): (String, String) = sqlx::query_as(
            "SELECT recharge_balance,frozen_recharge_balance FROM wallet_balances WHERE user_id=?",
        )
        .bind(user)
        .fetch_one(&store.0)
        .await
        .unwrap();
        assert_eq!(
            (available.as_str(), frozen.as_str()),
            ("2.00000000", "0.00000000")
        );
    }
    #[tokio::test]
    async fn lost_first_reply_retains_points_and_retries_the_original_request() {
        let dir = tempfile::tempdir().unwrap();
        let (store, user, order) = reserved_fixture(&dir.path().join("db"), None).await;
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await.unwrap();
        let mut record = load(&mut tx, "refund", &order).await.ok().unwrap();
        let mut recovery = store
            .refund_recovery(&mut tx, "refund", &order, &user)
            .await
            .unwrap();
        let now = DateTime::<Utc>::from(std::time::SystemTime::now());
        let channel = json!({"instance":"original","payment_intent":"pi_fixture","currency":"CNY"});
        claim(
            &store,
            &mut tx,
            &mut record,
            &mut recovery,
            "stripe_order",
            channel.clone(),
            now,
        )
        .await
        .ok()
        .unwrap();
        tx.commit().await.unwrap();

        let pending = accept_receipt(&store, "refund", &order, &record, true, None)
            .await
            .ok()
            .unwrap();
        assert_eq!(pending["status"], "PENDING");
        assert_eq!(pending["error_code"], "PROVIDER_SUBMISSION_UNCERTAIN");
        assert!(pending.get("provider_refund_id").is_none());
        let state: (String, String) = sqlx::query_as("SELECT effective_status, frozen_recharge_balance
            FROM current_payment_orders o JOIN wallet_balances w ON o.parent=w.user_id WHERE o.id=?")
            .bind(&order).fetch_one(&store.0).await.unwrap();
        assert_eq!(state, ("REFUND_PENDING".into(), "2.00000000".into()));

        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await.unwrap();
        let mut record = load(&mut tx, "refund", &order).await.ok().unwrap();
        let mut recovery = store
            .refund_recovery(&mut tx, "refund", &order, &user)
            .await
            .unwrap();
        assert_eq!(recovery["provider_request_id"], "fixture_request");
        assert!(recovery.get("provider_attempt").is_none());
        claim(
            &store,
            &mut tx,
            &mut record,
            &mut recovery,
            "stripe_order",
            channel,
            now,
        )
        .await
        .ok()
        .unwrap();
        assert_eq!(record.submitted_at_us, Some(now.timestamp_micros()));
        tx.commit().await.unwrap();
        assert!(
            accept_receipt(&store, "refund", &order, &record, false, None)
                .await
                .is_err()
        );
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await.unwrap();
        let mut recovery = store
            .refund_recovery(&mut tx, "refund", &order, &user)
            .await
            .unwrap();
        assert!(
            Trigger::Background(0)
                .deferred(&recovery, now)
                .ok()
                .unwrap()
        );
        assert!(!Trigger::Order.deferred(&recovery, now).ok().unwrap());
        assert!(
            !Trigger::Background(0)
                .deferred(&recovery, now + RETRY_INTERVAL)
                .ok()
                .unwrap()
        );
        assert_eq!(recovery["error_code"], "PROVIDER_SUBMISSION_UNCERTAIN");
        let channel = recovery["stripe_order"].clone();
        claim(
            &store,
            &mut tx,
            &mut record,
            &mut recovery,
            "stripe_order",
            channel,
            now,
        )
        .await
        .ok()
        .unwrap();
        tx.commit().await.unwrap();
        for _ in 0..2 {
            let receipt = RefundReceipt {
                id: "re_fixture".into(),
                status: RefundStatus::Succeeded,
            };
            let settled = accept_receipt(&store, "refund", &order, &record, false, Some(receipt))
                .await
                .ok()
                .unwrap();
            assert_eq!(settled["status"], "SUCCEEDED");
            assert!(settled.get("error_code").is_none());
        }
        let final_state: (String, String, i64) = sqlx::query_as(
            "SELECT o.effective_status,w.frozen_recharge_balance,
                (SELECT count(*) FROM imported_refund_settlements WHERE hold_id='hold' AND action='capture')
             FROM current_payment_orders o JOIN wallet_balances w ON o.parent=w.user_id WHERE o.id=?",
        ).bind(order).fetch_one(&store.0).await.unwrap();
        assert_eq!(final_state, ("REFUNDED".into(), "0.00000000".into(), 1));
    }

    #[tokio::test]
    async fn saved_terminal_receipt_survives_order_update_failure_and_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let store = Store::open(&path).await.unwrap();
        let user = uuid::Uuid::now_v7().to_string();
        let order = uuid::Uuid::now_v7().to_string();
        let id = uuid::Uuid::now_v7().to_string();
        let mut tx = store.0.begin().await.unwrap();
        sqlx::query(
            "INSERT INTO users(id,email,password_hash,role) VALUES(?,'member@example.test','fixture','user')",
        )
        .bind(&user)
        .execute(&mut *tx)
        .await
        .unwrap();
        store.store_payment_record(&mut tx,"order",&json!({"id":order,"user_id":user,"status":"REFUNDING","order_type":"balance","payment_type":"stripe","principal_amount":2}),1,None).await.unwrap();
        sqlx::query("INSERT INTO legacy_payment_refunds VALUES(?,?,?,NULL,NULL,'ADMIN','SUBMITTING','CNY','2','2','0','0','0','2','0.00000000','0.00000000','0.00000000','0.00000000','2','0','0','0.00000000','0.00000000','0.00000000',1,NULL,1,1,NULL)")
            .bind(&id).bind(&order).bind(&user).execute(&mut *tx).await.unwrap();
        let recovery = json!({"id":id,"order_id":order,"user_id":user,"reason":"fixture"});
        let envelope = store.seal_refund(&recovery, &id, &order, &user).unwrap();
        sqlx::query("INSERT INTO refund_recovery_records(refund_id,envelope) VALUES(?,?)")
            .bind(&id)
            .bind(envelope)
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::query("CREATE TRIGGER interrupt_settlement BEFORE UPDATE ON payment_history_records WHEN NEW.status='REFUNDED' BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&mut *tx).await.unwrap();
        let now = DateTime::<Utc>::from(std::time::SystemTime::now());
        let mut record = load(&mut tx, &id, &order).await.ok().unwrap();
        let channel = json!({"instance":"original","payment_intent":"pi_fixture","currency":"CNY"});
        let mut recovery = recovery;
        claim(
            &store,
            &mut tx,
            &mut record,
            &mut recovery,
            "stripe_order",
            channel.clone(),
            now,
        )
        .await
        .ok()
        .unwrap();
        tx.commit().await.unwrap();
        let abandoned = record;
        drop(store);
        let store = Store::open(&path).await.unwrap();
        let (manual, background) = tokio::join!(
            query(&store, &id, &order),
            reconcile(
                &store,
                &id,
                &order,
                Trigger::Background(now.timestamp_micros())
            )
        );
        for current in [manual, background] {
            assert_eq!(current.ok().unwrap()["status"], "SUBMITTING");
        }
        let mut tx = store.0.begin().await.unwrap();
        let mut recovery = store
            .refund_recovery(&mut tx, &id, &order, &user)
            .await
            .unwrap();
        let mut record = load(&mut tx, &id, &order).await.ok().unwrap();
        assert_eq!(record.submitted_at_us, Some(1));
        assert!(recovery.get("first_local_submission_us").is_none());
        let later = now + RETRY_INTERVAL;
        assert!(!Trigger::Ticket.deferred(&recovery, later).ok().unwrap());
        assert!(
            claim(
                &store,
                &mut tx,
                &mut record,
                &mut recovery,
                "alipay_app_id",
                json!("other"),
                later
            )
            .await
            .is_err()
        );
        let mut changed = channel.clone();
        changed["currency"] = "USD".into();
        assert!(
            claim(
                &store,
                &mut tx,
                &mut record,
                &mut recovery,
                "stripe_order",
                changed,
                later
            )
            .await
            .is_err()
        );
        claim(
            &store,
            &mut tx,
            &mut record,
            &mut recovery,
            "stripe_order",
            channel,
            later,
        )
        .await
        .ok()
        .unwrap();
        assert_eq!(record.updated_at_us, later.timestamp_micros());
        tx.commit().await.unwrap();
        let late_failure = RefundReceipt {
            id: "re_stale".into(),
            status: RefundStatus::Failed,
        };
        let observed = accept_receipt(&store, &id, &order, &abandoned, false, Some(late_failure))
            .await
            .ok()
            .unwrap();
        assert_eq!(observed["status"], "SUBMITTING");
        assert!(observed.get("provider_refund_id").is_none());
        let receipt = RefundReceipt {
            id: "re_fixture".into(),
            status: RefundStatus::Succeeded,
        };
        let pending = accept_receipt(&store, &id, &order, &record, false, Some(receipt))
            .await
            .ok()
            .unwrap();
        assert_eq!(pending["status"], "PENDING");
        assert_eq!(pending["error_code"], "REFUND_SETTLEMENT_RETRY");
        assert_eq!(pending["provider_refund_id"], "re_fixture");
        assert!(pending.get("verified_terminal_status").is_none());
        let state: String =
            sqlx::query_scalar("SELECT effective_status FROM current_payment_orders WHERE id=?")
                .bind(&order)
                .fetch_one(&store.0)
                .await
                .unwrap();
        assert_eq!(state, "REFUND_PENDING");
        drop(store);
        let store = Store::open(&path).await.unwrap();
        sqlx::query("DROP TRIGGER interrupt_settlement")
            .execute(&store.0)
            .await
            .unwrap();
        for _ in 0..2 {
            let settled = query(&store, &id, &order).await.ok().unwrap();
            assert_eq!(settled["status"], "SUCCEEDED");
            assert!(settled.get("error_code").is_none());
        }
        let state: String =
            sqlx::query_scalar("SELECT effective_status FROM current_payment_orders WHERE id=?")
                .bind(order)
                .fetch_one(&store.0)
                .await
                .unwrap();
        assert_eq!(state, "REFUNDED");
    }
    #[tokio::test]
    async fn batch_selects_due_refunds_and_continues_after_equal_timestamps() {
        let db = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::raw_sql("CREATE TABLE legacy_payment_refunds(id TEXT,order_id TEXT,status TEXT,created_at_us INTEGER,submitted_at_us INTEGER);
            INSERT INTO legacy_payment_refunds VALUES
            ('a','order','RESERVED',100,NULL),('b','order','RESERVED',101,NULL),
            ('c','order','SUBMITTING',10,100),('d','order','SUBMITTING',10,101),
            ('e','order','SUBMITTING',10,NULL),('f','order','PENDING',101,101),
            ('g','order','SUCCEEDED',5,NULL),('h','order','FAILED',5,NULL);").execute(&db).await.unwrap();
        let ids = |rows: Vec<(i64, String, String)>| {
            rows.into_iter().map(|(_, id, _)| id).collect::<Vec<_>>()
        };
        assert_eq!(
            ids(due_batch(&db, &(i64::MIN, String::new()), 100)
                .await
                .unwrap()),
            ["c", "e", "a", "f"]
        );
        assert_eq!(
            ids(due_batch(&db, &(10, "c".into()), 100).await.unwrap()),
            ["e", "a", "f"]
        );
    }
    #[test]
    fn missing_hold_requires_zero_net_points() {
        assert!(zero_points("0.00000000", "0.50000000", "0.50000000"));
        assert!(!zero_points("0.00000001", "0.50000000", "0.50000000"));
        assert!(!zero_points("0.00000000", "0.50000000", "0.25000000"));
        assert!(!zero_points("0.00000000", "-1", "-1"));
    }
}
