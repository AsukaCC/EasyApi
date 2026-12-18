use super::{Error, Result, opening::Opening};
use crate::user_directory::provider_directory::managed::Input;
use base64::{Engine, engine::general_purpose::STANDARD};
use rsa::{
    Pkcs1v15Sign, RsaPrivateKey, RsaPublicKey,
    pkcs1::{DecodeRsaPrivateKey, DecodeRsaPublicKey},
    pkcs8::{DecodePrivateKey, DecodePublicKey},
};
use serde::Deserialize;
use serde_json::{Value, json, value::RawValue};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, time::Duration};
mod notification;
mod query;
pub(super) mod refund;
pub(in crate::user_directory) use notification::receive;
pub(super) use query::check_paid;

enum Operation {
    Precreate,
    Query,
    Close,
    Refund,
    RefundQuery,
}

impl Operation {
    fn method(&self) -> &'static str {
        match self {
            Self::Precreate => "alipay.trade.precreate",
            Self::Query => "alipay.trade.query",
            Self::Close => "alipay.trade.close",
            Self::Refund => "alipay.trade.refund",
            Self::RefundQuery => "alipay.trade.fastpay.refund.query",
        }
    }
}

const GATEWAY: &str = "https://openapi.alipay.com/gateway.do";
fn error() -> Error {
    Error::OrderCreate(
        axum::http::StatusCode::SERVICE_UNAVAILABLE,
        "PAYMENT_GATEWAY_ERROR",
        "payment gateway error: Alipay order creation failed",
    )
}

fn der(raw: &str) -> Result<zeroize::Zeroizing<Vec<u8>>> {
    let body = zeroize::Zeroizing::new(
        raw.lines()
            .map(str::trim)
            .filter(|l| !l.starts_with("-----"))
            .collect::<String>(),
    );
    STANDARD
        .decode(body.as_bytes())
        .map(zeroize::Zeroizing::new)
        .map_err(|_| error())
}
fn private_key(raw: &str) -> Result<RsaPrivateKey> {
    let bytes = der(raw)?;
    RsaPrivateKey::from_pkcs8_der(&bytes)
        .or_else(|_| RsaPrivateKey::from_pkcs1_der(&bytes))
        .map_err(|_| error())
}
fn signed(
    key: &RsaPrivateKey,
    app: &str,
    method: &str,
    biz: Value,
    notify: &str,
    ret: &str,
) -> Result<String> {
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now())
        .with_timezone(&chrono_tz::Asia::Shanghai);
    let timestamp = now.format("%Y-%m-%d %H:%M:%S").to_string();
    let content = biz.to_string();
    let mut fields = BTreeMap::from([
        ("app_id", app),
        ("method", method),
        ("format", "JSON"),
        ("charset", "utf-8"),
        ("sign_type", "RSA2"),
        ("timestamp", &timestamp),
        ("version", "1.0"),
        ("biz_content", &content),
    ]);
    if !notify.is_empty() {
        fields.insert("notify_url", notify);
    }
    if !ret.is_empty() {
        fields.insert("return_url", ret);
    }
    let canonical = fields
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("&");
    let signature = STANDARD.encode(
        key.sign(Pkcs1v15Sign::new::<Sha256>(), &Sha256::digest(canonical))
            .map_err(|_| error())?,
    );
    fields.insert("sign", &signature);
    Ok(form_urlencoded::Serializer::new(String::new())
        .extend_pairs(fields)
        .finish())
}

async fn request(form: String, public: &RsaPublicKey, operation: Operation) -> Result<Value> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|_| error())?;
    let mut response = client
        .post(GATEWAY)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(form)
        .send()
        .await
        .map_err(|_| error())?
        .error_for_status()
        .map_err(|_| error())?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| error())? {
        if bytes.len() + chunk.len() > 1 << 20 {
            return Err(error());
        }
        bytes.extend_from_slice(&chunk);
    }
    verified_body(&bytes, public, operation)
}

fn verified_body(bytes: &[u8], public: &RsaPublicKey, operation: Operation) -> Result<Value> {
    #[derive(Deserialize)]
    struct Response<'a> {
        #[serde(borrow)]
        alipay_trade_precreate_response: Option<&'a RawValue>,
        #[serde(borrow)]
        alipay_trade_query_response: Option<&'a RawValue>,
        #[serde(borrow)]
        alipay_trade_close_response: Option<&'a RawValue>,
        #[serde(borrow)]
        alipay_trade_refund_response: Option<&'a RawValue>,
        #[serde(borrow)]
        alipay_trade_fastpay_refund_query_response: Option<&'a RawValue>,
        sign: String,
    }
    let envelope: Response = serde_json::from_slice(bytes).map_err(|_| error())?;
    let raw = match operation {
        Operation::Precreate => envelope.alipay_trade_precreate_response,
        Operation::Query => envelope.alipay_trade_query_response,
        Operation::Close => envelope.alipay_trade_close_response,
        Operation::Refund => envelope.alipay_trade_refund_response,
        Operation::RefundQuery => envelope.alipay_trade_fastpay_refund_query_response,
    }
    .ok_or_else(error)?
    .get();
    let sig = STANDARD.decode(envelope.sign).map_err(|_| error())?;
    public
        .verify(
            Pkcs1v15Sign::new::<Sha256>(),
            &Sha256::digest(raw.as_bytes()),
            &sig,
        )
        .map_err(|_| error())?;
    serde_json::from_str(raw).map_err(|_| error())
}

async fn precreate(form: String, public: &RsaPublicKey, trade: &str) -> Result<String> {
    let body = request(form, public, Operation::Precreate).await?;
    if body["code"] != "10000"
        || body["out_trade_no"]
            .as_str()
            .is_some_and(|v| !v.is_empty() && v != trade)
    {
        return Err(error());
    }
    body["qr_code"]
        .as_str()
        .filter(|v| !v.trim().is_empty())
        .map(|v| v.replace('\0', ""))
        .ok_or_else(error)
}

pub(super) async fn details(
    config: &Input,
    opening: &Opening,
    cfg: &Value,
    mode: &str,
    mobile: bool,
    token: Option<&str>,
) -> Result<(String, String, String)> {
    let key = private_key(config.field("privateKey"))?;
    let public = public_key(config)?;
    let money =
        super::create::cents_text(opening.doc["pay_amount"].as_number().ok_or(Error::Data)?)?;
    let subject = opening.subject(cfg, "CNY")?;
    let sign = |method, product, ret: &str| {
        signed(
            &key,
            config.field("appId"),
            method,
            json!({"out_trade_no":opening.trade,"total_amount":money,"subject":subject,"product_code":product}),
            config.field("notifyUrl"),
            ret,
        )
    };
    if (mobile && cfg["alipay_mobile_precreate_deep_link"] == true)
        || (!mobile && !mode.trim().eq_ignore_ascii_case("redirect"))
    {
        let form = sign(Operation::Precreate.method(), "FACE_TO_FACE_PAYMENT", "")?;
        match precreate(form, &public, &opening.trade).await {
            Ok(qr) => return Ok((opening.trade.clone(), String::new(), qr)),
            Err(err) if mobile => return Err(err),
            Err(_) => {}
        }
    }
    let (method, product) = if mobile {
        ("alipay.trade.wap.pay", "QUICK_WAP_WAY")
    } else {
        ("alipay.trade.page.pay", "FAST_INSTANT_TRADE_PAY")
    };
    let ret = opening.gateway_return_url(config.field("returnUrl"), token)?;
    let form = sign(method, product, &ret)?;
    Ok((
        opening.trade.clone(),
        format!("{GATEWAY}?{form}"),
        String::new(),
    ))
}

#[cfg(test)]
mod tests;

fn public_key(config: &Input) -> Result<RsaPublicKey> {
    let public = config.field("publicKey");
    let bytes = der(if public.is_empty() {
        config.field("alipayPublicKey")
    } else {
        public
    })?;
    RsaPublicKey::from_public_key_der(&bytes)
        .or_else(|_| RsaPublicKey::from_pkcs1_der(&bytes))
        .map_err(|_| error())
}
