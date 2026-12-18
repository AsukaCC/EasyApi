use super::{Error, Result, Store, success};
use axum::{extract::State, http::HeaderMap, response::Response};
use chacha20poly1305::{
    XNonce,
    aead::{Aead, Payload},
};
use serde_json::{Value, json};
use zeroize::Zeroizing;
pub(super) mod managed;

impl Store {
    #[cfg(feature = "legacy-postgres")]
    pub async fn install_masked_provider_directory(
        &self,
        db: &mut sqlx::SqliteConnection,
        source: &str,
        entries: &[Value],
    ) -> anyhow::Result<()> {
        let bytes = Zeroizing::new(serde_json::to_vec(entries)?);
        let mut nonce = [0u8; 24];
        getrandom::fill(&mut nonce)?;
        let cipher = self
            .1
            .payment_history
            .encrypt(
                XNonce::from_slice(&nonce),
                Payload {
                    msg: &bytes,
                    aad: &directory_aad(source),
                },
            )
            .map_err(|_| anyhow::anyhow!("cannot encrypt provider directory"))?;
        let mut envelope = nonce.to_vec();
        envelope.extend(cipher);
        let saved: Vec<u8> = sqlx::query_scalar(
            "INSERT INTO payment_provider_directory VALUES(1,?,?) RETURNING envelope",
        )
        .bind(source)
        .bind(envelope)
        .fetch_one(db)
        .await?;
        anyhow::ensure!(
            self.open_provider_directory(source, &saved)
                .ok()
                .and_then(|v| v.as_array().cloned())
                .as_deref()
                == Some(entries),
            "provider directory readback mismatch"
        );
        Ok(())
    }

    fn open_provider_directory(&self, source: &str, envelope: &[u8]) -> Result<Value> {
        let (nonce, cipher) = envelope
            .split_at_checked(24)
            .ok_or(Error::PaymentConfigUnproven)?;
        let plain = Zeroizing::new(
            self.1
                .payment_history
                .decrypt(
                    XNonce::from_slice(nonce),
                    Payload {
                        msg: cipher,
                        aad: &directory_aad(source),
                    },
                )
                .map_err(|_| Error::PaymentConfigUnproven)?,
        );
        serde_json::from_slice(&plain).map_err(|_| Error::PaymentConfigUnproven)
    }
}

fn directory_aad(source: &str) -> Vec<u8> {
    format!("EasyApi/payment-provider-directory/v1/{source}").into_bytes()
}

pub(super) async fn list(State(store): State<Store>, h: HeaderMap) -> Result<Response> {
    let claims = store.admin_claims(&h)?;
    let mut tx = store.0.begin().await?;
    Store::admin_on(&mut tx, &claims).await?;
    let mut entries = all_entries(&store, &mut tx).await?;
    entries.sort_by(|a, b| {
        a["sort_order"]
            .as_i64()
            .cmp(&b["sort_order"].as_i64())
            .then_with(|| a["id"].as_str().cmp(&b["id"].as_str()))
    });
    tx.commit().await?;
    Ok(success(json!(entries)))
}

pub(super) async fn all_entries(
    store: &Store,
    db: &mut sqlx::SqliteConnection,
) -> Result<Vec<Value>> {
    let mut entries = opening_entries(store, db).await?;
    entries.extend(managed::list(store, db).await?);
    Ok(entries)
}

async fn opening_entries(store: &Store, db: &mut sqlx::SqliteConnection) -> Result<Vec<Value>> {
    let row:Option<(String,Vec<u8>)>=sqlx::query_as("SELECT d.source_id,d.envelope FROM payment_provider_directory d JOIN certified_payment_config c USING(singleton,source_id)").fetch_optional(&mut *db).await?;
    let entries = if let Some((source, envelope)) = row {
        let mut entries = store.open_provider_directory(&source, &envelope)?;
        let removed = removed_ids(db).await?;
        entries
            .as_array_mut()
            .ok_or(Error::PaymentConfigUnproven)?
            .retain(|e| !e["id"].as_str().is_some_and(|id| removed.contains(id)));
        entries
    } else {
        let native:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM installation WHERE native_dispatch=1) AND NOT EXISTS(SELECT 1 FROM legacy_usage_manifest) AND NOT EXISTS(SELECT 1 FROM legacy_payment_config) AND NOT EXISTS(SELECT 1 FROM payment_provider_directory)").fetch_one(db).await?;
        if !native {
            return Err(Error::PaymentConfigUnproven);
        }
        json!([])
    };
    match entries {
        Value::Array(rows) => Ok(rows),
        _ => Err(Error::PaymentConfigUnproven),
    }
}

pub(super) async fn removed_ids(
    db: &mut sqlx::SqliteConnection,
) -> Result<std::collections::BTreeSet<String>> {
    let ids:Vec<String>=sqlx::query_scalar("SELECT r.id FROM removed_payment_providers r JOIN certified_payment_config c ON c.source_id=r.source_id").fetch_all(db).await?;
    Ok(ids.into_iter().collect())
}

pub(super) async fn remove(
    State(store): State<Store>,
    axum::extract::Path(raw): axum::extract::Path<String>,
    h: HeaderMap,
) -> Result<Response> {
    let claims = store.admin_claims(&h)?;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    Store::admin_on(&mut tx, &claims).await?;
    let id = super::payment_orders::order_id(&raw)?;
    let count = super::payment_orders::pending_for_provider(&store, &mut tx, &id).await?;
    if count > 0 {
        return Err(Error::PendingProviderOrders(count));
    }
    let removed = sqlx::query("DELETE FROM managed_payment_providers WHERE id=?")
        .bind(&id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if removed == 0 {
        let original = opening_entries(&store, &mut tx)
            .await?
            .into_iter()
            .find(|v| v["id"] == id)
            .ok_or(Error::OrderCreate(
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                "",
                "internal error",
            ))?;
        let stripe = original["provider_key"] == "stripe" && original["enabled"] == true;
        sqlx::query("INSERT INTO removed_payment_providers(source_id,id,enabled_stripe) VALUES((SELECT source_id FROM certified_payment_config),?,?)")
            .bind(id).bind(stripe).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(success(json!({"message":"deleted"})))
}
