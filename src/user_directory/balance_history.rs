use super::{Error, Result, rows::stamp};
use crate::wallet::Amount;
use serde_json::{Number, Value, json};
use sqlx::SqliteConnection;

#[derive(sqlx::FromRow)]
struct Entry {
    id: String,
    action: String,
    amount: String,
    source_id: String,
    notes: String,
    created_at_us: i64,
}

fn amount(raw: &str) -> Result<Number> {
    Amount::parse(raw)
        .filter(|n| n.text() == raw)
        .ok_or(Error::BalanceHistoryData)?;
    raw.parse().map_err(|_| Error::BalanceHistoryData)
}

impl Entry {
    fn dto(self, owner: &str) -> Result<Value> {
        let created = stamp(self.created_at_us)?;
        let mut value = amount(&self.amount)?;
        if self.action == "capture" {
            value = 0.into();
        }
        let code = if self.source_id.is_empty() {
            &self.action
        } else {
            &self.source_id
        };
        Ok(
            json!({"id":self.id,"type":self.action,"value":value,"code":code,"notes":self.notes,"status":"used","used_by":owner,"used_at":created,"created_at":created,"group_id":null,"validity_days":0,"bonus_validity_days":0}),
        )
    }
}

pub(super) async fn read(
    db: &mut SqliteConnection,
    owner: &str,
    page: i64,
    size: i64,
) -> Result<Value> {
    let opening: Option<Option<String>>=sqlx::query_scalar("SELECT w.total_recharged FROM users u LEFT JOIN wallet_balances w ON w.user_id=u.id WHERE u.id=? AND u.deleted_at IS NULL").bind(owner).fetch_optional(&mut *db).await?;
    let recharged = amount(
        &opening
            .ok_or(Error::NotFound)?
            .ok_or(Error::BalanceHistoryData)?,
    )?;
    let mode:Option<(bool,Option<String>,Option<String>)>=sqlx::query_as("SELECT i.native_dispatch,h.source_id,w.source_id FROM installation i LEFT JOIN legacy_usage_manifest h USING(singleton) LEFT JOIN legacy_wallet_history_manifest w USING(singleton) WHERE i.singleton=1").fetch_optional(&mut *db).await?;
    let table = match mode {
        Some((true, None, None)) => "admin_wallet_events",
        Some((false, Some(a), Some(b))) if a == b => "restored_wallet_history",
        _ => return Err(Error::BalanceHistoryData),
    };
    let total: i64 = sqlx::query_scalar(&format!("SELECT (SELECT count(*) FROM {table} WHERE user_id=?1) + (SELECT count(*) FROM wallet_usage_debits WHERE user_id=?1) + (SELECT count(*) FROM local_bonus_point_events WHERE user_id=?1) + (SELECT count(*) FROM subscription_wallet_events WHERE user_id=?1) + (SELECT count(*) FROM payment_recharge_credits WHERE user_id=?1) + (SELECT count(*) FROM redeem_wallet_events WHERE user_id=?1) + (SELECT count(*) FROM refund_wallet_events WHERE user_id=?1) + (SELECT count(*) FROM affiliate_refund_wallet_history WHERE user_id=?1)"))
        .bind(owner)
        .fetch_one(&mut *db)
        .await?;
    // Upstream caps the repository query separately from the pagination envelope.
    let limit = size.min(100);
    let query = format!(
        "SELECT id,action,amount,source_id,notes,created_at_us FROM {table} WHERE user_id=?1
         UNION ALL SELECT d.public_id AS id,'debit',d.amount,coalesce(m.video_meter->>'request_id',m.public_request_id,''),'',d.created_at_us FROM wallet_usage_debits d LEFT JOIN native_usage_history m ON m.key_id=d.key_id AND m.request_tag=d.request_tag AND m.user_id=d.user_id WHERE d.user_id=?1
         UNION ALL SELECT id,action,bonus_amount AS amount,source_id,notes,created_at_us FROM local_bonus_point_events WHERE user_id=?1
         UNION ALL SELECT id,action,amount,source_id,notes,created_at_us FROM subscription_wallet_events WHERE user_id=?1
         UNION ALL SELECT id,action,amount,source_id,notes,created_at_us FROM redeem_wallet_events WHERE user_id=?1
         UNION ALL SELECT id,action,amount,source_id,notes,created_at_us FROM refund_wallet_events WHERE user_id=?1
         UNION ALL SELECT id,action,amount,source_id,notes,created_at_us FROM affiliate_refund_wallet_history WHERE user_id=?1
         UNION ALL SELECT id,action,CASE WHEN recharge_amount='0.00000000' THEN bonus_amount ELSE recharge_amount END,source_id,notes,created_at_us FROM payment_recharge_point_events WHERE user_id=?1
         ORDER BY created_at_us DESC,id DESC LIMIT ?2 OFFSET ?3"
    );
    let entries = sqlx::query_as::<_, Entry>(&query)
        .bind(owner)
        .bind(limit)
        .bind((page - 1) * limit)
        .fetch_all(db)
        .await?;
    let items = entries
        .into_iter()
        .map(|e| e.dto(owner))
        .collect::<Result<Vec<_>>>()?;
    Ok(
        json!({"items":items,"total":total,"page":page,"page_size":size,"pages":1+(total-1).max(0)/size,"total_recharged":recharged}),
    )
}
