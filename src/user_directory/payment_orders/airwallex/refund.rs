use super::{Error, Input, Result, Value, authorized, deterministic_id, endpoint, response};
use crate::payment_config::stripe_refund::{RefundReceipt, RefundStatus};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Number, json};

#[derive(Serialize, Deserialize)]
pub(in crate::user_directory::payment_orders) struct Order {
    instance: String,
    intent: String,
    account: String,
    currency: String,
    env: String,
}

impl Order {
    pub(in crate::user_directory::payment_orders) fn bind(
        doc: &Value,
        instance: &str,
        config: &Input,
    ) -> Result<Self> {
        let snapshot = &doc["__archive_v1"]["provider_snapshot"];
        let intent = doc["payment_trade_no"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or(Error::Data)?;
        let account = config.field("accountId").trim();
        let currency = config.field("currency").trim().to_ascii_uppercase();
        let currency = if currency.is_empty() {
            "CNY".into()
        } else {
            currency
        };
        for (field, expected) in [
            (&doc["provider_instance_id"], instance),
            (&snapshot["provider_instance_id"], instance),
            (&snapshot["provider_key"], "airwallex"),
            (&snapshot["currency"], currency.as_str()),
            (&snapshot["merchant_id"], account),
        ] {
            if field
                .as_str()
                .is_some_and(|s| !s.trim().is_empty() && !s.trim().eq_ignore_ascii_case(expected))
            {
                return Err(Error::OrderUnavailable);
            }
        }
        if doc["currency"] != currency {
            return Err(Error::OrderUnavailable);
        }
        Ok(Self {
            instance: instance.into(),
            intent: intent.trim().into(),
            account: account.into(),
            currency,
            env: endpoint(config)?.1.into(),
        })
    }

    pub(in crate::user_directory::payment_orders) async fn perform(
        &self,
        config: &Input,
        amount: &str,
        request: &str,
        saved: &str,
        reason: &str,
    ) -> Result<RefundReceipt> {
        let (base, env) = endpoint(config)?;
        let configured = config.field("currency").trim();
        let currency = if configured.is_empty() {
            "CNY"
        } else {
            configured
        };
        if env != self.env
            || config.field("accountId").trim() != self.account
            || !currency.eq_ignore_ascii_case(&self.currency)
        {
            return Err(Error::OrderUnavailable);
        }
        let scale = crate::payment_config::stripe_refund::refund_currency_unit(&self.currency).0;
        let units = crate::groups::point_units(amount, scale)
            .ok()
            .filter(|v| *v > 0)
            .ok_or(Error::Data)?;
        let factor = 10_i128.pow(scale);
        let formatted = if scale == 0 {
            units.to_string()
        } else {
            format!(
                "{}.{:0width$}",
                units / factor,
                units % factor,
                width = scale as usize
            )
        };
        let identity = if request.trim().is_empty() {
            formatted.as_str()
        } else {
            request.trim()
        };
        let id = deterministic_id(&["refund", &self.intent, identity]).to_string();
        let saved = saved.trim();
        let req = if saved.is_empty() {
            let number = formatted.parse::<Number>().map_err(|_| Error::Data)?;
            let reason = if reason.trim().is_empty() {
                "refund"
            } else {
                reason.trim()
            };
            let body = json!({"payment_intent_id":self.intent,"amount":number,"request_id":id,"reason":reason});
            authorized(config, base, Method::POST, "/pa/refunds/create")
                .await?
                .body(body.to_string())
        } else {
            if matches!(saved, "." | "..") {
                return Err(Error::Data);
            }
            let mut url = reqwest::Url::parse("https://api.airwallex.com/pa/refunds")
                .map_err(|_| Error::Data)?;
            url.path_segments_mut()
                .map_err(|_| Error::Data)?
                .push(saved);
            authorized(config, base, Method::GET, url.path()).await?
        };
        receipt(
            &response(req).await?,
            saved,
            &self.intent,
            &id,
            units,
            &self.currency,
        )
    }
}

pub(super) fn receipt(
    body: &Value,
    saved: &str,
    intent: &str,
    request: &str,
    units: i128,
    currency: &str,
) -> Result<RefundReceipt> {
    if !body.is_object() {
        return Err(Error::Data);
    }
    let id = body["id"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(saved);
    if id.is_empty() || (!saved.is_empty() && saved != id) {
        return Err(Error::Data);
    }
    for (k, expected) in [("payment_intent_id", intent), ("request_id", request)] {
        if !body[k].is_null() && body[k] != expected {
            return Err(Error::Data);
        }
    }
    if !body["currency"].is_null()
        && !body["currency"]
            .as_str()
            .is_some_and(|s| s.trim().eq_ignore_ascii_case(currency))
    {
        return Err(Error::Data);
    }
    if !body["amount"].is_null() {
        let raw = body["amount"]
            .as_number()
            .map(|n| n.as_str())
            .or_else(|| body["amount"].as_str())
            .ok_or(Error::Data)?;
        let scale = crate::payment_config::stripe_refund::refund_currency_unit(currency).0;
        if crate::groups::point_units(raw, scale).ok() != Some(units) {
            return Err(Error::Data);
        }
    }
    let status = match body["status"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_ascii_uppercase()
        .as_str()
    {
        "SETTLED" => RefundStatus::Succeeded,
        "FAILED" => RefundStatus::Failed,
        _ => RefundStatus::Pending,
    };
    Ok(RefundReceipt {
        id: id.into(),
        status,
    })
}

pub(in crate::user_directory::payment_orders) async fn submit_or_query(
    config: &super::Input,
    doc: &Value,
    first: bool,
) -> Result<RefundReceipt> {
    let order: Order = serde_json::from_value(doc["airwallex"].clone()).map_err(|_| Error::Data)?;
    let result = &doc["response"];
    order
        .perform(
            config,
            result["gateway_amount"]
                .as_number()
                .ok_or(Error::Data)?
                .as_str(),
            doc["provider_request_id"].as_str().ok_or(Error::Data)?,
            result["provider_refund_id"].as_str().unwrap_or(""),
            if first {
                result["reason"].as_str().unwrap_or("")
            } else {
                "refund status recovery"
            },
        )
        .await
}
