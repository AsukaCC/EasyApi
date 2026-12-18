use super::{Error, Operation, Result, private_key, public_key, request, signed};
use crate::payment_config::stripe_refund::{RefundReceipt, RefundStatus};
use serde_json::{Value, json};

pub(super) fn matches_refund(body: &Value, order: &str, id: &str, amount: &str) -> bool {
    let expected = crate::groups::point_units(amount, 2).ok();
    expected.is_some_and(|n| n > 0)
        && [("out_trade_no", order), ("out_request_no", id)]
            .iter()
            .all(|(k, v)| {
                body[*k].is_null() || body[*k].as_str().is_some_and(|s| s.is_empty() || s == *v)
            })
        && (body["refund_amount"].is_null()
            || body["refund_amount"]
                .as_str()
                .is_some_and(|s| s.is_empty() || crate::groups::point_units(s, 2).ok() == expected))
}

pub(in crate::user_directory::payment_orders) async fn submit_or_query(
    config: &super::Input,
    doc: &Value,
    first: bool,
) -> Result<RefundReceipt> {
    let saved = &doc["alipay"];
    let order = saved["out_trade_no"]
        .as_str()
        .filter(|v| !v.is_empty())
        .ok_or(Error::Data)?;
    let id = doc["provider_request_id"]
        .as_str()
        .filter(|v| !v.is_empty())
        .ok_or(Error::Data)?;
    let amount = super::super::create::cents_text(
        doc["response"]["gateway_amount"]
            .as_number()
            .ok_or(Error::Data)?,
    )?;
    perform(
        config,
        saved["app_id"].as_str().ok_or(Error::Data)?,
        order,
        id,
        &amount,
        doc["response"]["reason"].as_str().unwrap_or_default(),
        first,
    )
    .await
}

pub(in crate::user_directory::payment_orders) fn request_identity<'a>(
    request: &'a str,
    receipt: &'a str,
    first: bool,
) -> Option<&'a str> {
    let request = request.trim();
    let receipt = receipt.trim();
    if !receipt.is_empty() && (first || (!request.is_empty() && request != receipt)) {
        return None;
    }
    if !request.is_empty() {
        Some(request)
    } else if !first && !receipt.is_empty() {
        Some(receipt)
    } else {
        None
    }
}

pub(in crate::user_directory::payment_orders) async fn perform(
    config: &super::Input,
    expected_app: &str,
    order: &str,
    id: &str,
    amount: &str,
    reason: &str,
    first: bool,
) -> Result<RefundReceipt> {
    let app = config.field("appId").trim();
    if app.is_empty()
        || expected_app != app
        || order.trim().is_empty()
        || id.trim().is_empty()
        || crate::groups::point_units(amount, 2)
            .ok()
            .is_none_or(|n| n <= 0)
    {
        return Err(Error::PaymentConfigUnproven);
    }
    let key = private_key(config.field("privateKey"))?;
    let public = public_key(config)?;
    let call = async |op: Operation, biz: Value| {
        let form = signed(&key, app, op.method(), biz, "", "")?;
        request(form, &public, op).await
    };
    let mut biz = json!({"out_trade_no":order,"out_request_no":id});
    if !first {
        let body = call(Operation::RefundQuery, biz.clone()).await?;
        if !matches_refund(&body, order, id, amount) {
            return Err(Error::Data);
        }
        if body["code"] == "10000" {
            if body["refund_status"]
                .as_str()
                .is_some_and(|s| s.trim().eq_ignore_ascii_case("REFUND_SUCCESS"))
            {
                if body["out_trade_no"] != order
                    || body["out_request_no"] != id
                    || body["refund_amount"]
                        .as_str()
                        .is_none_or(|s| s.trim().is_empty())
                {
                    return Err(Error::Data);
                }
                return Ok(RefundReceipt {
                    id: id.into(),
                    status: RefundStatus::Succeeded,
                });
            }
        } else if body["sub_code"] != "ACQ.TRADE_NOT_EXIST" {
            return Err(Error::OrderUnavailable);
        }
    }
    biz["refund_amount"] = amount.into();
    biz["refund_reason"] = if first {
        reason.into()
    } else {
        "refund status recovery".into()
    };
    let body = call(Operation::Refund, biz).await?;
    if body["code"] != "10000"
        || body["out_trade_no"] != order
        || !matches_refund(&body, order, id, amount)
    {
        return Err(Error::OrderUnavailable);
    }
    Ok(RefundReceipt {
        id: id.into(),
        status: if body["fund_change"] == "Y" {
            RefundStatus::Succeeded
        } else {
            RefundStatus::Pending
        },
    })
}
