use super::{AdminCredential, Error, Record, Result, ScopedPermission, Store};
use crate::wallet::{Amount, Balances};
use axum::{
    extract::{Path, State},
    response::Response,
};
use serde_json::{Value, json};
use sqlx::{Acquire, Sqlite, Transaction};
use uuid::Uuid;

mod imported_recharge;
mod imported_subscription;

fn points(doc: &Value, key: &str) -> Result<Amount> {
    let value = doc[key].as_number().ok_or(Error::OrderUnavailable)?;
    crate::groups::point_units(value.as_str(), 8)
        .ok()
        .and_then(Amount::from_units)
        .filter(|n| *n >= Amount::default())
        .ok_or(Error::OrderUnavailable)
}
fn add(left: Amount, right: Amount) -> Result<Amount> {
    Amount::from_units(left.units() + right.units()).ok_or(Error::OrderUnavailable)
}

enum Trigger {
    Balance,
    Provider(chrono_tz::Tz),
    Admin(chrono_tz::Tz),
}

pub(super) async fn confirmed_payment(
    store: &Store,
    id: &str,
    zone: Option<chrono_tz::Tz>,
) -> Result<bool> {
    let tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    attempt(
        store,
        tx,
        id,
        zone.map_or(Trigger::Balance, Trigger::Provider),
    )
    .await
}

pub(super) async fn credit(store: &Store, id: &str) -> Result<bool> {
    confirmed_payment(store, id, None).await
}

pub(in crate::user_directory) async fn admin_retry(
    State(store): State<Store>,
    Path(raw): Path<String>,
    credential: AdminCredential,
    zone: chrono_tz::Tz,
) -> Result<Response> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    credential
        .actor_on(&mut tx, ScopedPermission::PaymentFulfill)
        .await?;
    let id = super::order_id(&raw)?;
    super::available(&mut tx).await?;
    if !attempt(&store, tx, &id, Trigger::Admin(zone)).await? {
        return Err(Error::OrderUnavailable);
    }
    Ok(super::success(json!({"message":"fulfillment retried"})))
}

async fn attempt(
    store: &Store,
    mut tx: Transaction<'_, Sqlite>,
    id: &str,
    trigger: Trigger,
) -> Result<bool> {
    let row = sqlx::query_as::<_, Record>("SELECT * FROM current_payment_orders WHERE id=?")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Error::OrderNotFound)?;
    let mut doc = row.open_internal(store)?;
    let previous = doc["status"].as_str().ok_or(Error::Data)?.to_owned();
    if matches!(trigger, Trigger::Admin(_)) {
        if doc["paid_at"].is_null() {
            return Err(Error::Protected("INVALID_STATUS", "order is not paid"));
        }
        let message = match previous.as_str() {
            "REFUND_REQUESTED" | "REFUND_PENDING" | "REFUNDING" | "PARTIALLY_REFUNDED"
            | "REFUNDED" | "REFUND_FAILED" => Some("refund-related order cannot retry"),
            "COMPLETED" => Some("order already completed"),
            "PAID" | "FAILED" | "RECHARGING" => None,
            _ => Some("only paid, failed, and recoverable recharging orders can retry"),
        };
        if let Some(msg) = message {
            return Err(Error::Protected("INVALID_STATUS", msg));
        }
        audit_attempt(
            store,
            &mut tx,
            id,
            "RECHARGE_RETRY",
            "admin",
            json!({"detail":"admin manual retry"}),
        )
        .await?;
    }
    if previous == "RECHARGING" {
        let updated = doc["updated_at"]
            .as_str()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
            .ok_or(Error::OrderUnavailable)?;
        let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
        if updated > now - chrono::Duration::minutes(5) {
            tx.commit().await?;
            return Err(Error::OrderArchiveConflict(
                "CONFLICT",
                "order is being processed",
            ));
        }
    }
    if previous != "PAID"
        && !(matches!(previous.as_str(), "FAILED" | "RECHARGING") && doc["paid_at"].is_string())
    {
        return Ok(previous == "COMPLETED");
    }
    if let Trigger::Admin(zone) | Trigger::Provider(zone) = trigger
        && doc["order_type"] == "subscription"
        && doc["__archive_v1"]["source"].is_string()
    {
        let mut work = tx.begin().await?;
        let send_notice =
            match imported_subscription::recover(store, &mut work, &mut doc, &previous, zone).await
            {
                Ok(outcome) => {
                    work.commit().await?;
                    outcome
                }
                Err(err) => {
                    work.rollback().await?;
                    match &err {
                        Error::OrderArchiveConflict(_, reason)
                        | Error::OrderCreate(_, _, reason)
                        | Error::Protected(_, reason) => {
                            let mut original = row.open_internal(store)?;
                            imported_subscription::record_failure(
                                store,
                                &mut tx,
                                &mut original,
                                &previous,
                                reason,
                            )
                            .await?;
                        }
                        _ => (),
                    }
                    tx.commit().await?;
                    return Err(err);
                }
            };
        tx.commit().await?;
        if send_notice {
            super::notice::dispatch(store, doc, super::notice::Event::Subscription(zone));
        }
        return Ok(true);
    }
    let migrated = doc["__archive_v1"]["source"]
        .as_str()
        .is_some_and(|id| !id.is_empty());
    let archive = &doc["__archive_v1"];
    let confirmed = if migrated {
        doc["paid_at"]
            .as_str()
            .is_some_and(|s| chrono::DateTime::parse_from_rfc3339(s).is_ok())
    } else {
        match doc["provider_key"].as_str() {
            Some("stripe") => archive["stripe_intent_form"].is_string(),
            Some("easypay") => archive["easypay_payment_confirmed"] == true,
            Some("alipay") => archive["alipay_payment_confirmed"] == true,
            Some("wxpay") => archive["wxpay_payment_confirmed"] == true,
            Some("airwallex") => archive["airwallex_payment_confirmed"] == true,
            _ => false,
        }
    };
    if doc["order_type"] != "balance"
        || !confirmed
        || (!migrated && !crate::affiliates::rebate::source_ready(&mut tx).await?)
    {
        tx.commit().await?;
        return Ok(false);
    }
    // Roll back wallet, grant and rebate writes together before recording the failure.
    let work = tx.begin().await?;
    let notify = match apply_credit(store, work, doc.clone(), &previous, migrated).await {
        Ok(notify) => notify,
        Err(err @ Error::OrderArchiveConflict(_, _)) => return Err(err),
        Err(err) => {
            let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
            doc["status"] = "FAILED".into();
            doc["failed_at"] = json!(now);
            doc["updated_at"] = json!(now);
            doc["failed_reason"] = "wallet fulfillment failed".into();
            store
                .save_fulfillment_record(&mut tx, &doc, &previous)
                .await?;
            audit_attempt(
                store,
                &mut tx,
                id,
                "FULFILLMENT_FAILED",
                "system",
                json!({"reason":"wallet fulfillment failed"}),
            )
            .await?;
            tx.commit().await?;
            return Err(err);
        }
    };
    tx.commit().await?;
    if notify {
        super::notice::dispatch(store, doc, super::notice::Event::Recharge);
    }
    Ok(true)
}

async fn audit_attempt(
    store: &Store,
    db: &mut sqlx::SqliteConnection,
    id: &str,
    action: &str,
    operator: &str,
    detail: Value,
) -> Result<()> {
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
    let audit = json!({"id":Uuid::now_v7(),"order_id":id,"action":action,"operator":operator,"detail":detail.to_string(),"created_at":now});
    store
        .store_payment_record(db, "audit", &audit, now.timestamp_micros(), None)
        .await
        .map_err(|_| Error::OrderUnavailable)
}

async fn apply_credit(
    store: &Store,
    mut tx: Transaction<'_, Sqlite>,
    mut doc: Value,
    previous: &str,
    migrated: bool,
) -> Result<bool> {
    let owner = doc["user_id"].as_str().ok_or(Error::Data)?.to_owned();
    let id = doc["id"].as_str().ok_or(Error::Data)?.to_owned();
    let mut base = points(&doc, "base_points")?;
    let bonus = points(&doc, "bonus_points")?;
    if migrated && base.units() == 0 && bonus.units() == 0 {
        base = points(&doc, "amount")?;
    }
    let credited = add(base, bonus)?;
    let declared = points(&doc, "credited_points")?;
    if base == Amount::default()
        || credited != declared && !(migrated && declared.units() == 0)
        || credited != points(&doc, "amount")?
    {
        return Err(Error::OrderUnavailable);
    }
    let prior = if migrated {
        imported_recharge::reconcile(store, &mut tx, &mut doc, base, bonus).await?
    } else {
        imported_recharge::Prior::default()
    };
    let wallet: Balances = sqlx::query_as("SELECT * FROM wallet_balances WHERE user_id=?")
        .bind(&owner)
        .fetch_one(&mut *tx)
        .await?;
    let [mut recharge, mut gifts, _, _, total] = wallet.amounts().ok_or(Error::OrderUnavailable)?;
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
    let mut additional = Amount::default();
    for (kind, value, posted) in [
        ("recharge", base, prior.base),
        ("bonus", bonus, prior.bonus),
    ] {
        if posted || value == Amount::default() {
            continue;
        }
        additional = add(additional, value)?;
        let id = id.as_str();
        let before = (recharge, gifts);
        if kind == "bonus" {
            gifts = add(gifts, value)?;
            let grant = Uuid::now_v7().to_string();
            sqlx::query("INSERT INTO wallet_bonus_grants(id,user_id,original_amount,remaining_amount,source_type,source_id,status,created_at_us,updated_at_us) VALUES(?1,?2,?3,?3,'payment_order',?4,'active',?5,?5)")
                .bind(&grant).bind(&owner).bind(value.text()).bind(id).bind(now.timestamp_micros()).execute(&mut *tx).await?;
            doc["bonus_grant_id"] = grant.into();
        } else {
            recharge = add(recharge, value)?;
        }
        sqlx::query("INSERT INTO payment_recharge_credits(id,order_id,kind,user_id,amount,recharge_before,recharge_after,bonus_before,bonus_after,created_at_us)
            VALUES(?,?,?,?,?,?,?,?,?,?)").bind(Uuid::now_v7().to_string()).bind(id).bind(kind).bind(&owner).bind(value.text())
            .bind(before.0.text()).bind(recharge.text()).bind(before.1.text()).bind(gifts.text()).bind(now.timestamp_micros()).execute(&mut *tx).await?;
    }
    if additional.units() > 0 {
        sqlx::query("UPDATE wallet_balances SET recharge_balance=?,bonus_balance=?,total_recharged=? WHERE user_id=?")
        .bind(recharge.text()).bind(gifts.text()).bind(add(total,additional)?.text()).bind(&owner).execute(&mut *tx).await?;
        sqlx::query("UPDATE users SET updated_at=? WHERE id=?")
            .bind(now.to_rfc3339())
            .bind(&owner)
            .execute(&mut *tx)
            .await?;
    }
    doc["status"] = "COMPLETED".into();
    doc["completed_at"] = json!(now);
    doc["updated_at"] = json!(now);
    let rebate = if prior.rebate {
        points(&doc, "affiliate_rebate_points")?
    } else {
        // The order contract uses credited points. A reconciled order keeps its original rebate.
        crate::affiliates::rebate::accrue(
            &mut tx,
            &owner,
            crate::affiliates::rebate::Source::Order(&id),
            credited,
            now.timestamp_micros(),
        )
        .await?
    };
    doc["affiliate_rebate_points"] = rebate.number().into();
    let record = doc.as_object_mut().ok_or(Error::Data)?;
    record.remove("failed_at");
    record.remove("failed_reason");
    store
        .save_fulfillment_record(&mut tx, &doc, previous)
        .await?;
    if !prior.rebate {
        let (action, detail) = if rebate > Amount::default() {
            (
                "AFFILIATE_REBATE_APPLIED",
                json!({"baseAmount":credited.number(),"rebateAmount":rebate.number(),"rebateRecipient":"inviter"}),
            )
        } else {
            (
                "AFFILIATE_REBATE_SKIPPED",
                json!({"baseAmount":credited.number(),"reason":"no inviter bound or rebate amount <= 0"}),
            )
        };
        let rebate_audit = json!({"id":Uuid::now_v7(),"order_id":id,"action":action,"operator":"system","detail":detail.to_string(),"created_at":now});
        store
            .store_payment_record(
                &mut tx,
                "audit",
                &rebate_audit,
                now.timestamp_micros(),
                None,
            )
            .await
            .map_err(|_| Error::OrderUnavailable)?;
    }
    if prior.success {
        tx.commit().await?;
        return Ok(false);
    }
    let detail = json!({"rechargeCode":doc["recharge_code"],"creditedAmount":doc["amount"],"principalAmount":doc["principal_amount"],
        "basePoints":doc["base_points"],"bonusPoints":doc["bonus_points"],"creditedPoints":doc["credited_points"],
        "affiliateRebatePoints":doc["affiliate_rebate_points"],"payAmount":doc["pay_amount"]});
    let audit = json!({"id":Uuid::now_v7(),"order_id":id,"action":"RECHARGE_SUCCESS","operator":"system","detail":detail.to_string(),"created_at":now});
    store
        .store_payment_record(&mut tx, "audit", &audit, now.timestamp_micros(), None)
        .await
        .map_err(|_| Error::OrderUnavailable)?;
    tx.commit().await?;
    Ok(true)
}
