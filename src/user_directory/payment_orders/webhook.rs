use super::{Error, Record, Result, Store};
use axum::{
    body::to_bytes,
    extract::{Request, State},
    http::StatusCode,
};
use hmac::{Hmac, Mac};
use serde::Deserialize;
use serde_json::Value;
use sha2::Sha256;

struct Signature {
    timestamp: i64,
    signatures: Vec<Vec<u8>>,
}

impl Signature {
    fn parse(header: &str) -> Option<Self> {
        let mut timestamp = None;
        let mut signatures = Vec::new();
        for part in header.split(',') {
            let (key, value) = part.split_once('=')?;
            if value.contains('=') {
                return None;
            }
            match key {
                "t" => timestamp = Some(value.parse::<i64>().ok()?),
                "v1" => signatures.extend(hex::decode(value).ok().filter(|v| v.len() == 32)),
                _ => {}
            }
        }
        let timestamp = timestamp?;
        let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
        let t = chrono::DateTime::from_timestamp(timestamp, 0)?;
        (!signatures.is_empty() && now.signed_duration_since(t) <= chrono::Duration::minutes(5))
            .then_some(Self {
                timestamp,
                signatures,
            })
    }
    fn matches(&self, body: &[u8], secret: &str) -> bool {
        let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(secret.as_bytes()) else {
            return false;
        };
        mac.update(self.timestamp.to_string().as_bytes());
        mac.update(b".");
        mac.update(body);
        self.signatures
            .iter()
            .any(|sig| mac.clone().verify_slice(sig).is_ok())
    }
}

#[derive(Deserialize)]
struct Event {
    object: String,
    api_version: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    data: Value,
}

#[derive(Deserialize)]
struct Intent {
    #[serde(default)]
    id: String,
    #[serde(default)]
    amount: i64,
    #[serde(default)]
    currency: String,
    #[serde(default)]
    metadata: std::collections::BTreeMap<String, String>,
}

pub(in crate::user_directory) async fn receive(
    State(store): State<Store>,
    request: Request,
    zone: chrono_tz::Tz,
) -> (StatusCode, &'static str) {
    let (parts, body) = request.into_parts();
    let Ok(body) = to_bytes(body, 1 << 20).await else {
        return (StatusCode::BAD_REQUEST, "failed to read body");
    };
    let header = parts
        .headers
        .get("stripe-signature")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    match handle(&store, &body, header, zone).await {
        Ok(true) => (StatusCode::OK, ""),
        Ok(false) => (StatusCode::BAD_REQUEST, "verify failed"),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "handle failed"),
    }
}

async fn handle(store: &Store, body: &[u8], header: &str, zone: chrono_tz::Tz) -> Result<bool> {
    use crate::user_directory::provider_directory::managed::stripe_webhook_secret;
    let mut tx = store.0.begin().await?;
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM active_payment_channels WHERE channel->>'provider'='stripe' ORDER BY id",
    )
    .fetch_all(&mut *tx)
    .await?;
    if ids.is_empty() {
        return Ok(true);
    }
    let Some(sig) = Signature::parse(header) else {
        return Ok(false);
    };
    let mut verified = Vec::new();
    for id in ids {
        if stripe_webhook_secret(store, &mut tx, &id)
            .await?
            .is_some_and(|s| sig.matches(body, &s))
        {
            verified.push(id);
        }
    }
    tx.commit().await?;
    if verified.is_empty() {
        return Ok(false);
    }
    let Ok(event) = serde_json::from_slice::<Event>(body) else {
        return Ok(false);
    };
    if event.object != "event" || event.api_version.split('.').nth(1) != Some("dahlia") {
        return Ok(false);
    }
    if !matches!(
        event.kind.as_str(),
        "payment_intent.succeeded" | "payment_intent.payment_failed"
    ) {
        return Ok(true);
    }
    let Ok(intent) = serde_json::from_value::<Intent>(event.data["object"].clone()) else {
        return Ok(false);
    };
    if event.kind == "payment_intent.succeeded" {
        settle(store, &verified, &intent, zone).await?;
    }
    Ok(true)
}

async fn settle(
    store: &Store,
    verified: &[String],
    intent: &Intent,
    zone: chrono_tz::Tz,
) -> Result<()> {
    let Some(trade) = intent.metadata.get("orderId").filter(|s| !s.is_empty()) else {
        return Ok(());
    };
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let rows = sqlx::query_as::<_, Record>(
        "SELECT * FROM reconcilable_payment_orders WHERE trade_no=? LIMIT 2",
    )
    .bind(trade)
    .fetch_all(&mut *tx)
    .await?;
    let row = match rows.as_slice() {
        [] => return Ok(()),
        [one] => one,
        _ => return Err(Error::OrderUnavailable),
    };
    let doc = row.open_internal(store)?;
    let binding = super::provider_binding::resolve(store, &mut tx, &doc).await?;
    if !binding.is_some_and(|(key, id)| key == "stripe" && verified.contains(&id))
        || doc["out_trade_no"] != trade.as_str()
        || (doc["order_type"] == "balance"
            && !super::provider_binding::imported_order(&doc)
            && !doc["__archive_v1"]["stripe_intent_form"].is_string())
        || !intent.id.starts_with("pi_")
        || !intent
            .id
            .bytes()
            .all(|c| c == b'_' || c.is_ascii_alphanumeric())
        || !super::provider_binding::matches_trade(&doc, &intent.id)
    {
        return Err(Error::OrderUnavailable);
    }
    let amount = super::reconcile::stripe_receipt(&doc, intent.amount, &intent.currency)
        .ok_or(Error::OrderUnavailable)?;
    match doc["status"].as_str() {
        Some(
            "COMPLETED" | "REFUNDED" | "PARTIALLY_REFUNDED" | "REFUND_REQUESTED" | "REFUND_PENDING"
            | "REFUNDING" | "REFUND_FAILED",
        ) => return Ok(()),
        Some("PENDING" | "CANCELLED" | "EXPIRED") => {
            if !store
                .mark_provider_paid(&mut tx, &doc, amount, &intent.id, "stripe")
                .await?
            {
                tx.commit().await?;
                return Ok(());
            }
        }
        Some("PAID" | "FAILED" | "RECHARGING") if doc["paid_at"].is_string() => {}
        _ => return Err(Error::OrderUnavailable),
    }
    tx.commit().await?;
    if !super::fulfillment::confirmed_payment(
        store,
        doc["id"].as_str().ok_or(Error::Data)?,
        Some(zone),
    )
    .await?
    {
        return Err(Error::OrderUnavailable);
    }
    Ok(())
}
