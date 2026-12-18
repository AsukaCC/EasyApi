use super::{Error, Result, Store};
use crate::groups::{point_number, point_units};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::SqliteConnection;

#[derive(sqlx::FromRow)]
struct Targets {
    id: String,
    owner: String,
    principal: String,
    fee: String,
    charge: String,
    base: String,
    bonus: String,
    affiliate: String,
}

impl Targets {
    fn apply(&self, doc: &mut Value, reason: &str) -> Result<()> {
        let amount = |raw: &str, scale| {
            point_units(raw, scale)
                .ok()
                .filter(|n| *n >= 0)
                .ok_or(Error::OrderUnavailable)
        };
        let principal = amount(&self.principal, 2)?;
        let fee = amount(&self.fee, 2)?;
        let gateway = principal + fee - amount(&self.charge, 2)?;
        if !(0..10_i128.pow(20)).contains(&gateway) {
            return Err(Error::OrderUnavailable);
        }
        let original = |key: &str| {
            doc[key]
                .as_number()
                .and_then(|n| point_units(n.as_str(), 2).ok())
                .filter(|v| *v > 0)
        };
        let full = original("principal_amount").or_else(|| original("gateway_base_amount"))
            == Some(principal);
        doc["status"] = if full {
            "REFUNDED"
        } else {
            "PARTIALLY_REFUNDED"
        }
        .into();
        for (key, n, scale) in [
            ("refund_amount", principal, 2),
            ("refunded_principal_amount", principal, 2),
            ("refunded_fee_amount", fee, 2),
            ("refunded_gateway_amount", gateway, 2),
            ("reversed_base_points", amount(&self.base, 8)?, 8),
            ("reversed_bonus_points", amount(&self.bonus, 8)?, 8),
            ("reversed_affiliate_points", amount(&self.affiliate, 8)?, 8),
        ] {
            doc[key] = point_number(n, scale).into();
        }
        doc["refund_reason"] = reason.into();
        doc["refund_at"] = json!(DateTime::<Utc>::from(std::time::SystemTime::now()));
        doc["updated_at"] = doc["refund_at"].clone();
        let map = doc.as_object_mut().ok_or(Error::Data)?;
        map.remove("failed_at");
        map.remove("failed_reason");
        Ok(())
    }
}

pub(super) fn apply_local_targets(order: &mut Value, targets: &Value, reason: &str) -> Result<()> {
    let n = |k: &str| {
        targets[k]
            .as_number()
            .map(ToString::to_string)
            .ok_or(Error::Data)
    };
    Targets {
        id: String::new(),
        owner: String::new(),
        principal: n("target_principal_amount")?,
        fee: n("target_fee_amount")?,
        charge: n("target_refund_fee_amount")?,
        base: n("target_base_points")?,
        bonus: n("target_bonus_points")?,
        affiliate: n("target_affiliate_points")?,
    }
    .apply(order, reason)
}

pub(in crate::user_directory) async fn repair_order(
    store: &Store,
    db: &mut SqliteConnection,
    order: &str,
    owner: &str,
) -> Result<()> {
    let mut doc = super::admin_order(store, db, order).await?;
    if doc["user_id"] != owner {
        return Err(Error::Data);
    }
    let active:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM legacy_payment_refunds WHERE order_id=?1 AND status IN ('REQUESTED','RESERVED','SUBMITTING','PENDING')
        UNION ALL SELECT 1 FROM ticket_payment_refunds WHERE order_id=?1 AND status IN ('RESERVED','SUBMITTING','PENDING'))").bind(order).fetch_one(&mut *db).await?;
    if active {
        return Ok(());
    }
    let (id,latest_owner,envelope):(String,String,Option<Vec<u8>>)=sqlx::query_as("SELECT id,user_id,envelope FROM (
        SELECT id,user_id,NULL envelope,created_at_us FROM legacy_payment_refunds WHERE order_id=?1 AND status='SUCCEEDED'
        UNION ALL SELECT id,user_id,envelope,created_at_us FROM ticket_payment_refunds WHERE order_id=?1 AND status='SUCCEEDED')
        ORDER BY created_at_us DESC,id DESC LIMIT 1").bind(order).fetch_one(&mut *db).await?;
    if latest_owner != owner {
        return Err(Error::Data);
    }
    let previous = doc["status"].as_str().ok_or(Error::Data)?.to_owned();
    if let Some(envelope) = envelope {
        let refund = store
            .open_refund(&envelope, &id, order, owner)
            .map_err(|_| Error::Data)?;
        if refund["response"]["status"] != "SUCCEEDED" {
            return Err(Error::Data);
        }
        apply_local_targets(
            &mut doc,
            &refund["targets"],
            refund["response"]["reason"].as_str().ok_or(Error::Data)?,
        )?;
        return store.save_fulfillment_record(db, &doc, &previous).await;
    }
    let targets=sqlx::query_as::<_,Targets>("SELECT id,user_id owner,target_principal_amount principal,target_fee_amount fee,target_refund_fee_amount charge,target_base_points base,target_bonus_points bonus,target_affiliate_points affiliate FROM legacy_payment_refunds WHERE id=? AND order_id=?").bind(&id).bind(order).fetch_one(&mut *db).await?;
    if targets.owner != owner {
        return Err(Error::Data);
    }
    let recovery = store
        .refund_recovery(db, &targets.id, order, owner)
        .await
        .map_err(|_| {
            Error::CancelDependency(
                "REFUND_RECONCILIATION_UNAVAILABLE",
                "refund recovery record is unavailable",
            )
        })?;
    targets.apply(&mut doc, recovery["reason"].as_str().ok_or(Error::Data)?)?;
    store.save_fulfillment_record(db, &doc, &previous).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_partial_receipt_uses_cumulative_targets() {
        let mut order = json!({"principal_amount":10,"refunded_principal_amount":4,"refunded_gateway_amount":4});
        let targets = json!({"target_principal_amount":6,"target_fee_amount":0.35,"target_refund_fee_amount":0.10,
            "target_base_points":60,"target_bonus_points":2,"target_affiliate_points":0.3});
        assert!(apply_local_targets(&mut order, &targets, "fixture").is_ok());
        assert_eq!(order["status"], "PARTIALLY_REFUNDED");
        assert_eq!(order["refunded_principal_amount"], 6);
        assert_eq!(order["refunded_gateway_amount"].to_string(), "6.25");
    }

    #[test]
    fn cumulative_targets_replace_stale_totals_at_full_precision() {
        let targets = Targets {
            id: "refund".into(),
            owner: "member".into(),
            principal: "10.01".into(),
            fee: "0.35".into(),
            charge: "0.30".into(),
            base: "1234567890.00000001".into(),
            bonus: "0.00000009".into(),
            affiliate: "0.00000001".into(),
        };
        let mut order = json!({"gateway_base_amount":10.01,"refunded_principal_amount":1,"failed_reason":"old"});
        assert!(targets.apply(&mut order, "reason").is_ok());
        assert_eq!(order["status"], "REFUNDED");
        assert_eq!(order["refunded_gateway_amount"].to_string(), "10.06");
        assert_eq!(
            order["reversed_base_points"].to_string(),
            "1234567890.00000001"
        );
        assert!(order.get("failed_reason").is_none());
        order["principal_amount"] = 20.into();
        assert!(targets.apply(&mut order, "reason").is_ok());
        assert_eq!(order["status"], "PARTIALLY_REFUNDED");
        assert_eq!(order["refund_amount"].to_string(), "10.01");
    }
}
