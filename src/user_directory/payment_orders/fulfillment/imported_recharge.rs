//! Reconcile the independent wallet, voucher and rebate commits made by Go
//! before completing a migrated recharge in the local write transaction.
use super::{Amount, Error, Record, Result, Store};
use futures_util::TryStreamExt;
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;

fn conflict() -> Error {
    Error::OrderArchiveConflict(
        "RECHARGE_HISTORY_CONFLICT",
        "Recharge history does not match the order",
    )
}

#[derive(Default)]
pub(super) struct Prior {
    pub base: bool,
    pub bonus: bool,
    pub rebate: bool,
    pub success: bool,
}

async fn voucher_used(db: &mut SqliteConnection, doc: &Value, owner: &str) -> Result<bool> {
    let Some(code) = doc["recharge_code"].as_str().filter(|s| !s.is_empty()) else {
        return Ok(false);
    };
    let original = doc["__archive_v1"].get("source_recharge_voucher");
    if original.is_some_and(|v| v["status"] == "used" && v["owner_matches"] != true) {
        return Err(conflict());
    }
    let current: Option<(String, Option<String>, bool)> = sqlx::query_as(
        "SELECT id,used_by,EXISTS(SELECT 1 FROM consumed_redeem_ids c WHERE c.id=r.id)
         FROM redeem_codes r WHERE code=?",
    )
    .bind(code)
    .fetch_optional(&mut *db)
    .await?;
    if let Some((id, by, consumed)) = &current {
        if original
            .and_then(|v| v["id"].as_str())
            .is_some_and(|saved| saved != id)
            || (*consumed && by.as_deref() != Some(owner))
        {
            return Err(conflict());
        }
        if *consumed {
            return Ok(true);
        }
    }
    match original {
        Some(Value::Null) => Ok(false),
        Some(saved) if saved["status"] == "used" && saved["owner_matches"] == true => Ok(true),
        Some(saved) if saved["status"].is_string() && saved["status"] != "used" => {
            let id = saved["id"].as_str().ok_or_else(conflict)?;
            let consumed: bool =
                sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM consumed_redeem_ids WHERE id=?)")
                    .bind(id)
                    .fetch_one(db)
                    .await?;
            if consumed { Err(conflict()) } else { Ok(false) }
        }
        _ => Err(conflict()),
    }
}

pub(super) async fn reconcile(
    store: &Store,
    db: &mut SqliteConnection,
    doc: &mut Value,
    base: Amount,
    bonus: Amount,
) -> Result<Prior> {
    let id = doc["id"].as_str().ok_or_else(conflict)?;
    let owner = doc["user_id"].as_str().ok_or_else(conflict)?;
    let source = doc["__archive_v1"]["source"]
        .as_str()
        .ok_or_else(conflict)?;
    let certified: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM legacy_payment_order_manifest o
        JOIN legacy_wallet_history_manifest w USING(singleton,source_id)
        JOIN legacy_point_manifest p USING(singleton,source_id)
        JOIN legacy_grant_manifest g USING(singleton,source_id)
        JOIN certified_affiliate_rebate_import a USING(singleton,source_id)
        JOIN installation i USING(singleton) WHERE i.native_dispatch=0 AND o.source_id=? AND w.records=p.records)")
        .bind(source).fetch_one(&mut *db).await?;
    if !certified || !doc["completed_at"].is_null() {
        return Err(conflict());
    }
    let mut prior = Prior::default();
    let base_key = Sha256::digest(format!("wallet-payment-base:{id}"));
    let bonus_key = Sha256::digest(format!("wallet-payment-bonus:{id}"));
    let rows: Vec<(bool,bool,bool,String,String,String)> = sqlx::query_as(
        "WITH candidates(id) AS (
           SELECT transaction_id FROM legacy_wallet_idempotency WHERE digest IN (?1,?2)
           UNION SELECT h.id FROM legacy_wallet_history h JOIN legacy_point_details p USING(id)
                 WHERE h.source_id=?3 AND h.action='credit' AND p.source_type='payment_order')
         SELECT coalesce(k.digest=?1,0),coalesce(k.digest=?2,0),
                h.user_id=?4 AND h.source_id=?3 AND h.action='credit' AND p.source_type='payment_order',
                h.amount,p.recharge_amount,p.bonus_amount
         FROM candidates c JOIN legacy_wallet_history h USING(id) JOIN legacy_point_details p USING(id)
         LEFT JOIN legacy_wallet_idempotency k ON k.transaction_id=c.id LIMIT 3")
        .bind(&base_key[..]).bind(&bonus_key[..]).bind(id).bind(owner).fetch_all(&mut *db).await?;
    let zero = Amount::default().text();
    for (base_key, bonus_key, identity, amount, recharge, gifts) in rows {
        if identity
            && base_key
            && base.units() > 0
            && amount == base.text()
            && recharge == amount
            && gifts == zero
        {
            prior.base = true;
        } else if identity
            && bonus_key
            && bonus.units() > 0
            && amount == bonus.text()
            && gifts == amount
            && recharge == zero
        {
            prior.bonus = true;
        } else {
            return Err(conflict());
        }
    }
    let grant: Option<(String,String)> = sqlx::query_as(
        "SELECT id,original_amount FROM wallet_bonus_grants WHERE user_id=? AND source_type='payment_order' AND source_id=?")
        .bind(owner).bind(id).fetch_optional(&mut *db).await?;
    if prior.bonus != grant.is_some() || prior.bonus && !prior.base {
        return Err(conflict());
    }
    if doc["bonus_grant_id"]
        .as_str()
        .is_some_and(|saved| !grant.as_ref().is_some_and(|(id, _)| id == saved))
        || grant
            .as_ref()
            .is_some_and(|(_, value)| *value != bonus.text())
    {
        return Err(conflict());
    }
    let outstanding = !prior.base || bonus.units() > 0 && !prior.bonus;
    if outstanding && voucher_used(db, doc, owner).await? {
        prior.base = true;
        prior.bonus = true;
    }

    let mut rows = sqlx::query_as::<_, Record>(
        "SELECT * FROM payment_history_records WHERE kind='audit' AND parent=?",
    )
    .bind(id)
    .fetch(&mut *db);
    let mut applied = false;
    while let Some(row) = rows.try_next().await? {
        let audit = row.open_internal(store)?;
        if audit["order_id"] != id {
            return Err(conflict());
        }
        match audit["action"].as_str() {
            Some("AFFILIATE_REBATE_APPLIED" | "AFFILIATE_REBATE_SKIPPED") => {
                if prior.rebate {
                    return Err(conflict());
                }
                applied = audit["action"] == "AFFILIATE_REBATE_APPLIED";
                prior.rebate = true;
            }
            Some("RECHARGE_SUCCESS") => prior.success = true,
            _ => (),
        }
    }
    drop(rows);
    let ledger: Vec<(Option<String>,String)> = sqlx::query_as(
        "SELECT source_user_id,amount FROM user_affiliate_ledger WHERE source_order_id=? AND action='accrue' LIMIT 2")
        .bind(id).fetch_all(db).await?;
    let recorded = super::points(doc, "affiliate_rebate_points")?;
    let consistent = match ledger.as_slice() {
        [] => !applied && recorded.units() == 0,
        [(Some(user), value)] => {
            applied
                && user == owner
                && recorded.units() > 0
                && Amount::from_decimal_text(value) == Some(recorded)
        }
        _ => false,
    };
    if !consistent
        || (prior.rebate || prior.success) && (!prior.base || bonus.units() > 0 && !prior.bonus)
    {
        return Err(conflict());
    }
    if let Some((id, _)) = grant {
        doc["bonus_grant_id"] = id.into();
    }
    Ok(prior)
}
