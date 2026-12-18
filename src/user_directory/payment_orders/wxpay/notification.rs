use super::{Input, keys, query::confirmed, verify_signature};
use crate::user_directory::{
    payment_orders::{Error, Record, Result, Store, fulfillment},
    provider_directory::managed::official_config,
};
use axum::{
    Json,
    body::to_bytes,
    extract::{Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use serde::Deserialize;
use serde_json::{Value, json};
use zeroize::Zeroizing;

#[derive(Deserialize)]
struct Envelope<'a> {
    event_type: &'a str,
    resource: Resource,
}

#[derive(Deserialize)]
struct Resource {
    algorithm: String,
    nonce: String,
    #[serde(default)]
    associated_data: String,
    ciphertext: String,
}

impl Resource {
    fn decrypt(&self, config: &Input) -> Option<Value> {
        if self.algorithm != "AEAD_AES_256_GCM" {
            return None;
        }
        let key = UnboundKey::new(&AES_256_GCM, config.field("apiV3Key").as_bytes()).ok()?;
        let nonce = Nonce::try_assume_unique_for_key(self.nonce.as_bytes()).ok()?;
        let mut ciphertext = Zeroizing::new(STANDARD.decode(&self.ciphertext).ok()?);
        let plain = LessSafeKey::new(key)
            .open_in_place(
                nonce,
                Aad::from(self.associated_data.as_bytes()),
                &mut ciphertext,
            )
            .ok()?;
        serde_json::from_slice(plain).ok()
    }
}

pub(in crate::user_directory) async fn receive(
    State(store): State<Store>,
    req: Request,
    zone: chrono_tz::Tz,
) -> Response {
    let (parts, body) = req.into_parts();
    let Ok(bytes) = to_bytes(body, 1 << 20).await else {
        return (StatusCode::BAD_REQUEST, "failed to read body").into_response();
    };
    match handle(&store, &parts.headers, &bytes, zone).await {
        Ok(true) => Json(json!({"code":"SUCCESS","message":"成功"})).into_response(),
        Ok(false) => (StatusCode::BAD_REQUEST, "verify failed").into_response(),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "handle failed").into_response(),
    }
}

async fn handle(
    store: &Store,
    headers: &HeaderMap,
    bytes: &[u8],
    zone: chrono_tz::Tz,
) -> Result<bool> {
    let Ok(envelope) = serde_json::from_slice::<Envelope>(bytes) else {
        return Ok(false);
    };
    let ids = sqlx::query_scalar::<_, String>(
        "SELECT id FROM active_payment_channels WHERE channel->>'provider'='wxpay'",
    )
    .fetch_all(&store.0)
    .await?;
    let mut wrong_instance = false;
    for id in ids {
        let mut conn = store.0.acquire().await?;
        let config = official_config(store, &mut conn, &id, "wxpay").await?;
        drop(conn);
        let Some(config) = config else { continue };
        if headers
            .get("Wechatpay-Serial")
            .and_then(|v| v.to_str().ok())
            != Some(config.field("publicKeyId"))
        {
            continue;
        }
        let Ok((_, public)) = keys(&config) else {
            continue;
        };
        if verify_signature(&config, &public, headers, bytes).is_err() {
            continue;
        }
        let Some(body) = envelope.resource.decrypt(&config) else {
            continue;
        };
        if envelope.event_type != "TRANSACTION.SUCCESS" {
            return Ok(true);
        }
        if !super::matches_app(&config, body["appid"].as_str())
            || body["mchid"] != config.field("mchId")
        {
            wrong_instance = true;
            continue;
        }
        if settle(store, &id, &body, zone).await? {
            return Ok(true);
        }
        wrong_instance = true;
    }
    if wrong_instance {
        Err(Error::OrderUnavailable)
    } else {
        Ok(false)
    }
}

async fn settle(store: &Store, instance: &str, body: &Value, zone: chrono_tz::Tz) -> Result<bool> {
    let external = body["out_trade_no"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or(Error::Data)?;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let rows = sqlx::query_as::<_, Record>(
        "SELECT * FROM reconcilable_payment_orders WHERE trade_no=? LIMIT 2",
    )
    .bind(external)
    .fetch_all(&mut *tx)
    .await?;
    let row = match rows.as_slice() {
        [] => return Ok(true),
        [row] => row,
        _ => return Err(Error::OrderUnavailable),
    };
    let doc = row.open_internal(store)?;
    if !crate::user_directory::payment_orders::provider_binding::resolve(store, &mut tx, &doc)
        .await?
        .is_some_and(|(p, id)| p == "wxpay" && id == instance)
    {
        return Ok(false);
    }
    let (amount, trade) = confirmed(&doc, body)?;
    match doc["status"].as_str() {
        Some("PENDING" | "CANCELLED" | "EXPIRED") => {
            if !store
                .mark_provider_paid(
                    &mut tx,
                    &doc,
                    crate::groups::point_number(i128::from(amount), 2),
                    trade,
                    "wxpay",
                )
                .await?
            {
                tx.commit().await?;
                return Ok(true);
            }
        }
        Some("PAID" | "FAILED" | "RECHARGING")
            if (super::super::provider_binding::imported_order(&doc)
                || doc["__archive_v1"]["wxpay_payment_confirmed"] == true)
                && doc["paid_at"].is_string() => {}
        Some(
            "COMPLETED" | "REFUNDED" | "REFUND_PENDING" | "REFUNDING" | "PARTIALLY_REFUNDED"
            | "REFUND_REQUESTED" | "REFUND_FAILED",
        ) => return Ok(true),
        _ => return Err(Error::OrderUnavailable),
    }
    tx.commit().await?;
    if !fulfillment::confirmed_payment(store, &row.id, Some(zone)).await? {
        return Err(Error::OrderUnavailable);
    }
    Ok(true)
}
