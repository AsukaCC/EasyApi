use super::{Error, Input, Result, Store, Value, authorized, endpoint, response};
use crate::user_directory::{
    payment_orders::{
        fulfillment,
        provider_binding::{matches_trade, resolve},
        reconcile::{Check, checked_receipt, intent_reference},
    },
    provider_directory::managed::official_config,
};
use reqwest::Method;

fn same_order(doc: &Value, body: &Value) -> bool {
    body["id"]
        .as_str()
        .is_some_and(|s| !s.trim().is_empty() && !matches!(s, "." | "..") && matches_trade(doc, s))
        && body["merchant_order_id"]
            .as_str()
            .is_some_and(|s| !s.is_empty() && doc["out_trade_no"] == s)
        && body["metadata"]["order_id"]
            .as_str()
            .is_none_or(|s| doc["out_trade_no"] == s)
}

fn amount_text(body: &Value) -> Option<&str> {
    body["amount"]
        .as_number()
        .map(|n| n.as_str())
        .or_else(|| body["amount"].as_str())
}

pub(super) fn confirmed(doc: &Value, body: &Value) -> Result<serde_json::Number> {
    if !body["status"]
        .as_str()
        .is_some_and(|s| s.trim().eq_ignore_ascii_case("SUCCEEDED"))
        || !same_order(doc, body)
    {
        return Err(Error::OrderUnavailable);
    }
    checked_receipt(
        doc,
        amount_text(body).ok_or(Error::Data)?,
        body["currency"].as_str().ok_or(Error::Data)?,
    )
    .ok_or(Error::OrderUnavailable)
}

pub(super) fn matches_account(doc: &Value, configured: &str, reported: &str) -> bool {
    let saved = doc["__archive_v1"]["provider_snapshot"]["merchant_id"]
        .as_str()
        .unwrap_or("")
        .trim();
    let configured = configured.trim();
    if !configured.is_empty() && configured != reported {
        return false;
    }
    if super::super::provider_binding::imported_order(doc) {
        saved.is_empty() || saved.eq_ignore_ascii_case(reported)
    } else {
        saved == configured
    }
}

async fn request(config: &Input, path: &str, method: Method) -> Result<Value> {
    let (base, _) = endpoint(config)?;
    response(authorized(config, base, method, path).await?).await
}

pub(in crate::user_directory::payment_orders) async fn check_paid(
    store: &Store,
    doc: &Value,
    instance: &str,
    cancel_unpaid: bool,
    zone: Option<chrono_tz::Tz>,
) -> Result<Check> {
    let Some(trade) = intent_reference(doc).filter(|v| !matches!(*v, "." | "..")) else {
        return Ok(Check::Unconfirmed);
    };
    let mut db = store.0.acquire().await?;
    let config = official_config(store, &mut db, instance, "airwallex").await?;
    drop(db);
    let Some(config) = config else {
        return Ok(Check::Unconfirmed);
    };
    if !matches_account(
        doc,
        config.field("accountId"),
        config.field("accountId").trim(),
    ) {
        return Ok(Check::Unconfirmed);
    }
    let mut url = reqwest::Url::parse("https://api.airwallex.com/pa/payment_intents")
        .map_err(|_| Error::Data)?;
    url.path_segments_mut()
        .map_err(|_| Error::Data)?
        .push(trade);

    for attempt in 0..2 {
        let Ok(body) = request(&config, url.path(), Method::GET).await else {
            return Ok(if attempt == 0 {
                Check::QueryFailed("airwallex", instance.to_owned())
            } else {
                Check::PaidMismatch
            });
        };
        let status = body["status"].as_str().unwrap_or("").trim();
        if !status.eq_ignore_ascii_case("SUCCEEDED") {
            if attempt > 0 {
                return Ok(Check::PaidMismatch);
            }
            let unpaid = same_order(doc, &body)
                && matches!(
                    status.to_ascii_uppercase().as_str(),
                    "REQUIRES_PAYMENT_METHOD" | "REQUIRES_CUSTOMER_ACTION" | "CANCELLED"
                );
            if cancel_unpaid
                && (super::super::local_gateway_recharge(doc) || unpaid)
                && !status.is_empty()
                && !status.eq_ignore_ascii_case("CANCELLED")
                && same_order(doc, &body)
            {
                url.path_segments_mut()
                    .map_err(|_| Error::Data)?
                    .pop()
                    .push(body["id"].as_str().ok_or(Error::Data)?)
                    .push("cancel");
                let _ = request(&config, url.path(), Method::POST).await;
            }
            if unpaid {
                return Ok(Check::Unpaid("airwallex", instance.to_owned()));
            }
            return Ok(Check::Unconfirmed);
        }
        if attempt == 0
            && amount_text(&body)
                .and_then(super::super::reconcile::positive_receipt)
                .is_none()
        {
            continue;
        }
        let Ok(amount) = confirmed(doc, &body) else {
            return Ok(Check::PaidMismatch);
        };
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        if !resolve(store, &mut tx, doc)
            .await?
            .is_some_and(|(key, id)| key == "airwallex" && id == instance)
        {
            return Ok(Check::PaidMismatch);
        }
        let changed = store
            .mark_provider_paid(
                &mut tx,
                doc,
                amount,
                body["id"].as_str().ok_or(Error::Data)?,
                "airwallex",
            )
            .await?;
        tx.commit().await?;
        if changed {
            fulfillment::confirmed_payment(store, doc["id"].as_str().ok_or(Error::Data)?, zone)
                .await?;
        }
        return Ok(Check::Paid);
    }
    Ok(Check::Unconfirmed)
}
