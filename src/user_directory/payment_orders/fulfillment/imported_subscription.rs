use super::{Amount, Error, Record, Result, Store, add, audit_attempt, points};
use crate::wallet::{HoldSettlement, SubscriptionWalletResult};
use axum::http::StatusCode;
use futures_util::TryStreamExt;
use serde_json::{Value, json};
use sqlx::{Acquire, Sqlite, SqliteConnection, Transaction};

/// A completed recovery returns whether to send the first success notification.
pub(super) async fn recover(
    store: &Store,
    tx: &mut Transaction<'_, Sqlite>,
    doc: &mut Value,
    previous: &str,
    zone: chrono_tz::Tz,
) -> Result<bool> {
    let id = doc["id"].as_str().ok_or(Error::Data)?.to_owned();
    let archive = &doc["__archive_v1"];
    let source = archive["source"].as_str().ok_or(Error::Data)?;
    let known: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM legacy_payment_order_manifest
         JOIN legacy_hold_manifest USING(singleton,source_id)
         JOIN legacy_stock_manifest USING(singleton,source_id)
         JOIN legacy_pending_manifest USING(singleton,source_id)
         JOIN legacy_reset_card_manifest USING(singleton,source_id)
         WHERE source_id=? AND legacy_stock_manifest.orders=legacy_payment_order_manifest.orders)
         AND EXISTS(SELECT 1 FROM current_order_inventory i WHERE id=? AND plan_id IS ?
         AND inventory_status=?)
         AND EXISTS(SELECT 1 FROM users WHERE id=? AND deleted_at IS NULL)
         AND NOT EXISTS(SELECT 1 FROM legacy_payment_refunds WHERE order_id=?)",
    )
    .bind(source)
    .bind(&id)
    .bind(doc["plan_id"].as_str())
    .bind(archive["inventory_status"].as_str())
    .bind(doc["user_id"].as_str())
    .bind(&id)
    .fetch_one(&mut **tx)
    .await?;
    if !known {
        return Err(Error::OrderUnavailable);
    }
    let group = doc["subscription_group_id"]
        .as_str()
        .ok_or(Error::Protected(
            "INVALID_STATUS",
            "missing subscription info",
        ))?;
    if doc["subscription_days"].is_null() {
        return Err(Error::Protected(
            "INVALID_STATUS",
            "missing subscription info",
        ));
    }
    let active: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM groups WHERE id=? AND status='active' AND deleted_at IS NULL)",
    )
    .bind(group)
    .fetch_one(&mut **tx)
    .await?;
    if !active {
        return Err(Error::OrderCreate(
            StatusCode::INTERNAL_SERVER_ERROR,
            "",
            "subscription group no longer exists or inactive",
        ));
    }
    let audits = assignment_audits(store, tx, &id).await?;
    match settle_wallet(tx, doc, audits.late_debit, HoldSettlement::Capture).await? {
        SubscriptionWalletResult::Released => {
            return Err(Error::OrderCreate(
                StatusCode::INTERNAL_SERVER_ERROR,
                "",
                "wallet-only subscription hold has already been released",
            ));
        }
        SubscriptionWalletResult::LateDebit(overdraft) if !audits.late_debit => {
            audit_attempt(
                store,
                tx,
                &id,
                "LATE_PAYMENT_WALLET_REDEBIT",
                "system",
                json!({"walletAmount":doc["wallet_amount"],"overdraftAmount":overdraft.number()}),
            )
            .await?;
        }
        _ => (),
    }
    let recovered_note = crate::subscriptions::fulfill_imported_payment_grant(
        tx,
        doc,
        audits.assigned || audits.success,
        zone,
    )
    .await
    .map_err(settlement_error)?
    .ok_or(Error::OrderArchiveConflict(
        "SUBSCRIPTION_PLATFORM_PENDING_EXISTS",
        "a pending subscription already exists for this platform",
    ))?;
    consume_inventory(tx, doc).await?;
    if !audits.assigned && !audits.success {
        audit_attempt(store, tx, &id, "SUBSCRIPTION_ASSIGNED", "system",
            json!({"groupID":group,"validityDays":doc["subscription_days"],"recoveredFromNote":recovered_note})).await?;
    }
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
    if matches!(
        archive["inventory_status"].as_str(),
        Some("RESERVED" | "RELEASED")
    ) {
        doc["__archive_v1"]["inventory_status"] = "CONSUMED".into();
    }
    doc["status"] = "COMPLETED".into();
    doc["updated_at"] = json!(now);
    doc["completed_at"] = json!(now);
    let order = doc.as_object_mut().ok_or(Error::Data)?;
    order.remove("failed_at");
    order.remove("failed_reason");
    store.save_fulfillment_record(tx, doc, previous).await?;
    if !audits.success {
        audit_attempt(store, tx, &id, "SUBSCRIPTION_SUCCESS", "system",
            json!({"rechargeCode":doc["recharge_code"],"creditedAmount":doc["amount"],
                "principalAmount":doc["principal_amount"],"basePoints":doc["base_points"],
                "bonusPoints":doc["bonus_points"],"creditedPoints":doc["credited_points"],
                "affiliateRebatePoints":doc["affiliate_rebate_points"],"payAmount":doc["pay_amount"]})).await?;
    }
    Ok(!audits.success)
}

/// The grant and its payment have already rolled back. Keep the paid order
/// visible for retry, and release only reservations attributable to this order.
pub(super) async fn record_failure(
    store: &Store,
    tx: &mut Transaction<'_, Sqlite>,
    doc: &mut Value,
    previous: &str,
    reason: &str,
) -> Result<()> {
    let id = doc["id"].as_str().ok_or(Error::Data)?.to_owned();
    if doc["wallet_only"] == true && doc["__archive_v1"]["wallet_hold_id"].is_string() {
        let mut guard = tx.begin().await?;
        let audits = assignment_audits(store, &mut guard, &id).await?;
        match settle_wallet(&mut guard, doc, audits.late_debit, HoldSettlement::Release).await {
            Ok(SubscriptionWalletResult::Released) => {
                audit_attempt(store,&mut guard,&id,"SUBSCRIPTION_WALLET_HOLD_RELEASED","system",
                    json!({"holdID":doc["__archive_v1"]["wallet_hold_id"],"amount":doc["wallet_amount"]})).await?;
                guard.commit().await?;
            }
            Ok(_) => guard.commit().await?,
            // A conflicting hold cannot be credited. The order and independently
            // identifiable stock reservation still get the failure disposition.
            Err(Error::OrderUnavailable) => guard.rollback().await?,
            Err(err) => return Err(err),
        }
    }
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
    if doc["__archive_v1"]["inventory_status"] == "RESERVED" {
        let released=sqlx::query("INSERT INTO imported_subscription_stock_releases(order_id,plan_id,released_us)
            SELECT i.id,i.plan_id,? FROM current_order_inventory i
            JOIN current_plan_stock s ON s.id=i.plan_id JOIN managed_payment_plans p ON p.id=i.plan_id
            WHERE i.id=? AND i.plan_id=? AND i.inventory_status='RESERVED' AND s.stock_frozen>0
            AND s.stock_frozen=(SELECT count(*) FROM current_order_inventory WHERE plan_id=i.plan_id AND inventory_status='RESERVED')")
            .bind(now.timestamp_micros()).bind(&id).bind(doc["plan_id"].as_str()).execute(&mut **tx).await?;
        if released.rows_affected() == 1 {
            doc["__archive_v1"]["inventory_status"] = "RELEASED".into();
        }
    }
    doc["status"] = "FAILED".into();
    doc["failed_at"] = json!(now);
    doc["updated_at"] = json!(now);
    doc["failed_reason"] = reason.into();
    store.save_fulfillment_record(tx, doc, previous).await?;
    audit_attempt(
        store,
        tx,
        &id,
        "FULFILLMENT_FAILED",
        "system",
        json!({"reason":reason}),
    )
    .await?;
    Ok(())
}

async fn consume_inventory(db: &mut SqliteConnection, doc: &Value) -> Result<()> {
    let previous = doc["__archive_v1"]["inventory_status"]
        .as_str()
        .ok_or(Error::Data)?;
    let current_plan = doc["plan_id"].as_str();
    if let Some(plan) = current_plan {
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM managed_payment_plans WHERE id=?)")
                .bind(plan)
                .fetch_one(&mut *db)
                .await?;
        if !exists {
            return Err(Error::OrderArchiveConflict(
                "PLAN_NOT_AVAILABLE",
                "subscription plan no longer exists",
            ));
        }
    }
    if matches!(previous, "NONE" | "CONSUMED") {
        return Ok(());
    }
    let plan = doc["plan_id"].as_str().ok_or(Error::OrderArchiveConflict(
        "PLAN_NOT_AVAILABLE",
        "subscription order has no plan",
    ))?;
    let (quantity, frozen, legacy_frozen, reservations): (Option<i64>,i64,i64,i64) = sqlx::query_as(
        "SELECT p.stock_quantity,p.stock_frozen,l.stock_frozen,
         (SELECT count(*) FROM current_order_inventory WHERE plan_id=p.id AND inventory_status='RESERVED')
         FROM admin_payment_plan_catalog p JOIN current_plan_stock l USING(id) WHERE p.id=?",
    ).bind(plan).fetch_optional(&mut *db).await?.ok_or(Error::OrderUnavailable)?;
    if legacy_frozen != reservations || (previous == "RESERVED" && legacy_frozen <= 0) {
        return Err(Error::OrderArchiveConflict(
            "PLAN_INVENTORY_CONFLICT",
            "frozen subscription inventory is missing",
        ));
    }
    if quantity.is_some_and(|q| q <= 0 || q < frozen || (previous == "RELEASED" && q == frozen)) {
        return Err(Error::OrderArchiveConflict(
            "PLAN_SOLD_OUT",
            "subscription plan is sold out",
        ));
    }
    let us = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    sqlx::query("INSERT INTO imported_subscription_stock_consumptions(order_id,plan_id,previous_status,consumed_us) VALUES(?,?,?,?)")
        .bind(doc["id"].as_str()).bind(plan).bind(previous).bind(us).execute(&mut *db).await?;
    if quantity.is_some() {
        sqlx::query("UPDATE managed_payment_plans SET stock_quantity=stock_quantity-1,updated_us=? WHERE id=?")
            .bind(us).bind(plan).execute(db).await?;
    }
    Ok(())
}

async fn settle_wallet(
    db: &mut SqliteConnection,
    doc: &Value,
    late_debit_audit: bool,
    action: HoldSettlement,
) -> Result<SubscriptionWalletResult> {
    let wallet = points(doc, "wallet_amount")?;
    let bonus = points(doc, "wallet_bonus_amount")?;
    let recharge = points(doc, "wallet_recharge_amount")?;
    if add(bonus, recharge)? != wallet {
        return Err(Error::OrderUnavailable);
    }
    let hold = &doc["__archive_v1"]["wallet_hold_id"];
    let id = doc["id"].as_str();
    if wallet == Amount::default() {
        let unlinked: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM current_order_wallet_holds WHERE purpose='subscription_order' AND reference_id=?)")
            .bind(id).fetch_one(db).await?;
        if hold.is_null()
            && !unlinked
            && doc["wallet_only"] == false
            && points(doc, "pay_amount")? > Amount::default()
        {
            return Ok(SubscriptionWalletResult::Captured);
        }
        return Err(Error::OrderUnavailable);
    }
    let pay = points(doc, "pay_amount")?;
    let price = points(doc, "amount")?;
    let consistent = match doc["wallet_only"].as_bool() {
        Some(true) => pay == Amount::default() && wallet == price,
        Some(false) => pay > Amount::default() && wallet <= price,
        None => false,
    };
    if !consistent {
        return Err(Error::OrderUnavailable);
    }
    crate::wallet::ImportedSubscriptionPayment {
        owner: doc["user_id"].as_str().ok_or(Error::Data)?,
        order: id.ok_or(Error::Data)?,
        source: doc["__archive_v1"]["source"].as_str().ok_or(Error::Data)?,
        hold: hold.as_str().ok_or(Error::OrderUnavailable)?,
        amount: wallet,
        recharge,
        bonus,
        wallet_only: doc["wallet_only"] == true,
        late_debit_audit,
    }
    .settle(db, action)
    .await
    .map_err(settlement_error)
}

fn settlement_error(err: anyhow::Error) -> Error {
    if err.downcast_ref::<sqlx::Error>().is_some() {
        Error::Data
    } else {
        Error::OrderUnavailable
    }
}

#[derive(Default)]
struct Audits {
    assigned: bool,
    success: bool,
    late_debit: bool,
}

async fn assignment_audits(store: &Store, db: &mut SqliteConnection, id: &str) -> Result<Audits> {
    let mut rows = sqlx::query_as::<_, Record>(
        "SELECT * FROM payment_history_records WHERE kind='audit' AND parent=?",
    )
    .bind(id)
    .fetch(db);
    let mut audits = Audits::default();
    while let Some(row) = rows.try_next().await? {
        let audit = row.open_internal(store)?;
        if audit["order_id"] != id {
            return Err(Error::OrderUnavailable);
        }
        match audit["action"].as_str() {
            Some("SUBSCRIPTION_SUCCESS") => audits.success = true,
            Some("SUBSCRIPTION_ASSIGNED") => audits.assigned = true,
            Some("LATE_PAYMENT_WALLET_REDEBIT") => audits.late_debit = true,
            _ => (),
        }
    }
    Ok(audits)
}
