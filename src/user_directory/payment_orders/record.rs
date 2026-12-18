use super::{Error, Result, Store};
use chacha20poly1305::{
    XNonce,
    aead::{Aead, Payload},
};
use serde::Serialize;
use serde_json::Value;

#[derive(sqlx::FromRow, Serialize)]
pub(super) struct Record {
    kind: String,
    pub(super) id: String,
    parent: String,
    pub(super) created_us: i64,
    deleted_us: Option<i64>,
    status: String,
    order_type: String,
    payment_type: String,
    email: String,
    name: String,
    trade_no: String,
    #[serde(skip)]
    envelope: Vec<u8>,
    #[serde(skip)]
    #[sqlx(default)]
    cancelled_at: Option<String>,
    #[serde(skip)]
    #[sqlx(default)]
    released_plan_id: Option<String>,
    #[serde(skip)]
    #[sqlx(default)]
    restore_import: bool,
}

/// Authenticated order amounts for the administrator rebate table.
#[derive(sqlx::FromRow)]
pub(crate) struct RebateOrder {
    #[sqlx(flatten)]
    record: Record,
}

impl RebateOrder {
    pub(crate) fn prices(&self, store: &Store) -> Result<(serde_json::Number, serde_json::Number)> {
        let doc = self.record.open_internal(store)?;
        if self.record.kind != "order"
            || doc["id"] != self.record.id
            || doc["user_id"] != self.record.parent
        {
            return Err(Error::OrderUnavailable);
        }
        let price = |name: &str| {
            doc[name]
                .as_number()
                .cloned()
                .ok_or(Error::OrderUnavailable)
        };
        Ok((price("amount")?, price("pay_amount")?))
    }
}

impl Record {
    pub(super) async fn index_paid_date(
        &self,
        db: &mut sqlx::SqliteConnection,
        doc: &Value,
    ) -> Result<()> {
        if self.kind == "order" && self.order_type == "balance" {
            let paid_us = match &doc["paid_at"] {
                Value::Null => None,
                Value::String(t) => Some(
                    chrono::DateTime::parse_from_rfc3339(t)
                        .map_err(|_| Error::OrderUnavailable)?
                        .timestamp_micros(),
                ),
                _ => return Err(Error::OrderUnavailable),
            };
            let updated =
                sqlx::query("UPDATE payment_report_dates SET ready=1,paid_us=? WHERE order_id=?")
                    .bind(paid_us)
                    .bind(&self.id)
                    .execute(db)
                    .await?;
            if updated.rows_affected() != 1 {
                return Err(Error::OrderUnavailable);
            }
        }
        Ok(())
    }

    pub(super) fn before(&self, us: i64, id: &str) -> bool {
        (self.created_us, self.id.as_str()) < (us, id)
    }
    pub(super) fn member_dto(&self, store: &Store, owner: &str) -> Result<Value> {
        if self.parent != owner {
            return Err(Error::OtherOrder);
        }
        self.result_dto(self.open_internal(store)?, true)
    }
    pub(super) fn result_dto(&self, mut doc: Value, member: bool) -> Result<Value> {
        if doc["user_id"].as_str() != Some(self.parent.as_str())
            || doc["id"].as_str() != Some(self.id.as_str())
        {
            return Err(Error::OrderUnavailable);
        }
        let subscription = doc["order_type"] == "subscription";
        doc.as_object_mut()
            .ok_or(Error::OrderUnavailable)?
            .retain(|key, _| match key.as_str() {
                "id"
                | "amount"
                | "pay_amount"
                | "wallet_amount"
                | "wallet_bonus_amount"
                | "wallet_recharge_amount"
                | "gateway_base_amount"
                | "wallet_only"
                | "fee_rate"
                | "principal_amount"
                | "fee_amount"
                | "base_points"
                | "bonus_points"
                | "credited_points"
                | "bonus_tier_snapshot"
                | "bonus_expires_at"
                | "bonus_grant_id"
                | "affiliate_rebate_points"
                | "refund_deadline"
                | "currency"
                | "payment_type"
                | "out_trade_no"
                | "status"
                | "order_type"
                | "created_at"
                | "expires_at"
                | "paid_at"
                | "completed_at"
                | "refund_amount"
                | "refunded_principal_amount"
                | "refunded_fee_amount"
                | "refunded_gateway_amount"
                | "reversed_base_points"
                | "reversed_bonus_points"
                | "reversed_affiliate_points"
                | "refund_reason"
                | "refund_requested_at"
                | "refund_requested_by"
                | "refund_request_reason"
                | "plan_id" => true,
                "user_id" | "provider_instance_id" => member,
                "subscription_group_id"
                | "subscription_days"
                | "subscription_reset_card_count"
                | "subscription_reset_card_validity_days" => subscription,
                _ => false,
            });
        Ok(doc)
    }
    pub(super) fn open(&self, store: &Store) -> Result<Value> {
        let mut doc = self.open_internal(store)?;
        if let Some(row) = doc.as_object_mut() {
            row.remove("__archive_v1");
        }
        Ok(doc)
    }

    pub(super) fn open_internal(&self, store: &Store) -> Result<Value> {
        let (nonce, cipher) = self
            .envelope
            .split_at_checked(24)
            .ok_or(Error::OrderUnavailable)?;
        let aad = serde_json::to_vec(self).map_err(|_| Error::OrderUnavailable)?;
        let bytes = zeroize::Zeroizing::new(
            store
                .1
                .payment_history
                .decrypt(
                    XNonce::from_slice(nonce),
                    Payload {
                        msg: cipher,
                        aad: &aad,
                    },
                )
                .map_err(|_| Error::OrderUnavailable)?,
        );
        let mut doc: Value = serde_json::from_slice(&bytes).map_err(|_| Error::OrderUnavailable)?;
        if let Some(t) = &self.cancelled_at {
            if doc["status"] != "PENDING" {
                return Err(Error::OrderUnavailable);
            }
            doc["status"] = "CANCELLED".into();
            doc["updated_at"] = t.as_str().into();
            if self.released_plan_id.is_some() {
                doc["__archive_v1"]["inventory_status"] = "RELEASED".into();
            }
        }
        Ok(doc)
    }
}

impl Store {
    pub(crate) async fn held_order_document(
        &self,
        db: &mut sqlx::SqliteConnection,
        order: &str,
    ) -> anyhow::Result<(Value, String)> {
        use anyhow::ensure;
        let r=sqlx::query_as::<_,Record>("SELECT * FROM payment_history_records WHERE kind='order' AND id=? AND deleted_us IS NULL")
            .bind(order).fetch_one(&mut *db).await?;
        let (hold, plan, owner, trade): (String, String, String, String) = sqlx::query_as(
            "SELECT id,plan_id,user_id,trade_no FROM subscription_order_holds WHERE order_id=?",
        )
        .bind(order)
        .fetch_one(&mut *db)
        .await?;
        let doc = r
            .open_internal(self)
            .map_err(|_| anyhow::anyhow!("invalid payment order snapshot"))?;
        ensure!(
            r.status == "PAID"
                && r.parent == owner
                && r.trade_no == trade
                && doc["id"] == order
                && doc["plan_id"] == plan
                && doc["user_id"] == owner
                && doc["out_trade_no"] == trade
                && doc["status"] == "PAID"
                && doc["order_type"] == "subscription"
                && doc["payment_type"] == "wallet",
            "wallet order and hold disagree"
        );
        Ok((doc, hold))
    }
    #[cfg(feature = "legacy-postgres")]
    /// Install only an offline, allowlisted admin projection, not a payment command.
    pub async fn import_payment_history_record(
        &self,
        db: &mut sqlx::SqliteConnection,
        kind: &str,
        doc: &Value,
        created_us: i64,
        deleted_us: Option<i64>,
    ) -> anyhow::Result<()> {
        self.store_payment_record(db, kind, doc, created_us, deleted_us)
            .await
    }

    pub(crate) async fn store_payment_record(
        &self,
        db: &mut sqlx::SqliteConnection,
        kind: &str,
        doc: &Value,
        created_us: i64,
        deleted_us: Option<i64>,
    ) -> anyhow::Result<()> {
        use anyhow::{Context, ensure};
        ensure!(
            matches!(kind, "order" | "audit"),
            "invalid payment record kind"
        );
        let text = |k: &str| doc[k].as_str().unwrap_or("").to_owned();
        let id = text("id");
        let parent = text(if kind == "order" {
            "user_id"
        } else {
            "order_id"
        });
        ensure!(
            uuid::Uuid::parse_str(&id).is_ok() && uuid::Uuid::parse_str(&parent).is_ok(),
            "invalid payment record identity"
        );
        let r = Record {
            kind: kind.into(),
            id,
            parent,
            created_us,
            deleted_us,
            status: text("status"),
            order_type: text("order_type"),
            payment_type: text("payment_type"),
            email: text("user_email"),
            name: text("user_name"),
            trade_no: text("out_trade_no"),
            envelope: vec![],
            cancelled_at: None,
            released_plan_id: None,
            restore_import: false,
        };
        let sealed = self.seal_record(&r, doc)?;
        let saved=sqlx::query_as::<_,Record>("INSERT INTO payment_history_records(kind,id,parent,created_us,deleted_us,status,order_type,payment_type,email,name,trade_no,envelope) VALUES(?,?,?,?,?,?,?,?,?,?,?,?) RETURNING *").bind(&r.kind).bind(&r.id).bind(&r.parent).bind(created_us).bind(deleted_us).bind(&r.status).bind(&r.order_type).bind(&r.payment_type).bind(&r.email).bind(&r.name).bind(&r.trade_no).bind(sealed).fetch_one(&mut *db).await.context("cannot install payment record")?;
        ensure!(
            saved.open_internal(self).ok().as_ref() == Some(doc),
            "payment record readback mismatch"
        );
        saved
            .index_paid_date(db, doc)
            .await
            .map_err(|_| anyhow::anyhow!("invalid payment report date"))?;
        Ok(())
    }

    pub(super) async fn update_stripe_opening(
        &self,
        db: &mut sqlx::SqliteConnection,
        doc: &mut Value,
    ) -> Result<()> {
        let mut row = sqlx::query_as::<_, Record>(
            "SELECT * FROM current_payment_orders
            WHERE id=? AND order_type='balance' AND effective_status='PENDING'",
        )
        .bind(doc["id"].as_str())
        .fetch_optional(&mut *db)
        .await?
        .ok_or(Error::OrderUnavailable)?;
        let original = row.open_internal(self)?;
        if original["provider_key"] != "stripe"
            || original["payment_trade_no"].is_string()
            || original["out_trade_no"] != doc["out_trade_no"]
            || original["provider_instance_id"] != doc["provider_instance_id"]
        {
            return Err(Error::OrderUnavailable);
        }
        let mut updated = original;
        updated["status"] = doc["status"].clone();
        if let Some(id) = doc.get("payment_trade_no") {
            updated["payment_trade_no"] = id.clone();
        }
        updated["updated_at"] = serde_json::json!(chrono::DateTime::<chrono::Utc>::from(
            std::time::SystemTime::now()
        ));
        row.status = updated["status"].as_str().ok_or(Error::Data)?.into();
        let sealed = self
            .seal_record(&row, &updated)
            .map_err(|_| Error::OrderUnavailable)?;
        let saved = sqlx::query_as::<_, Record>(
            "UPDATE payment_history_records SET envelope=?,status=?
            WHERE kind='order' AND id=? AND status='PENDING' RETURNING *",
        )
        .bind(sealed)
        .bind(&row.status)
        .bind(&row.id)
        .fetch_one(&mut *db)
        .await?;
        if saved.open_internal(self)? != updated {
            return Err(Error::OrderUnavailable);
        }
        saved.index_paid_date(db, &updated).await?;
        *doc = updated;
        Ok(())
    }

    pub(super) async fn mark_provider_paid(
        &self,
        db: &mut sqlx::SqliteConnection,
        expected: &Value,
        reported: serde_json::Number,
        trade: &str,
        provider: &str,
    ) -> Result<bool> {
        let mut row =
            sqlx::query_as::<_, Record>("SELECT * FROM reconcilable_payment_orders WHERE id=?")
                .bind(expected["id"].as_str())
                .fetch_one(&mut *db)
                .await?;
        let mut doc = row.open_internal(self)?;
        if doc != *expected {
            return Ok(false);
        }
        let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
        if doc["status"] == "EXPIRED" {
            let updated = doc["updated_at"]
                .as_str()
                .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                .ok_or(Error::OrderUnavailable)?;
            if updated < now - chrono::Duration::minutes(5) {
                let detail = serde_json::json!({"status":"EXPIRED","updatedAt":doc["updated_at"],
                    "reason":"payment arrived after expiry grace period"});
                let audit = serde_json::json!({"id":uuid::Uuid::now_v7(),"order_id":row.id,"action":"PAYMENT_AFTER_EXPIRY",
                    "operator":"system","detail":detail.to_string(),"created_at":now});
                self.store_payment_record(db, "audit", &audit, now.timestamp_micros(), None)
                    .await
                    .map_err(|_| Error::Data)?;
                return Ok(false);
            }
        }
        let previous = row.status.clone();
        let status = doc["status"].as_str().ok_or(Error::Data)?.to_owned();
        if !matches!(status.as_str(), "PENDING" | "CANCELLED" | "EXPIRED") {
            return Ok(false);
        }
        if row.restore_import {
            if status != "CANCELLED" {
                return Err(Error::OrderUnavailable);
            }
            let source = doc["__archive_v1"]["source"]
                .as_str()
                .ok_or(Error::OrderUnavailable)?;
            let proven: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM legacy_payment_order_manifest o
                JOIN legacy_hold_manifest h USING(singleton,source_id)
                JOIN installation i USING(singleton)
                WHERE o.source_id=? AND i.native_dispatch=0)",
            )
            .bind(source)
            .fetch_one(&mut *db)
            .await?;
            if !proven {
                return Err(Error::OrderUnavailable);
            }
            if let Some(deleted) = row.deleted_us.take() {
                doc["__archive_v1"]["source_deleted_us"] = deleted.into();
            } else {
                self.restore_local_order_archive(db, &row.id, source)
                    .await?;
            }
        }
        if !trade.is_empty() {
            doc["payment_trade_no"] = trade.into();
        }
        if provider == "easypay" {
            doc["__archive_v1"]["easypay_payment_confirmed"] = true.into();
        }
        if provider == "alipay" {
            doc["__archive_v1"]["alipay_payment_confirmed"] = true.into();
        }
        if provider == "wxpay" {
            doc["__archive_v1"]["wxpay_payment_confirmed"] = true.into();
        }
        if provider == "stripe" {
            doc["__archive_v1"]["stripe_payment_confirmed"] = true.into();
        }
        if provider == "airwallex" {
            doc["__archive_v1"]["airwallex_payment_confirmed"] = true.into();
        }
        let fields = doc.as_object_mut().ok_or(Error::Data)?;
        fields.remove("failed_at");
        fields.remove("failed_reason");
        row.status = "PAID".into();
        doc["status"] = "PAID".into();
        doc["paid_at"] = serde_json::json!(now);
        doc["updated_at"] = doc["paid_at"].clone();
        let sealed = self
            .seal_record(&row, &doc)
            .map_err(|_| Error::OrderUnavailable)?;
        let saved=sqlx::query_as::<_,Record>("UPDATE payment_history_records SET envelope=?,deleted_us=NULL,status='PAID' WHERE kind='order' AND id=? AND status=? RETURNING *")
            .bind(sealed).bind(&row.id).bind(previous).fetch_one(&mut *db).await?;
        if saved.open_internal(self)? != doc {
            return Err(Error::OrderUnavailable);
        }
        saved.index_paid_date(db, &doc).await?;
        if matches!(status.as_str(), "CANCELLED" | "EXPIRED") {
            let detail = serde_json::json!({"previous_status":status,"tradeNo":trade,"paidAmount":reported,"reason":format!("webhook payment success received after order {status}")});
            let audit = serde_json::json!({"id":uuid::Uuid::now_v7(),"order_id":row.id,"action":"ORDER_RECOVERED","operator":provider,"detail":detail.to_string(),"created_at":now});
            self.store_payment_record(db, "audit", &audit, now.timestamp_micros(), None)
                .await
                .map_err(|_| Error::OrderUnavailable)?;
        }
        let detail = serde_json::json!({"tradeNo":doc["payment_trade_no"],"expectedPayAmount":doc["pay_amount"],"providerReportedAmount":reported});
        let audit = serde_json::json!({"id":uuid::Uuid::now_v7(),"order_id":row.id,"action":"ORDER_PAID","operator":provider,"detail":detail.to_string(),"created_at":now});
        self.store_payment_record(db, "audit", &audit, now.timestamp_micros(), None)
            .await
            .map_err(|_| Error::OrderUnavailable)?;
        Ok(true)
    }

    async fn restore_local_order_archive(
        &self,
        db: &mut sqlx::SqliteConnection,
        order: &str,
        source: &str,
    ) -> Result<()> {
        let (id,kind,actor,at):(String,String,String,String)=sqlx::query_as("UPDATE payment_order_archives SET recover_on_payment=1
            WHERE order_id=? AND source_id=? AND recover_on_payment=0 RETURNING id,actor_kind,actor_id,deleted_at")
            .bind(order).bind(source).fetch_one(&mut *db).await?;
        let us = chrono::DateTime::parse_from_rfc3339(&at)
            .map_err(|_| Error::Data)?
            .timestamp_micros();
        let operator = if kind == "admin" {
            "admin".to_owned()
        } else {
            format!("user:{actor}")
        };
        let audit = serde_json::json!({"id":id,"order_id":order,"action":"ORDER_ARCHIVED","operator":operator,
            "created_at":at,"detail":serde_json::json!({"deleted_at":at}).to_string()});
        self.store_payment_record(db, "audit", &audit, us, None)
            .await
            .map_err(|_| Error::Data)
    }

    pub(super) async fn save_fulfillment_record(
        &self,
        db: &mut sqlx::SqliteConnection,
        doc: &Value,
        previous: &str,
    ) -> Result<()> {
        let mut r=sqlx::query_as::<_, Record>("SELECT * FROM payment_history_records WHERE kind='order' AND id=? AND status=? AND payment_type=? AND order_type=?")
            .bind(doc["id"].as_str()).bind(previous).bind(doc["payment_type"].as_str()).bind(doc["order_type"].as_str()).fetch_one(&mut *db).await?;
        r.status = doc["status"].as_str().ok_or(Error::Data)?.into();
        let sealed = self
            .seal_record(&r, doc)
            .map_err(|_| Error::OrderUnavailable)?;
        let saved=sqlx::query_as::<_, Record>("UPDATE payment_history_records SET envelope=?,status=? WHERE kind='order' AND id=? AND status=? RETURNING *")
            .bind(sealed).bind(&r.status).bind(&r.id).bind(previous).fetch_one(&mut *db).await?;
        if saved.open_internal(self)? != *doc {
            return Err(Error::OrderUnavailable);
        }
        saved.index_paid_date(db, doc).await?;
        Ok(())
    }

    fn seal_record(&self, r: &Record, doc: &Value) -> anyhow::Result<Vec<u8>> {
        let mut nonce = [0u8; 24];
        getrandom::fill(&mut nonce)?;
        let plain = zeroize::Zeroizing::new(serde_json::to_vec(doc)?);
        let aad = serde_json::to_vec(&r)?;
        let cipher = self
            .1
            .payment_history
            .encrypt(
                XNonce::from_slice(&nonce),
                Payload {
                    msg: &plain,
                    aad: &aad,
                },
            )
            .map_err(|_| anyhow::anyhow!("cannot protect payment record"))?;
        let mut sealed = nonce.to_vec();
        sealed.extend(cipher);
        Ok(sealed)
    }
}
