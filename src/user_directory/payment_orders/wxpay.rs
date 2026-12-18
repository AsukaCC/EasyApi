use super::{Error, Result, opening::Opening};
use crate::user_directory::provider_directory::managed::{Input, wxpay::keys};
use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::Method;
use rsa::Pkcs1v15Sign;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::time::Duration;
mod notification;
mod query;
pub(super) mod refund;
pub(in crate::user_directory) use notification::receive;
pub(super) use query::check_paid;

fn error() -> Error {
    Error::OrderCreate(
        axum::http::StatusCode::SERVICE_UNAVAILABLE,
        "PAYMENT_GATEWAY_ERROR",
        "WeChat payment gateway error",
    )
}

fn matches_app(config: &Input, app: Option<&str>) -> bool {
    app.is_some_and(|app| {
        !app.is_empty()
            && ["appId", "mpAppId"]
                .iter()
                .any(|key| config.field(key).trim() == app)
    })
}
fn now() -> i64 {
    chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp()
}

async fn request(config: &Input, method: Method, path: &str, body: Option<Value>) -> Result<Value> {
    let (private, public) = keys(config)?;
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|_| error())?;
    let nonce = hex::encode(random);
    let timestamp = now();
    let body = body.map(|v| v.to_string()).unwrap_or_default();
    let message = format!("{method}\n{path}\n{timestamp}\n{nonce}\n{body}\n");
    let signature = STANDARD.encode(
        private
            .sign(Pkcs1v15Sign::new::<Sha256>(), &Sha256::digest(message))
            .map_err(|_| error())?,
    );
    let merchant = config.field("mchId");
    let serial = config.field("certSerial");
    if [merchant, serial]
        .iter()
        .any(|s| s.contains(['"', '\\', '\n', '\r']))
    {
        return Err(error());
    }
    let authorization = format!(
        "WECHATPAY2-SHA256-RSA2048 mchid=\"{merchant}\",nonce_str=\"{nonce}\",timestamp=\"{timestamp}\",serial_no=\"{serial}\",signature=\"{signature}\""
    );
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|_| error())?;
    let mut res = client
        .request(method, format!("https://api.mch.weixin.qq.com{path}"))
        .header("Authorization", authorization)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .header("Wechatpay-Serial", config.field("publicKeyId"))
        .body(body)
        .send()
        .await
        .map_err(|_| error())?;
    let headers = res.headers().clone();
    let status = res.status();
    let mut bytes = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|_| error())? {
        if bytes.len() + chunk.len() > 1 << 20 {
            return Err(error());
        }
        bytes.extend_from_slice(&chunk);
    }
    if !status.is_success() {
        return Err(rejection(path, &bytes));
    }
    verify_signature(config, &public, &headers, &bytes)?;
    response_body(status, &bytes)
}

const H5_PREPAY: &str = "/v3/pay/transactions/h5";

fn rejection(path: &str, bytes: &[u8]) -> Error {
    const DENIED: &str = "wxpay h5 payments are not authorized for this merchant";
    if path == H5_PREPAY && String::from_utf8_lossy(bytes).contains(DENIED) {
        return Error::PaymentChannel(
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            "WECHAT_H5_NOT_AUTHORIZED",
            "wechat h5 payment is not available for this merchant",
            json!({"action":"open_in_wechat_or_scan_qr"}),
        );
    }
    error()
}

fn verify_signature(
    config: &Input,
    public: &rsa::RsaPublicKey,
    headers: &axum::http::HeaderMap,
    bytes: &[u8],
) -> Result<()> {
    let header = |name: &str| {
        headers
            .get(name)
            .and_then(|s| s.to_str().ok())
            .ok_or_else(error)
    };
    let stamp = header("Wechatpay-Timestamp")?;
    if now().abs_diff(stamp.parse::<i64>().map_err(|_| error())?) > 300
        || header("Wechatpay-Serial")? != config.field("publicKeyId")
    {
        return Err(error());
    }
    let response_nonce = header("Wechatpay-Nonce")?;
    if response_nonce.is_empty() {
        return Err(error());
    }
    let mut hash = Sha256::new();
    hash.update(format!("{stamp}\n{response_nonce}\n"));
    let sig = STANDARD
        .decode(header("Wechatpay-Signature")?)
        .map_err(|_| error())?;
    hash.update(bytes);
    hash.update(b"\n");
    public
        .verify(Pkcs1v15Sign::new::<Sha256>(), &hash.finalize(), &sig)
        .map_err(|_| error())
}

fn response_body(status: reqwest::StatusCode, bytes: &[u8]) -> Result<Value> {
    if status == reqwest::StatusCode::NO_CONTENT && bytes.is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_slice(bytes).map_err(|_| error())
}

fn redirect(h5: &str, ret: &str, order: &str, method: &str) -> Result<String> {
    let h5 = h5.trim();
    if h5.is_empty() || ret.trim().is_empty() {
        return Ok(h5.to_owned());
    }
    let mut url = reqwest::Url::parse(ret.trim()).map_err(|_| error())?;
    if !matches!(url.scheme(), "http" | "https") || url.host().is_none() {
        return Err(error());
    }
    let pairs: Vec<_> = url
        .query_pairs()
        .into_owned()
        .filter(|(k, _)| k != "out_trade_no" && k != "payment_type")
        .collect();
    url.query_pairs_mut()
        .clear()
        .extend_pairs(pairs)
        .append_pair("out_trade_no", order)
        .append_pair("payment_type", method);
    url.set_fragment(None);
    let suffix = form_urlencoded::Serializer::new(String::new())
        .append_pair("redirect_url", url.as_str())
        .finish();
    Ok(format!(
        "{h5}{}{suffix}",
        if h5.contains('?') { "&" } else { "?" }
    ))
}

pub(super) fn jsapi_app(config: &Input) -> &str {
    let mp = config.field("mpAppId").trim();
    if mp.is_empty() {
        config.field("appId").trim()
    } else {
        mp
    }
}

pub(super) fn oauth_redirect(raw: &str) -> String {
    let base = reqwest::Url::parse("https://panel.invalid").expect("static URL");
    let Ok(url) = base.join(raw.trim()) else {
        return "/purchase".into();
    };
    let path = url.path();
    if raw.trim().is_empty()
        || raw.starts_with("//")
        || path.starts_with("//")
        || !(raw.trim().starts_with('/') || reqwest::Url::parse(raw.trim()).is_ok())
    {
        return "/purchase".into();
    }
    let path = if path == "/payment" {
        "/purchase"
    } else {
        path
    };
    url.query()
        .map_or_else(|| path.to_owned(), |q| format!("{path}?{q}"))
}

fn prepay_body(config: &Input, opening: &Opening, cfg: &Value) -> Result<Value> {
    let amount = crate::groups::point_units(
        opening.doc["pay_amount"]
            .as_number()
            .ok_or(Error::Data)?
            .as_str(),
        2,
    )
    .ok()
    .and_then(|v| i64::try_from(v).ok())
    .filter(|v| *v > 0)
    .ok_or_else(error)?;
    let notify = config.field("notifyUrl");
    if notify.trim().is_empty() {
        return Err(error());
    }
    Ok(
        json!({"appid":config.field("appId"),"mchid":config.field("mchId"),"description":opening.subject(cfg,"CNY")?,"out_trade_no":opening.trade,"notify_url":notify,"amount":{"total":amount,"currency":"CNY"}}),
    )
}

pub(super) async fn jsapi(
    config: &Input,
    opening: &Opening,
    cfg: &Value,
    openid: &str,
) -> Result<Value> {
    let app = jsapi_app(config);
    let mut body = prepay_body(config, opening, cfg)?;
    body["appid"] = app.into();
    body["payer"] = json!({"openid":openid});
    if let Some(ip) = opening.doc["client_ip"]
        .as_str()
        .filter(|v| !v.trim().is_empty())
    {
        body["scene_info"] = json!({"payer_client_ip":ip});
    }
    let response = request(
        config,
        Method::POST,
        "/v3/pay/transactions/jsapi",
        Some(body),
    )
    .await?;
    let id = response["prepay_id"]
        .as_str()
        .filter(|v| !v.is_empty() && !v.contains(['\r', '\n']))
        .ok_or_else(error)?;
    let package = format!("prepay_id={id}");
    let stamp = now().to_string();
    let mut random = [0; 16];
    getrandom::fill(&mut random).map_err(|_| error())?;
    let nonce = hex::encode(random);
    let message = format!("{app}\n{stamp}\n{nonce}\n{package}\n");
    let (key, _) = keys(config)?;
    let sig = key
        .sign(Pkcs1v15Sign::new::<Sha256>(), &Sha256::digest(message))
        .map_err(|_| error())?;
    Ok(
        json!({"appId":app,"timeStamp":stamp,"nonceStr":nonce,"package":package,"signType":"RSA","paySign":STANDARD.encode(sig)}),
    )
}

pub(super) async fn details(
    config: &Input,
    opening: &Opening,
    cfg: &Value,
    mobile: bool,
    token: Option<&str>,
) -> Result<(String, String, String)> {
    let mut body = prepay_body(config, opening, cfg)?;
    if mobile {
        let ip = opening.doc["client_ip"]
            .as_str()
            .filter(|v| !v.trim().is_empty())
            .ok_or_else(error)?;
        let mut h5 = json!({"type":"Wap"});
        for (k, v) in [
            ("app_name", config.field("h5AppName")),
            ("app_url", config.field("h5AppUrl")),
        ] {
            if !v.trim().is_empty() {
                h5[k] = v.trim().into();
            }
        }
        body["scene_info"] = json!({"payer_client_ip":ip,"h5_info":h5});
        let response = request(config, Method::POST, H5_PREPAY, Some(body)).await?;
        let url = redirect(
            response["h5_url"].as_str().ok_or_else(error)?,
            &opening.gateway_return_url("", token)?,
            &opening.trade,
            opening.doc["payment_type"].as_str().ok_or(Error::Data)?,
        )?;
        Ok((opening.trade.clone(), url, String::new()))
    } else {
        let response = request(
            config,
            Method::POST,
            "/v3/pay/transactions/native",
            Some(body),
        )
        .await?;
        Ok((
            opening.trade.clone(),
            String::new(),
            response["code_url"]
                .as_str()
                .ok_or_else(error)?
                .replace('\0', ""),
        ))
    }
}

#[cfg(test)]
mod tests;
