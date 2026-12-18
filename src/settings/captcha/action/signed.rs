use crate::auth::Error;
use chrono::{DateTime, Utc};
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};
use std::time::SystemTime;

fn hash(data: impl AsRef<[u8]>) -> String {
    hex::encode(Sha256::digest(data))
}
fn mac(key: &[u8], text: &str) -> [u8; 32] {
    let mut h = Hmac::<Sha256>::new_from_slice(key).expect("HMAC accepts arbitrary key lengths");
    h.update(text.as_bytes());
    h.finalize().into_bytes().into()
}

pub(super) fn tencent(
    host: &str,
    id: &str,
    key: &str,
    body: String,
) -> Result<reqwest::Request, Error> {
    let now = DateTime::<Utc>::from(SystemTime::now());
    let date = now.format("%Y-%m-%d").to_string();
    let timestamp = now.timestamp();
    let content = "application/json; charset=utf-8";
    let canonical = format!(
        "POST\n/\n\ncontent-type:{content}\nhost:{host}\n\ncontent-type;host\n{}",
        hash(&body)
    );
    let scope = format!("{date}/captcha/tc3_request");
    let text = format!("TC3-HMAC-SHA256\n{timestamp}\n{scope}\n{}", hash(canonical));
    let date_key = mac(format!("TC3{key}").as_bytes(), &date);
    let service_key = mac(&date_key, "captcha");
    let signing_key = mac(&service_key, "tc3_request");
    let signature = hex::encode(mac(&signing_key, &text));
    let auth = format!(
        "TC3-HMAC-SHA256 Credential={id}/{scope}, SignedHeaders=content-type;host, Signature={signature}"
    );
    axum::http::Request::post(format!("https://{host}/"))
        .header("content-type", content)
        .header("authorization", auth)
        .header("x-tc-action", "DescribeCaptchaResult")
        .header("x-tc-version", "2019-07-22")
        .header("x-tc-timestamp", timestamp.to_string())
        .body(body)
        .map_err(|_| Error::Unavailable)?
        .try_into()
        .map_err(|_| Error::Unavailable)
}

pub(in crate::settings::captcha) fn aliyun(
    host: &str,
    id: &str,
    key: &str,
    body: String,
) -> Result<reqwest::Request, Error> {
    let date = DateTime::<Utc>::from(SystemTime::now())
        .format("%Y-%m-%dT%H:%M:%SZ")
        .to_string();
    let nonce = uuid::Uuid::now_v7().to_string();
    let digest = hash(&body);
    let headers = [
        ("host", host),
        ("x-acs-action", "VerifyIntelligentCaptcha"),
        ("x-acs-content-sha256", &digest),
        ("x-acs-date", &date),
        ("x-acs-signature-nonce", &nonce),
        ("x-acs-version", "2023-03-05"),
    ];
    let names = headers
        .iter()
        .map(|(name, _)| *name)
        .collect::<Vec<_>>()
        .join(";");
    let mut canonical = String::from("POST\n/\n\n");
    let mut request = axum::http::Request::post(format!("https://{host}/"));
    for (name, value) in headers {
        canonical.push_str(&format!("{name}:{value}\n"));
        request = request.header(name, value);
    }
    canonical.push_str(&format!("\n{names}\n{digest}"));
    let signature = hex::encode(mac(
        key.as_bytes(),
        &format!("ACS3-HMAC-SHA256\n{}", hash(canonical)),
    ));
    let auth =
        format!("ACS3-HMAC-SHA256 Credential={id},SignedHeaders={names},Signature={signature}");
    request
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", auth)
        .body(body)
        .map_err(|_| Error::Unavailable)?
        .try_into()
        .map_err(|_| Error::Unavailable)
}
