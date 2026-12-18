use super::Error;
use reqwest::{Client, Request};
use serde_json::Value;
use std::time::Duration;

fn client() -> Result<Client, Error> {
    Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| Error::CaptchaProbe)
}

async fn response(client: &Client, request: Request) -> Result<(bool, Value), Error> {
    let mut response = client
        .execute(request)
        .await
        .map_err(|_| Error::CaptchaProbe)?;
    let success = response.status().is_success();
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| Error::CaptchaProbe)? {
        if bytes.len() + chunk.len() > 65536 {
            return Err(Error::CaptchaProbe);
        }
        bytes.extend_from_slice(&chunk);
    }
    let body: Value = serde_json::from_slice(&bytes).map_err(|_| Error::CaptchaProbe)?;
    if !body.is_object() {
        return Err(Error::CaptchaProbe);
    }
    Ok((success, body))
}

pub(super) async fn turnstile(secret: &str) -> Result<(), Error> {
    let client = client()?;
    let body = form_urlencoded::Serializer::new(String::new())
        .append_pair("secret", secret)
        .append_pair("response", "test-validation")
        .finish();
    let request = client
        .post("https://challenges.cloudflare.com/turnstile/v0/siteverify")
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(body)
        .build()
        .map_err(|_| Error::CaptchaProbe)?;
    let (ok, body) = response(&client, request).await?;
    if body["error-codes"]
        .as_array()
        .is_some_and(|codes| codes.iter().any(|v| v == "invalid-input-secret"))
    {
        return Err(Error::AuthSource(
            "TURNSTILE_INVALID_SECRET_KEY",
            "invalid turnstile secret key".into(),
            None,
        ));
    }
    if !ok {
        return Err(Error::CaptchaProbe);
    }
    Ok(())
}

pub(super) async fn aliyun(id: &str, secret: &str, scene: &str, region: &str) -> Result<(), Error> {
    let host = if region == "sgp" {
        "captcha.ap-southeast-1.aliyuncs.com"
    } else {
        "captcha.cn-shanghai.aliyuncs.com"
    };
    let body = form_urlencoded::Serializer::new(String::new())
        .append_pair("CaptchaVerifyParam", "easysub2api-credential-validation")
        .append_pair("SceneId", scene)
        .finish();
    let request = super::super::action::signed::aliyun(host, id, secret, body)
        .map_err(|_| Error::CaptchaProbe)?;
    let (ok, body) = response(&client()?, request).await?;
    if matches!(
        body["Code"].as_str().or(body["code"].as_str()),
        Some(
            "InvalidAccessKeyId.NotFound"
                | "InvalidAccessKeyId.Inactive"
                | "SignatureDoesNotMatch"
                | "Forbidden.AccessKeyDisabled"
                | "IncompleteSignature"
                | "InvalidSecurityToken.Expired"
        )
    ) {
        return Err(Error::AuthSource(
            "CAPTCHA_INVALID_CREDENTIALS",
            "invalid aliyun captcha credentials".into(),
            None,
        ));
    }
    if !ok {
        return Err(Error::CaptchaProbe);
    }
    Ok(())
}
