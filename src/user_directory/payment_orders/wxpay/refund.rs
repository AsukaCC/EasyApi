use super::{Error, Input, Method, Result, request};
use crate::payment_config::stripe_refund::{RefundReceipt, RefundStatus};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Serialize, Deserialize)]
pub(in crate::user_directory::payment_orders) struct Order {
    pub(super) merchant: String,
    pub(super) app: String,
    pub(super) external: String,
    pub(super) trade: String,
}

pub(super) struct RefundIds {
    pub submit: String,
    pub query: String,
}

impl RefundIds {
    pub(super) fn new(external: &str, cents: i64, request: &str, saved: &str) -> Self {
        let submit = match request.trim() {
            "" => format!(
                "{}-refund-{}{:02}",
                external.trim(),
                cents / 100,
                cents % 100
            ),
            request => request.to_owned(),
        };
        let query = match saved.trim() {
            "" => submit.clone(),
            saved => saved.to_owned(),
        };
        Self { submit, query }
    }
}

impl Order {
    pub(in crate::user_directory::payment_orders) fn bind(
        doc: &Value,
        instance: &str,
        config: &Input,
    ) -> Result<Self> {
        let snapshot = &doc["__archive_v1"]["provider_snapshot"];
        let expected_app = snapshot["merchant_app_id"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let app = ["appId", "mpAppId"]
            .into_iter()
            .map(|key| config.field(key).trim())
            .find(|app| {
                !app.is_empty()
                    && expected_app.is_none_or(|expected| expected.eq_ignore_ascii_case(app))
            })
            .ok_or(Error::OrderUnavailable)?;
        if doc["currency"] != "CNY"
            || config.field("appId").is_empty()
            || config.field("mchId").is_empty()
            || [
                (&snapshot["provider_key"], "wxpay"),
                (&snapshot["provider_instance_id"], instance),
                (&doc["provider_instance_id"], instance),
                (&snapshot["currency"], "CNY"),
                (&snapshot["merchant_id"], config.field("mchId")),
            ]
            .iter()
            .any(|(value, expected)| {
                value.as_str().is_some_and(|v| {
                    !v.trim().is_empty() && !v.trim().eq_ignore_ascii_case(expected.trim())
                })
            })
        {
            return Err(Error::OrderUnavailable);
        }
        let field = |key: &str| {
            doc[key]
                .as_str()
                .filter(|v| !v.trim().is_empty())
                .map(str::to_owned)
                .ok_or(Error::Data)
        };
        Ok(Self {
            merchant: config.field("mchId").into(),
            app: app.into(),
            external: field("out_trade_no")?,
            trade: field("payment_trade_no")?,
        })
    }

    pub(super) fn receipt(&self, body: &Value, id: &str, cents: i64) -> Result<RefundReceipt> {
        if body["out_trade_no"] != self.external
            || body["transaction_id"] != self.trade
            || body["out_refund_no"] != id
            || body["amount"]["refund"].as_i64() != Some(cents)
            || body["amount"]["total"].as_i64().is_none_or(|n| n < cents)
            || body["amount"]["currency"] != "CNY"
        {
            return Err(Error::OrderUnavailable);
        }
        let status = match body["status"].as_str() {
            Some("SUCCESS") => RefundStatus::Succeeded,
            Some("CLOSED" | "ABNORMAL") => RefundStatus::Failed,
            _ => RefundStatus::Pending,
        };
        Ok(RefundReceipt {
            id: id.into(),
            status,
        })
    }

    pub(in crate::user_directory::payment_orders) async fn perform(
        &self,
        config: &Input,
        call: Call<'_>,
    ) -> Result<RefundReceipt> {
        if !super::matches_app(config, Some(&self.app)) || config.field("mchId") != self.merchant {
            return Err(Error::OrderUnavailable);
        }
        let cents = crate::groups::point_units(call.amount, 2)
            .ok()
            .and_then(|v| i64::try_from(v).ok())
            .filter(|v| *v > 0)
            .ok_or(Error::Data)?;
        let ids = RefundIds::new(&self.external, cents, call.request, call.saved);
        if !call.first {
            let path = path_with_id("/v3/refund/domestic/refunds", &ids.query)?;
            if let Ok(body) = request(config, Method::GET, &path, None).await {
                return self.receipt(&body, &ids.query, cents);
            }
        }
        let mut url =
            reqwest::Url::parse("https://api.mch.weixin.qq.com").map_err(|_| Error::Data)?;
        let path = path_with_id("/v3/pay/transactions/out-trade-no", &self.external)?;
        url.query_pairs_mut().append_pair("mchid", &self.merchant);
        let target = format!("{path}?{}", url.query().ok_or(Error::Data)?);
        let payment = request(config, Method::GET, &target, None).await?;
        let total = payment["amount"]["total"]
            .as_i64()
            .filter(|v| *v >= cents)
            .ok_or(Error::Data)?;
        if payment["appid"] != self.app
            || payment["mchid"] != self.merchant
            || payment["out_trade_no"] != self.external
            || payment["transaction_id"] != self.trade
            || payment["amount"]["currency"] != "CNY"
            || !matches!(payment["trade_state"].as_str(), Some("SUCCESS" | "REFUND"))
        {
            return Err(Error::OrderUnavailable);
        }
        let reason = if call.first {
            call.reason
        } else {
            "refund status recovery"
        };
        let body = json!({"out_trade_no":self.external,"out_refund_no":ids.submit,"reason":reason,"amount":{"currency":"CNY","refund":cents,"total":total}});
        let receipt = request(
            config,
            Method::POST,
            "/v3/refund/domestic/refunds",
            Some(body),
        )
        .await?;
        if receipt["amount"]["total"].as_i64() != Some(total) {
            return Err(Error::OrderUnavailable);
        }
        self.receipt(&receipt, &ids.submit, cents)
    }
}

fn path_with_id(base: &str, id: &str) -> Result<String> {
    let mut url = reqwest::Url::parse("https://api.mch.weixin.qq.com").map_err(|_| Error::Data)?;
    url.set_path(base);
    if matches!(id, "." | ".." | "") {
        return Err(Error::Data);
    }
    url.path_segments_mut().map_err(|_| Error::Data)?.push(id);
    Ok(url.path().into())
}

pub(in crate::user_directory::payment_orders) struct Call<'a> {
    pub amount: &'a str,
    pub request: &'a str,
    pub saved: &'a str,
    pub reason: &'a str,
    pub first: bool,
}

pub(in crate::user_directory::payment_orders) async fn submit_or_query(
    config: &super::Input,
    doc: &Value,
    first: bool,
) -> Result<RefundReceipt> {
    let channel = &doc["wxpay"];
    let order =
        serde_json::from_value::<Order>(channel["order"].clone()).map_err(|_| Error::Data)?;
    order
        .perform(
            config,
            Call {
                amount: doc["response"]["gateway_amount"]
                    .as_number()
                    .ok_or(Error::Data)?
                    .as_str(),
                request: doc["provider_request_id"].as_str().ok_or(Error::Data)?,
                saved: doc["response"]["provider_refund_id"].as_str().unwrap_or(""),
                reason: doc["response"]["reason"].as_str().unwrap_or(""),
                first,
            },
        )
        .await
}
