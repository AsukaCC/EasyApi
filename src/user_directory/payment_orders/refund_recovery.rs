use super::Store;
use anyhow::{Context, Result, ensure};
use chacha20poly1305::{
    XNonce,
    aead::{Aead, Payload},
};
use serde_json::Value;
use sqlx::SqliteConnection;
use zeroize::Zeroizing;

pub(super) const CHANNEL_FIELDS: [&str; 4] = [
    "alipay_app_id",
    "airwallex_order",
    "wxpay_order",
    "stripe_order",
];

impl Store {
    #[cfg(feature = "legacy-postgres")]
    pub async fn import_refund_recovery_record(
        &self,
        db: &mut SqliteConnection,
        doc: &Value,
    ) -> Result<()> {
        ensure!(
            doc.get("verified_terminal_status").is_none()
                && doc.get("first_local_submission_us").is_none()
                && doc.get("provider_attempt").is_none()
                && CHANNEL_FIELDS.iter().all(|key| doc.get(*key).is_none()),
            "unexpected local refund recovery fields"
        );
        let id = doc["id"].as_str().context("missing refund identity")?;
        let order = doc["order_id"].as_str().context("missing refund order")?;
        let owner = doc["user_id"].as_str().context("missing refund owner")?;
        let envelope = self.seal_refund(doc, id, order, owner)?;
        let inserted = sqlx::query(
            "INSERT INTO refund_recovery_records(refund_id,envelope)
            SELECT id,? FROM legacy_payment_refunds WHERE id=? AND order_id=? AND user_id=?",
        )
        .bind(envelope)
        .bind(id)
        .bind(order)
        .bind(owner)
        .execute(&mut *db)
        .await?;
        ensure!(
            inserted.rows_affected() == 1,
            "cannot match recovery record to refund accounting"
        );
        ensure!(
            self.refund_recovery(db, id, order, owner).await? == *doc,
            "refund recovery readback mismatch"
        );
        Ok(())
    }

    pub(super) fn seal_refund(
        &self,
        doc: &Value,
        id: &str,
        order: &str,
        owner: &str,
    ) -> Result<Vec<u8>> {
        let aad = serde_json::to_vec(&("easyapi/refund-recovery/v1", id, order, owner))?;
        let plain = Zeroizing::new(serde_json::to_vec(doc)?);
        let mut nonce = [0u8; 24];
        getrandom::fill(&mut nonce)?;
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
            .map_err(|_| anyhow::anyhow!("cannot seal refund recovery record"))?;
        let mut envelope = nonce.to_vec();
        envelope.extend(cipher);
        Ok(envelope)
    }

    pub(super) async fn refund_recovery(
        &self,
        db: &mut SqliteConnection,
        id: &str,
        order: &str,
        owner: &str,
    ) -> Result<Value> {
        let envelope: Vec<u8> =
            sqlx::query_scalar("SELECT envelope FROM refund_recovery_records WHERE refund_id=?")
                .bind(id)
                .fetch_one(db)
                .await?;
        self.open_refund(&envelope, id, order, owner)
    }

    pub(super) fn open_refund(
        &self,
        envelope: &[u8],
        id: &str,
        order: &str,
        owner: &str,
    ) -> Result<Value> {
        let aad = serde_json::to_vec(&("easyapi/refund-recovery/v1", id, order, owner))?;
        let (nonce, cipher) = envelope
            .split_at_checked(24)
            .context("invalid refund recovery envelope")?;
        let read = Zeroizing::new(
            self.1
                .payment_history
                .decrypt(
                    XNonce::from_slice(nonce),
                    Payload {
                        msg: cipher,
                        aad: &aad,
                    },
                )
                .map_err(|_| anyhow::anyhow!("cannot authenticate refund recovery record"))?,
        );
        let doc: Value = serde_json::from_slice(&read)?;
        ensure!(
            doc["id"] == id && doc["order_id"] == order && doc["user_id"] == owner,
            "invalid refund identity"
        );
        Ok(doc)
    }
}
