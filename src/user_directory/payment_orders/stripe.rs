use super::{Error, Result, Store, opening::Opening};
use crate::payment_config::limits::Channel;
use axum::http::StatusCode;
use reqwest::{Client, RequestBuilder};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;
use zeroize::Zeroizing;

fn intent_request(
    client: &Client,
    secret: &str,
    trade: &str,
    cents: i128,
    subject: &str,
    channel: &Channel,
) -> RequestBuilder {
    let mut fields = form_urlencoded::Serializer::new(String::new());
    fields
        .append_pair("amount", &cents.to_string())
        .append_pair("currency", &channel.currency.to_ascii_lowercase())
        .append_pair("description", subject)
        .append_pair("metadata[orderId]", trade);
    let mut count = 0;
    let mut wechat = false;
    for submethod in &channel.types {
        let method = match submethod.as_str() {
            "wxpay" => {
                wechat = true;
                "wechat_pay"
            }
            "card" | "alipay" | "link" => submethod,
            _ => continue,
        };
        fields.append_pair("payment_method_types[]", method);
        count += 1;
    }
    if count == 0 {
        fields.append_pair("payment_method_types[]", "card");
    }
    if wechat {
        fields.append_pair("payment_method_options[wechat_pay][client]", "web");
    }
    client
        .post("https://api.stripe.com/v1/payment_intents")
        .bearer_auth(secret)
        .header("Idempotency-Key", format!("pi-{trade}"))
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(fields.finish())
}

pub(super) fn prepare(
    opening: &mut Opening,
    cfg: &Value,
    channel: &Channel,
    cents: i128,
    secret: &str,
) -> Result<(Client, reqwest::Request)> {
    let subject = opening.subject(cfg, &channel.currency)?;
    let client = Client::builder()
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| gateway_error())?;
    let request = intent_request(&client, secret, &opening.trade, cents, &subject, channel)
        .build()
        .map_err(|_| gateway_error())?;
    let form = request
        .body()
        .and_then(|b| b.as_bytes())
        .and_then(|b| std::str::from_utf8(b).ok())
        .ok_or(Error::Data)?;
    opening.doc["__archive_v1"]["stripe_intent_form"] = form.into();
    opening.doc["__archive_v1"]["provider_snapshot"]["currency"] = channel.currency.as_str().into();
    Ok((client, request))
}

fn gateway_error() -> Error {
    Error::OrderCreate(
        StatusCode::SERVICE_UNAVAILABLE,
        "PAYMENT_GATEWAY_ERROR",
        "payment gateway error: Stripe payment intent creation failed",
    )
}

#[derive(Deserialize)]
struct Intent {
    id: String,
    client_secret: String,
    currency: String,
    amount: i64,
    metadata: std::collections::BTreeMap<String, String>,
}

pub(super) async fn submit(
    store: &Store,
    client: Client,
    request: reqwest::Request,
    mut opening: Opening,
    pay: i128,
    mode: &str,
    source: &str,
) -> Result<Value> {
    let mut response = client.execute(request).await.map_err(|_| gateway_error())?;
    if !response.status().is_success() {
        if matches!(response.status().as_u16(), 400 | 401 | 403 | 404 | 422) {
            opening.doc["status"] = "FAILED".into();
            let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
            store
                .update_stripe_opening(&mut tx, &mut opening.doc)
                .await?;
            tx.commit().await?;
        }
        return Err(gateway_error());
    }
    let mut bytes = Zeroizing::new(Vec::new());
    while let Some(chunk) = response.chunk().await.map_err(|_| gateway_error())? {
        if bytes.len() + chunk.len() > 256 * 1024 {
            return Err(gateway_error());
        }
        bytes.extend_from_slice(&chunk);
    }
    let intent: Intent = serde_json::from_slice(&bytes).map_err(|_| gateway_error())?;
    if !intent.id.starts_with("pi_")
        || intent.id.contains("_secret_")
        || !intent
            .client_secret
            .starts_with(&format!("{}_secret_", intent.id))
        || i128::from(intent.amount) != pay
        || !intent.currency.eq_ignore_ascii_case("CNY")
        || intent.metadata.get("orderId") != Some(&opening.trade)
    {
        return Err(gateway_error());
    }
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let doc = &mut opening.doc;
    doc["payment_trade_no"] = intent.id.into();
    store.update_stripe_opening(&mut tx, doc).await?;
    let receipt = opening
        .created_receipt(
            store,
            &mut tx,
            mode,
            source,
            json!({"client_secret":intent.client_secret}),
            super::resume::issue(store, &opening.doc),
        )
        .await?;
    tx.commit().await?;
    Ok(receipt)
}

impl Opening {
    pub(super) fn subject(&self, cfg: &Value, currency: &str) -> Result<String> {
        let amount = super::create::cents_text(
            self.doc["principal_amount"]
                .as_number()
                .ok_or(Error::Data)?,
        )?;
        let prefix = cfg["product_name_prefix"].as_str().unwrap_or("").trim();
        let suffix = cfg["product_name_suffix"].as_str().unwrap_or("").trim();
        Ok(if prefix.is_empty() && suffix.is_empty() {
            format!("EasySub2api {amount} {currency}")
        } else {
            format!("{prefix} {amount} {suffix}").trim().into()
        })
    }
    pub(super) async fn created_receipt(
        &self,
        store: &Store,
        db: &mut sqlx::SqliteConnection,
        mode: &str,
        source: &str,
        mut receipt: Value,
        token: Option<String>,
    ) -> Result<Value> {
        let doc = &self.doc;
        let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
        let details = json!({"paymentAmount":doc["principal_amount"],"creditedAmount":doc["amount"],
        "principalAmount":doc["principal_amount"],"feeAmount":doc["fee_amount"],"basePoints":doc["base_points"],
        "bonusPoints":doc["bonus_points"],"creditedPoints":doc["credited_points"],"currency":doc["currency"],
        "payAmount":doc["pay_amount"],"paymentType":doc["payment_type"],"orderType":"balance","paymentSource":source});
        let audit = json!({"id":uuid::Uuid::now_v7(),"order_id":self.id,"action":"ORDER_CREATED",
        "operator":format!("user:{}",doc["user_id"].as_str().ok_or(Error::Data)?),"detail":details.to_string(),"created_at":now});
        store
            .store_payment_record(db, "audit", &audit, now.timestamp_micros(), None)
            .await
            .map_err(|_| Error::OrderUnavailable)?;
        receipt["order_id"] = json!(self.id);
        receipt["result_type"] = "order_created".into();
        if let Some(token) = token {
            receipt["resume_token"] = token.into();
        }
        if !mode.is_empty() {
            receipt["payment_mode"] = mode.into();
        }
        for key in [
            "amount",
            "pay_amount",
            "wallet_amount",
            "wallet_bonus_amount",
            "wallet_recharge_amount",
            "gateway_base_amount",
            "wallet_only",
            "fee_rate",
            "principal_amount",
            "fee_amount",
            "base_points",
            "bonus_points",
            "credited_points",
            "affiliate_rebate_points",
            "status",
            "payment_type",
            "out_trade_no",
            "currency",
            "expires_at",
            "bonus_tier_snapshot",
        ] {
            if let Some(value) = doc.get(key) {
                receipt[key] = value.clone();
            }
        }
        Ok(receipt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intent_request_uses_external_trade_number_and_configured_submethods() {
        let channel = Channel::new("stripe".into(), "link,wxpay,ignored", "", "CNY", "");
        let request = intent_request(
            &Client::new(),
            "synthetic",
            "sub2_test",
            1234,
            "EasySub2api 12.00 CNY",
            &channel,
        )
        .build()
        .unwrap();
        assert_eq!(
            request.url().as_str(),
            "https://api.stripe.com/v1/payment_intents"
        );
        assert_eq!(request.headers()["idempotency-key"], "pi-sub2_test");
        let fields: Vec<_> =
            form_urlencoded::parse(request.body().unwrap().as_bytes().unwrap()).collect();
        let values = |key: &str| {
            fields
                .iter()
                .filter(|(k, _)| k == key)
                .map(|(_, v)| v.as_ref())
                .collect::<Vec<_>>()
        };
        assert_eq!(values("metadata[orderId]"), ["sub2_test"]);
        assert_eq!(values("amount"), ["1234"]);
        assert_eq!(values("currency"), ["cny"]);
        assert_eq!(values("payment_method_types[]"), ["link", "wechat_pay"]);
        assert_eq!(
            values("payment_method_options[wechat_pay][client]"),
            ["web"]
        );
    }
}
