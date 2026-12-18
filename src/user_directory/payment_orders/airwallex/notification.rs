use super::{Error, Result, Store, Value, query::confirmed};
use crate::user_directory::{
    payment_orders::{Record, fulfillment, provider_binding::resolve},
    provider_directory::managed::official_config,
};
use axum::{
    body::to_bytes,
    extract::{Request, State},
    http::{HeaderMap, StatusCode},
};
use hmac::{Hmac, Mac};
use sha2::Sha256;

type Reply = (StatusCode, &'static str);
const OK: Reply = (StatusCode::OK, "");
const INVALID: Reply = (StatusCode::BAD_REQUEST, "verify failed");

pub(super) fn verified(secret: &str, stamp: &str, sig: &str, body: &[u8], now: i64) -> bool {
    let stamp = stamp.trim();
    let whole = match stamp.split_once('.') {
        Some((whole, fraction))
            if !fraction.is_empty() && fraction.bytes().all(|b| b.is_ascii_digit()) =>
        {
            whole
        }
        _ => stamp,
    };
    let Ok(millis) = whole.parse::<i64>() else {
        return false;
    };
    if secret.trim().is_empty() || millis <= 0 || now.abs_diff(millis) > 300000 {
        return false;
    }
    let mut tag = [0u8; 32];
    if hex::decode_to_slice(sig.trim(), &mut tag).is_err() {
        return false;
    }
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(secret.trim().as_bytes()) else {
        return false;
    };
    mac.update(stamp.as_bytes());
    mac.update(body);
    mac.verify_slice(&tag).is_ok()
}

pub(in crate::user_directory) async fn receive(
    State(store): State<Store>,
    req: Request,
    zone: chrono_tz::Tz,
) -> Reply {
    let (parts, body) = req.into_parts();
    let Ok(bytes) = to_bytes(body, 1 << 20).await else {
        return (StatusCode::BAD_REQUEST, "failed to read body");
    };
    handle(&store, &parts.headers, &bytes, zone)
        .await
        .unwrap_or((StatusCode::INTERNAL_SERVER_ERROR, "handle failed"))
}

async fn handle(
    store: &Store,
    headers: &HeaderMap,
    bytes: &[u8],
    zone: chrono_tz::Tz,
) -> Result<Reply> {
    let event = serde_json::from_slice::<Value>(bytes).ok();
    let intent = &event.as_ref().unwrap_or(&Value::Null)["data"]["object"];
    let external = intent["merchant_order_id"].as_str().unwrap_or("").trim();
    let mut tx = store.0.begin().await?;
    let rows = sqlx::query_as::<_, Record>(
        "SELECT * FROM reconcilable_payment_orders WHERE trade_no=? LIMIT 2",
    )
    .bind(external)
    .fetch_all(&mut *tx)
    .await?;
    let (instance, id) = match rows.as_slice() {
        [row] => {
            let doc = row.open_internal(store)?;
            let Some((key, instance)) = resolve(store, &mut tx, &doc).await? else {
                return Err(Error::OrderUnavailable);
            };
            if key != "airwallex" {
                return Ok(OK);
            }
            (instance, Some(row.id.clone()))
        }
        [] => {
            let candidates=sqlx::query_scalar::<_,String>("SELECT id FROM active_payment_channels WHERE channel->>'provider'='airwallex' LIMIT 2").fetch_all(&mut *tx).await?;
            let [instance] = candidates.as_slice() else {
                return Ok(OK);
            };
            (instance.clone(), None)
        }
        _ => return Err(Error::OrderUnavailable),
    };
    let Some(config) = official_config(store, &mut tx, &instance, "airwallex").await? else {
        return if id.is_some() {
            Err(Error::OrderUnavailable)
        } else {
            Ok(OK)
        };
    };
    tx.commit().await?;
    let header = |key: &str| headers.get(key).and_then(|v| v.to_str().ok()).unwrap_or("");
    let now =
        chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_millis();
    if !verified(
        config.field("webhookSecret"),
        header("x-timestamp"),
        header("x-signature"),
        bytes,
        now,
    ) {
        return Ok(INVALID);
    }
    let Some(event) = event.as_ref() else {
        return Ok(INVALID);
    };
    let success = match event["name"].as_str() {
        Some("payment_intent.succeeded") => true,
        Some("payment_intent.cancelled") => false,
        _ => return Ok(OK),
    };
    let Some(trade) = intent["id"].as_str().filter(|s| !s.trim().is_empty()) else {
        return Ok(INVALID);
    };
    if external.is_empty()
        || success
            && !intent["status"]
                .as_str()
                .is_some_and(|s| s.trim().eq_ignore_ascii_case("SUCCEEDED"))
    {
        return Ok(INVALID);
    }
    let Some(id) = id.filter(|_| success) else {
        return Ok(OK);
    };
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let Some(row) = sqlx::query_as::<_, Record>(
        "SELECT * FROM reconcilable_payment_orders WHERE id=? AND trade_no=?",
    )
    .bind(&id)
    .bind(external)
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(OK);
    };
    let doc = row.open_internal(store)?;
    let account = config.field("accountId").trim();
    let reported = ["accountId", "account_id"]
        .into_iter()
        .find_map(|k| event[k].as_str().map(str::trim).filter(|s| !s.is_empty()))
        .unwrap_or(account);
    if !resolve(store, &mut tx, &doc)
        .await?
        .is_some_and(|(key, id)| key == "airwallex" && id == instance)
        || !super::query::matches_account(&doc, account, reported)
    {
        return Err(Error::OrderUnavailable);
    }
    let amount = confirmed(&doc, intent)?;
    match doc["status"].as_str() {
        Some("PENDING" | "EXPIRED" | "CANCELLED") => {
            if !store
                .mark_provider_paid(&mut tx, &doc, amount, trade, "airwallex")
                .await?
            {
                tx.commit().await?;
                return Ok(OK);
            }
        }
        Some("PAID" | "FAILED" | "RECHARGING")
            if (super::super::provider_binding::imported_order(&doc)
                || doc["__archive_v1"]["airwallex_payment_confirmed"] == true)
                && doc["paid_at"].is_string() => {}
        Some(
            "COMPLETED" | "REFUNDED" | "PARTIALLY_REFUNDED" | "REFUND_REQUESTED" | "REFUND_PENDING"
            | "REFUNDING" | "REFUND_FAILED",
        ) => return Ok(OK),
        _ => return Err(Error::OrderUnavailable),
    }
    tx.commit().await?;
    if !fulfillment::confirmed_payment(store, &id, Some(zone)).await? {
        return Err(Error::OrderUnavailable);
    }
    Ok(OK)
}
