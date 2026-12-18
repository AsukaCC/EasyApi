use super::{Error, Method, Result, request};
use crate::user_directory::payment_orders::provider_binding::{
    accepts_cny_payment, merchant_matches, resolve,
};
use crate::user_directory::{
    Store,
    payment_orders::{fulfillment, reconcile::Check},
    provider_directory::managed::official_config,
};
use serde_json::Value;

pub(super) fn confirmed<'a>(doc: &Value, body: &'a Value) -> Result<(i64, &'a str)> {
    let snapshot = &doc["__archive_v1"]["provider_snapshot"];
    let external = doc["out_trade_no"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or(Error::Data)?;
    let trade = body["transaction_id"]
        .as_str()
        .filter(|v| !v.trim().is_empty())
        .ok_or(Error::Data)?;
    let amount = body["amount"]["total"]
        .as_i64()
        .filter(|n| *n > 0)
        .ok_or(Error::Data)?;
    let expected = crate::groups::point_units(
        doc["pay_amount"].as_number().ok_or(Error::Data)?.as_str(),
        2,
    )
    .map_err(|_| Error::Data)?;
    if body["trade_state"] != "SUCCESS"
        || body["out_trade_no"] != external
        || ![("appid", "merchant_app_id"), ("mchid", "merchant_id")]
            .into_iter()
            .all(|(k, field)| {
                body[k]
                    .as_str()
                    .is_some_and(|s| merchant_matches(doc, field, s))
            })
        || !accepts_cny_payment(doc)
        || (!super::super::provider_binding::imported_order(doc) && snapshot["currency"] != "CNY")
        || body["amount"]["currency"] != "CNY"
        || expected.abs_diff(i128::from(amount)) > 1
        || doc["payment_trade_no"]
            .as_str()
            .is_some_and(|v| !v.is_empty() && v != external && v != trade)
    {
        return Err(Error::OrderUnavailable);
    }
    Ok((amount, trade))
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
    let mut conn = store.0.acquire().await?;
    let config = official_config(store, &mut conn, instance, "wxpay").await?;
    drop(conn);
    let Some(config) = config else {
        return Ok(Check::Unconfirmed);
    };
    if !merchant_matches(doc, "merchant_id", config.field("mchId")) {
        return Ok(Check::Unconfirmed);
    }
    let mut url =
        reqwest::Url::parse("https://api.mch.weixin.qq.com/v3/pay/transactions/out-trade-no")
            .map_err(|_| Error::Data)?;
    url.path_segments_mut()
        .map_err(|_| Error::Data)?
        .push(external);
    url.query_pairs_mut()
        .append_pair("mchid", config.field("mchId"));
    let path = format!("{}?{}", url.path(), url.query().ok_or(Error::Data)?);
    for attempt in 0..2 {
        let Ok(body) = request(&config, Method::GET, &path, None).await else {
            return Ok(if attempt == 0 {
                Check::QueryFailed("wxpay", instance.to_owned())
            } else {
                Check::PaidMismatch
            });
        };
        if body["trade_state"] != "SUCCESS" {
            if attempt > 0 {
                return Ok(Check::PaidMismatch);
            }
            let unpaid = matches!(
                body["trade_state"].as_str(),
                Some("NOTPAY" | "CLOSED" | "REVOKED")
            ) && body["out_trade_no"] == external
                && body["mchid"] == config.field("mchId").trim()
                && super::matches_app(&config, body["appid"].as_str())
                && body["appid"]
                    .as_str()
                    .is_some_and(|app| merchant_matches(doc, "merchant_app_id", app));
            if cancel_unpaid
                && (super::super::local_gateway_recharge(doc) || unpaid)
                && (unpaid || closable(doc, &body))
            {
                let close_path = format!("{}/close", url.path());
                let _ = request(
                    &config,
                    Method::POST,
                    &close_path,
                    Some(serde_json::json!({"mchid":config.field("mchId")})),
                )
                .await;
            }
            if unpaid {
                return Ok(Check::Unpaid("wxpay", instance.to_owned()));
            }
            return Ok(Check::Unconfirmed);
        }
        if attempt == 0 && body["amount"]["total"].as_i64().is_none_or(|v| v <= 0) {
            continue;
        }
        if !super::matches_app(&config, body["appid"].as_str())
            || body["mchid"] != config.field("mchId").trim()
        {
            return Ok(Check::PaidMismatch);
        }
        let Ok((amount, trade)) = confirmed(doc, &body) else {
            return Ok(Check::PaidMismatch);
        };
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        if !resolve(store, &mut tx, doc)
            .await?
            .is_some_and(|(key, id)| key == "wxpay" && id == instance)
        {
            return Ok(Check::PaidMismatch);
        }
        let changed = store
            .mark_provider_paid(
                &mut tx,
                doc,
                crate::groups::point_number(i128::from(amount), 2),
                trade,
                "wxpay",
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

pub(super) fn closable(doc: &Value, body: &Value) -> bool {
    let snapshot = &doc["__archive_v1"]["provider_snapshot"];
    body["trade_state"]
        .as_str()
        .is_some_and(|s| !s.is_empty() && s != "SUCCESS")
        && body["out_trade_no"]
            .as_str()
            .is_some_and(|s| !s.is_empty() && doc["out_trade_no"] == s)
        && [("appid", "merchant_app_id"), ("mchid", "merchant_id")]
            .into_iter()
            .all(|(k, field)| {
                body[k]
                    .as_str()
                    .is_some_and(|v| !v.is_empty() && snapshot[field] == v)
            })
}
