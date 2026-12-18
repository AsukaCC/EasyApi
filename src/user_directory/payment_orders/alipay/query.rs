use super::{Operation, private_key, public_key, request, signed};
use crate::user_directory::payment_orders::provider_binding::{
    accepts_cny_payment, merchant_matches, resolve,
};
use crate::user_directory::{
    payment_orders::{Error, Result, Store, fulfillment, reconcile::Check},
    provider_directory::managed::alipay_query_config,
};
use serde_json::{Value, json};

pub(super) fn paid_amount(body: &Value) -> Option<i128> {
    [
        "total_amount",
        "receipt_amount",
        "buyer_pay_amount",
        "invoice_amount",
    ]
    .into_iter()
    .filter_map(|key| body[key].as_str())
    .find_map(|v| crate::groups::point_units(v.trim(), 8).ok())
    .filter(|v| *v > 0)
}

pub(super) fn should_close(body: &Value, external: &str) -> bool {
    if body["out_trade_no"]
        .as_str()
        .is_some_and(|s| !s.is_empty() && s != external)
    {
        return false;
    }
    if body["code"] != "10000" {
        return body["sub_code"] == "ACQ.TRADE_NOT_EXIST";
    }
    !matches!(
        body["trade_status"].as_str(),
        Some("TRADE_SUCCESS" | "TRADE_FINISHED")
    )
}

pub(in crate::user_directory::payment_orders) async fn check_paid(
    store: &Store,
    doc: &Value,
    instance: &str,
    cancel_unpaid: bool,
    zone: Option<chrono_tz::Tz>,
) -> Result<Check> {
    if !accepts_cny_payment(doc) {
        return Ok(Check::Unconfirmed);
    }
    let Some(external) = doc["out_trade_no"].as_str().filter(|s| !s.is_empty()) else {
        return Ok(Check::Unconfirmed);
    };
    let mut tx = store.0.begin().await?;
    let config = alipay_query_config(store, &mut tx, instance).await?;
    tx.commit().await?;
    let Some(config) = config else {
        return Ok(Check::Unconfirmed);
    };
    if !merchant_matches(doc, "merchant_app_id", config.field("appId")) {
        return Ok(Check::Unconfirmed);
    }
    let (Ok(key), Ok(public)) = (private_key(config.field("privateKey")), public_key(&config))
    else {
        return Ok(Check::Unconfirmed);
    };
    let call = async |operation: Operation| {
        let form = signed(
            &key,
            config.field("appId"),
            operation.method(),
            json!({"out_trade_no":external}),
            "",
            "",
        )?;
        request(form, &public, operation).await
    };
    for attempt in 0..2 {
        let Ok(body) = call(Operation::Query).await else {
            return Ok(if attempt == 0 {
                Check::QueryFailed("alipay", instance.to_owned())
            } else {
                Check::PaidMismatch
            });
        };
        if body["code"] != "10000"
            || !matches!(
                body["trade_status"].as_str(),
                Some("TRADE_SUCCESS" | "TRADE_FINISHED")
            )
        {
            if attempt > 0 {
                return Ok(Check::PaidMismatch);
            }
            let not_created = body["code"] != "10000"
                && body["sub_code"] == "ACQ.TRADE_NOT_EXIST"
                && should_close(&body, external);
            let unpaid = not_created
                || body["code"] == "10000"
                    && body["out_trade_no"] == external
                    && matches!(
                        body["trade_status"].as_str(),
                        Some("WAIT_BUYER_PAY" | "TRADE_CLOSED")
                    );
            if cancel_unpaid
                && (super::super::local_gateway_recharge(doc) || unpaid)
                && should_close(&body, external)
            {
                // Upstream treats closing a verified unpaid trade as best effort.
                let _ = call(Operation::Close).await;
            }
            if unpaid {
                return Ok(Check::Unpaid("alipay", instance.to_owned()));
            }
            return Ok(Check::Unconfirmed);
        }
        if body["out_trade_no"] != external {
            return Ok(Check::PaidMismatch);
        }
        let Some(amount) = paid_amount(&body) else {
            if attempt == 0 {
                continue;
            }
            return Ok(Check::PaidMismatch);
        };
        let expected = crate::groups::point_units(
            doc["pay_amount"].as_number().ok_or(Error::Data)?.as_str(),
            8,
        )
        .map_err(|_| Error::Data)?;
        let stored = doc["payment_trade_no"].as_str().unwrap_or("");
        let trade = body["trade_no"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(stored);
        if amount.abs_diff(expected) > 1_000_000
            || (!stored.is_empty() && stored != external && trade != stored)
        {
            return Ok(Check::PaidMismatch);
        }

        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        if !resolve(store, &mut tx, doc)
            .await?
            .is_some_and(|(key, id)| key == "alipay" && id == instance)
        {
            return Ok(Check::PaidMismatch);
        }
        let changed = store
            .mark_provider_paid(
                &mut tx,
                doc,
                crate::groups::point_number(amount, 8),
                trade,
                "alipay",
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
