use super::{Error, Result, Store, opening::Opening};
use axum::http::request::Parts;
use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use serde_json::{Number, Value, json};
use sqlx::{Sqlite, Transaction};
use uuid::Uuid;

#[derive(sqlx::FromRow)]
struct Terms {
    group_id: String,
    price: String,
    stock_quantity: Option<i64>,
    stock_frozen: i64,
    validity_days: i64,
    validity_unit: String,
    reset_card_count: i64,
    reset_card_validity_days: i64,
    platform: String,
}

pub(super) async fn buy(
    store: &Store,
    tx: &mut Transaction<'_, Sqlite>,
    owner: &str,
    plan: &str,
    cfg: &Value,
    zone: Tz,
    request: &Parts,
) -> Result<(Value, Value)> {
    let terms=sqlx::query_as::<_,Terms>("SELECT group_id,price,stock_quantity,stock_frozen,validity_days,validity_unit,reset_card_count,reset_card_validity_days,group_platform AS platform FROM admin_payment_plan_catalog WHERE id=?")
        .bind(plan).fetch_one(&mut **tx).await?;
    let summary = crate::auth::wallet_summary(tx, owner).await?;
    let available = summary["available_balance"]
        .as_number()
        .ok_or(Error::Data)?;
    let units = |number: &Number| {
        crate::decimal::Decimal::magnitude(number)
            .ok_or(Error::Protected("INVALID_AMOUNT", "invalid amount"))?
            .units(8)
            .ok_or(Error::Data)
    };
    let amount: Number = terms.price.parse().map_err(|_| Error::Data)?;
    let price = units(&amount)?;
    if available.as_str().starts_with('-') || units(available)? < price {
        return Err(Error::Protected(
            "INSUFFICIENT_PLATFORM_POINTS",
            "insufficient platform points for subscription",
        ));
    }
    if terms
        .stock_quantity
        .is_some_and(|total| terms.stock_frozen >= total)
    {
        return Err(Error::OrderArchiveConflict(
            "PLAN_SOLD_OUT",
            "subscription plan is sold out",
        ));
    }
    let pending:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pending_subscriptions WHERE user_id=? AND platform=? COLLATE NOCASE AND status='PENDING')")
        .bind(owner).bind(&terms.platform).fetch_one(&mut **tx).await?;
    if pending {
        return Err(Error::OrderArchiveConflict(
            "SUBSCRIPTION_PLATFORM_PENDING_EXISTS",
            "a pending subscription already exists for this platform",
        ));
    }
    let Opening {
        id: order,
        trade,
        code,
        created: now,
        mut doc,
    } = Opening::new(tx, owner, cfg, zone, request).await?;
    let days = terms
        .validity_days
        .checked_mul(match terms.validity_unit.as_str() {
            "week" | "weeks" => 7,
            "month" | "months" => 30,
            _ => 1,
        })
        .ok_or(Error::Data)?;
    let wallet = json!({"order_type":"subscription","payment_type":"wallet","status":"PAID",
        "amount":amount,"wallet_amount":amount,"pay_amount":0,"wallet_only":true,"gateway_base_amount":0,
        "fee_rate":0,"principal_amount":0,"fee_amount":0,"base_points":0,"bonus_points":0,
        "credited_points":0,"currency":"","plan_id":plan,"subscription_group_id":terms.group_id,"subscription_days":days,
        "subscription_reset_card_count":terms.reset_card_count,"subscription_reset_card_validity_days":terms.reset_card_validity_days,"paid_at":now});
    doc.as_object_mut()
        .ok_or(Error::Data)?
        .extend(wallet.as_object().ok_or(Error::Data)?.clone());
    store
        .store_payment_record(tx, "order", &doc, now.timestamp_micros(), None)
        .await
        .map_err(|_| Error::OrderUnavailable)?;
    let hold = crate::wallet::reserve_subscription_order(tx, owner, &order, &trade, plan)
        .await
        .map_err(|_| Error::OrderUnavailable)?;
    let (bonus, recharge): (String, String) = sqlx::query_as(
        "SELECT bonus_amount,recharge_amount FROM subscription_hold_ledger WHERE hold_id=?",
    )
    .bind(&hold)
    .fetch_one(&mut **tx)
    .await?;
    // Hold ledger debits use a negative sign. Receipts show the amount spent.
    for (key, value) in [
        ("wallet_bonus_amount", bonus),
        ("wallet_recharge_amount", recharge),
    ] {
        doc[key] = Value::Number(
            value
                .trim_start_matches('-')
                .parse()
                .map_err(|_| Error::Data)?,
        );
    }
    let mut receipt = store
        .fulfill_subscription_entitlement(tx, &order, zone)
        .await
        .map_err(|_| Error::OrderUnavailable)?;
    let completed = DateTime::<Utc>::from(std::time::SystemTime::now());
    doc["status"] = "COMPLETED".into();
    doc["completed_at"] = json!(completed);
    doc["updated_at"] = json!(completed);
    store.save_fulfillment_record(tx, &doc, "PAID").await?;
    let audit = json!({"id":Uuid::now_v7().to_string(),"order_id":order,"action":"SUBSCRIPTION_SUCCESS","operator":"system",
        "detail":json!({"rechargeCode":code,"creditedAmount":amount,"principalAmount":0,"basePoints":0,
            "bonusPoints":0,"creditedPoints":0,"affiliateRebatePoints":0,"payAmount":0}).to_string(),"created_at":completed});
    store
        .store_payment_record(tx, "audit", &audit, completed.timestamp_micros(), None)
        .await
        .map_err(|_| Error::OrderUnavailable)?;
    receipt["order_id"] = order.into();
    receipt["result_type"] = "order_created".into();
    for key in [
        "amount",
        "pay_amount",
        "wallet_amount",
        "wallet_bonus_amount",
        "wallet_recharge_amount",
        "gateway_base_amount",
        "wallet_only",
        "fee_rate",
        "principal_amount",
        "fee_amount",
        "base_points",
        "bonus_points",
        "credited_points",
        "affiliate_rebate_points",
        "status",
        "payment_type",
        "out_trade_no",
        "currency",
        "expires_at",
    ] {
        receipt[key] = doc[key].clone();
    }
    Ok((receipt, doc))
}
