use super::super::{Error, Result, Store, airwallex, alipay, provider_binding, wxpay};
use crate::{
    payment_config::stripe_refund::{RefundReceipt, StripeRefund},
    user_directory::provider_directory::managed::{self, Input},
};
use serde_json::{Value, json};
use sqlx::SqliteConnection;

pub(super) enum Resolution {
    Ready(Channel),
    Failed(&'static str, String),
    MissingConfig,
}

pub(super) struct Channel {
    pub key: &'static str,
    pub binding: Value,
    config: Input,
}

pub(super) async fn resolve(
    store: &Store,
    db: &mut SqliteConnection,
    order: &Value,
) -> Result<Resolution> {
    use Resolution::{Failed, MissingConfig, Ready};
    if order["payment_trade_no"]
        .as_str()
        .is_none_or(|s| s.trim().is_empty())
    {
        return Ok(Failed(
            "MISSING_TRADE_NO",
            "payment order has no provider trade number".into(),
        ));
    }
    let provider = match provider_binding::refund(store, db, order).await? {
        Ok(provider) => provider,
        Err(message) => return Ok(Failed("PROVIDER_UNAVAILABLE", message.into())),
    };
    let instance = provider.id.as_str();
    let snapshot = &order["__archive_v1"]["provider_snapshot"];
    let key = match provider.key.as_str() {
        "easypay" => {
            return Ok(
                match managed::easypay_refund_failure(
                    store,
                    db,
                    instance,
                    snapshot["merchant_id"].as_str().unwrap_or_default(),
                )
                .await?
                {
                    Some((code, message)) => Failed(code, message),
                    None => MissingConfig,
                },
            );
        }
        "alipay" => "alipay",
        "wxpay" => "wxpay",
        "airwallex" => "airwallex",
        "stripe" => "stripe",
        _ => return Ok(MissingConfig),
    };
    let Some(config) = managed::official_config(store, db, instance, key).await? else {
        return Ok(MissingConfig);
    };
    if let Some((code, message)) = config.official_refund_failure(snapshot) {
        return Ok(Failed(code, message));
    }
    let binding = match key {
        "airwallex" => match airwallex::refund::Order::bind(order, instance, &config) {
            Ok(bound) => json!(bound),
            Err(Error::OrderUnavailable) => {
                return Ok(Failed(
                    "PROVIDER_METADATA_MISMATCH",
                    "Airwallex instance metadata differs from order".into(),
                ));
            }
            Err(error) => return Err(error),
        },
        "wxpay" => match wxpay::refund::Order::bind(order, instance, &config) {
            Ok(bound) => json!({"instance":instance,"order":bound}),
            Err(Error::OrderUnavailable) => {
                return Ok(Failed(
                    "PROVIDER_METADATA_MISMATCH",
                    "WeChat payment order metadata mismatch".into(),
                ));
            }
            Err(error) => return Err(error),
        },
        "alipay" => {
            let app = config.field("appId").trim();
            if app.is_empty() {
                return Ok(MissingConfig);
            }
            let external = order["out_trade_no"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .ok_or(Error::Data)?;
            json!({"instance":instance,"app_id":app,"out_trade_no":external})
        }
        "stripe" => {
            json!({"instance":instance,"currency":config.refund_currency(),"payment_intent":order["payment_trade_no"]})
        }
        _ => return Err(Error::Data),
    };
    Ok(Ready(Channel {
        key,
        binding,
        config,
    }))
}

impl Channel {
    pub(super) async fn submit_or_query(
        mut self,
        doc: &Value,
        first: bool,
        started: chrono::DateTime<chrono::Utc>,
    ) -> Result<RefundReceipt> {
        match self.key {
            "wxpay" => wxpay::refund::submit_or_query(&self.config, doc, first).await,
            "airwallex" => airwallex::refund::submit_or_query(&self.config, doc, first).await,
            "alipay" => alipay::refund::submit_or_query(&self.config, doc, first).await,
            "stripe" => {
                let response = &doc["response"];
                let receipt = response["provider_refund_id"].as_str();
                if !super::dispatch::can_query(receipt, &response["submitted_at"], started) {
                    return Err(Error::OrderUnavailable);
                }
                let call = StripeRefund {
                    payment_intent: self.binding["payment_intent"].as_str().ok_or(Error::Data)?,
                    request_id: doc["provider_request_id"].as_str().ok_or(Error::Data)?,
                    amount: response["gateway_amount"]
                        .as_number()
                        .ok_or(Error::Data)?
                        .as_str(),
                    currency: self.binding["currency"].as_str().ok_or(Error::Data)?,
                };
                let secret = self.config.take_stripe_order_secret().ok_or(Error::Data)?;
                call.submit_or_query(&secret, receipt)
                    .await
                    .map_err(|_| Error::OrderUnavailable)
            }
            _ => Err(Error::Data),
        }
    }
}
