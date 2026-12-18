use super::{Error, Result, Store, opening::Opening};
use crate::user_directory::provider_directory::managed::Input;
use reqwest::{Client, RequestBuilder};
use serde_json::{Number, Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex},
    time::Duration,
};
use zeroize::Zeroizing;

fn error() -> Error {
    Error::OrderCreate(
        axum::http::StatusCode::SERVICE_UNAVAILABLE,
        "PAYMENT_GATEWAY_ERROR",
        "Airwallex payment gateway error",
    )
}

struct Token {
    text: Zeroizing<String>,
    expires: i64,
}
type Slot = Arc<tokio::sync::Mutex<Option<Token>>>;
static TOKENS: LazyLock<Mutex<HashMap<[u8; 32], Slot>>> = LazyLock::new(Mutex::default);

async fn response(builder: RequestBuilder) -> Result<Value> {
    let mut res = builder.send().await.map_err(|_| error())?;
    if !res.status().is_success() {
        return Err(error());
    }
    let mut body = Zeroizing::new(Vec::new());
    while let Some(chunk) = res.chunk().await.map_err(|_| error())? {
        if body.len() + chunk.len() > 1 << 20 {
            return Err(error());
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).map_err(|_| error())
}

async fn access_token(client: &Client, base: &str, config: &Input) -> Result<Zeroizing<String>> {
    let account = config.field("accountId").trim();
    let id = config.field("clientId");
    let key = config.field("apiKey");
    let mut hash = Sha256::new();
    for field in [base, id, account, key] {
        hash.update(field.len().to_be_bytes());
        hash.update(field);
    }
    let slot = {
        let mut tokens = TOKENS.lock().map_err(|_| error())?;
        if tokens.len() >= 256 {
            tokens.retain(|_, v| Arc::strong_count(v) > 1);
        }
        tokens.entry(hash.finalize().into()).or_default().clone()
    };
    let mut guard = slot.lock().await;
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp();
    if let Some(token) = guard.as_ref()
        && token.expires > now + 120
    {
        return Ok(token.text.clone());
    }
    let mut req = client
        .post(format!("{base}/authentication/login"))
        .header("content-type", "application/json")
        .header("x-client-id", id)
        .header("x-api-key", key);
    if !account.is_empty() {
        req = req.header("x-login-as", account)
    }
    let auth = response(req).await?;
    let text: Zeroizing<String> = Zeroizing::new(
        auth["token"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(error)?
            .into(),
    );
    let expires = auth["expires_at"]
        .as_str()
        .and_then(|v| {
            chrono::DateTime::parse_from_rfc3339(v)
                .or_else(|_| chrono::DateTime::parse_from_str(v, "%Y-%m-%dT%H:%M:%S%.f%z"))
                .ok()
        })
        .map_or(now + 1500, |t| t.timestamp());
    *guard = Some(Token {
        text: text.clone(),
        expires,
    });
    Ok(text)
}

fn payload(
    trade: &str,
    amount: &Number,
    currency: &str,
    ret: &str,
    descriptor: &str,
) -> Result<Value> {
    let formatted = super::create::cents_text(amount)?;
    let id = deterministic_id(&["payment-intent", trade, &formatted, currency]);
    let mut body = json!({"request_id":id,"amount":amount,"merchant_order_id":trade,"currency":currency,"metadata":{"order_id":trade}});
    if !ret.is_empty() {
        body["return_url"] = ret.into()
    }
    if !descriptor.trim().is_empty() {
        body["descriptor"] = descriptor.trim().into()
    }
    Ok(body)
}

mod notification;
mod query;
pub(super) mod refund;

fn deterministic_id(parts: &[&str]) -> uuid::Uuid {
    let digest = Sha256::digest(parts.join("\0"));
    let mut bytes = [0; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    uuid::Uuid::from_bytes(bytes)
}
pub(in crate::user_directory) use notification::receive;
pub(super) use query::check_paid;

fn endpoint(config: &Input) -> Result<(&'static str, &'static str)> {
    let host = config
        .field("apiBase")
        .trim()
        .parse::<axum::http::Uri>()
        .map_err(|_| error())?;
    Ok(match host.host().map(str::to_ascii_lowercase).as_deref() {
        Some("api-demo.airwallex.com") => ("https://api-demo.airwallex.com/api/v1", "demo"),
        Some("api.airwallex.com") => ("https://api.airwallex.com/api/v1", "prod"),
        _ => return Err(error()),
    })
}

async fn intent(config: &Input, opening: &Opening, token: Option<&str>) -> Result<(String, Value)> {
    let (base, env) = endpoint(config)?;
    let amount = opening.doc["pay_amount"].as_number().ok_or(Error::Data)?;
    let currency = opening.doc["currency"].as_str().ok_or(Error::Data)?;
    let body = payload(
        &opening.trade,
        amount,
        currency,
        &opening.gateway_return_url("", token)?,
        config.field("descriptor"),
    )?;
    let result = response(
        authorized(
            config,
            base,
            reqwest::Method::POST,
            "/pa/payment_intents/create",
        )
        .await?
        .body(body.to_string()),
    )
    .await?;
    let field = |k: &str| {
        result[k]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(error)
    };
    let id = field("id")?;
    let country = config.field("countryCode").trim().to_ascii_uppercase();
    Ok((
        id.replace('\0', ""),
        json!({"intent_id":id,"client_secret":field("client_secret")?,"currency":currency,"payment_env":env,"country_code":if country.is_empty(){"CN"}else{&country}}),
    ))
}

async fn authorized(
    config: &Input,
    base: &str,
    method: reqwest::Method,
    path: &str,
) -> Result<RequestBuilder> {
    let client = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|_| error())?;
    let access = access_token(&client, base, config).await?;
    let mut req = client
        .request(method, format!("{base}{path}"))
        .bearer_auth(access.as_str())
        .header("content-type", "application/json");
    let account = config.field("accountId").trim();
    if !account.is_empty() {
        req = req.header("x-on-behalf-of", account)
    }
    Ok(req)
}

pub(super) async fn submit(
    store: &Store,
    config: &Input,
    opening: Opening,
    mode: &str,
    source: &str,
    token: Option<String>,
) -> Result<Value> {
    let (details, checkout) = match intent(config, &opening, token.as_deref()).await {
        Ok((id, checkout)) => (Ok((id, String::new(), String::new())), checkout),
        Err(e) => (Err(e), Value::Null),
    };
    let mut receipt = opening
        .finish_gateway(store, mode, source, token, details)
        .await?;
    receipt
        .as_object_mut()
        .ok_or(Error::Data)?
        .extend(checkout.as_object().ok_or(Error::Data)?.clone());
    Ok(receipt)
}

#[cfg(test)]
mod tests;
