pub(super) mod signed;

use super::Public;
use crate::{Store, auth::Error};
use axum::http::StatusCode;
use serde::Deserialize;
use sqlx::SqliteConnection;
use std::{net::IpAddr, time::Duration};
use zeroize::Zeroizing;

#[cfg(test)]
mod deployment_tests;

fn required(mode: Option<&str>, flag: Option<&str>) -> anyhow::Result<bool> {
    let enabled = match flag.unwrap_or("") {
        "" | "0" | "f" | "F" | "false" | "False" | "FALSE" => false,
        "1" | "t" | "T" | "true" | "True" | "TRUE" => true,
        _ => anyhow::bail!("TURNSTILE_REQUIRED must be a boolean"),
    };
    Ok(enabled
        && mode
            .filter(|s| !s.is_empty())
            .unwrap_or("release")
            .trim()
            .eq_ignore_ascii_case("release"))
}

pub(crate) fn required_from_env() -> anyhow::Result<bool> {
    let setting = |key| -> anyhow::Result<Option<String>> {
        match std::env::var(key) {
            Ok(value) => Ok(Some(value)),
            Err(std::env::VarError::NotPresent) => Ok(None),
            Err(_) => anyhow::bail!("invalid {key} encoding"),
        }
    };
    required(
        setting("SERVER_MODE")?.as_deref(),
        setting("TURNSTILE_REQUIRED")?.as_deref(),
    )
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(crate) struct Proof {
    turnstile_token: String,
    tencent_captcha_ticket: String,
    tencent_captcha_randstr: String,
}

#[derive(Clone, Copy)]
pub(crate) enum Failure {
    TurnstileConfig,
    TurnstileVerify,
    Conflict,
    TencentConfig,
    TencentVerify,
    AliyunConfig,
    AliyunVerify,
}
impl Failure {
    pub(crate) fn response(&self) -> (StatusCode, &'static str, &'static str) {
        use StatusCode as S;
        match self {
            Self::TurnstileConfig => (
                S::SERVICE_UNAVAILABLE,
                "TURNSTILE_NOT_CONFIGURED",
                "turnstile not configured",
            ),
            Self::TurnstileVerify => (
                S::BAD_REQUEST,
                "TURNSTILE_VERIFICATION_FAILED",
                "turnstile verification failed",
            ),
            Self::Conflict => (
                S::SERVICE_UNAVAILABLE,
                "CAPTCHA_PROVIDER_CONFLICT",
                "multiple captcha providers are enabled",
            ),
            Self::TencentConfig => (
                S::SERVICE_UNAVAILABLE,
                "TENCENT_CAPTCHA_NOT_CONFIGURED",
                "tencent captcha not configured",
            ),
            Self::TencentVerify => (
                S::BAD_REQUEST,
                "TENCENT_CAPTCHA_VERIFICATION_FAILED",
                "tencent captcha verification failed",
            ),
            Self::AliyunConfig => (
                S::SERVICE_UNAVAILABLE,
                "ALIYUN_CAPTCHA_NOT_CONFIGURED",
                "aliyun captcha not configured",
            ),
            Self::AliyunVerify => (
                S::BAD_REQUEST,
                "ALIYUN_CAPTCHA_VERIFICATION_FAILED",
                "aliyun captcha verification failed",
            ),
        }
    }
}

impl Store {
    async fn captcha_credential(
        &self,
        db: &mut SqliteConnection,
        name: &str,
        missing: Failure,
    ) -> Result<Zeroizing<String>, Error> {
        let blob: Vec<u8> = sqlx::query_scalar(
            "SELECT envelope FROM captcha_private_settings WHERE name=? AND configured=1",
        )
        .bind(name)
        .fetch_optional(db)
        .await?
        .ok_or(Error::Captcha(missing))?;
        let bytes = self
            .open_captcha_value(name, &blob)
            .map_err(|_| Error::Unavailable)?;
        let value = std::str::from_utf8(&bytes)
            .map_err(|_| Error::Unavailable)?
            .trim();
        if value.is_empty() {
            return Err(Error::Captcha(missing));
        }
        Ok(Zeroizing::new(value.to_owned()))
    }

    pub(crate) async fn verify_action_captcha(
        &self,
        proof: Proof,
        peer: IpAddr,
    ) -> Result<(), Error> {
        self.check_captcha(proof, peer, false).await
    }

    pub(crate) async fn verify_auth_captcha(
        &self,
        proof: Proof,
        peer: IpAddr,
    ) -> Result<(), Error> {
        self.check_captcha(proof, peer, true).await
    }

    async fn check_captcha(
        &self,
        proof: Proof,
        peer: IpAddr,
        include_turnstile: bool,
    ) -> Result<(), Error> {
        let mut tx = self.0.begin().await?;
        let config = Public::read(&mut tx)
            .await
            .map_err(|_| Error::Unavailable)?;
        if !(config.tencent_captcha_enabled
            || config.aliyun_captcha_enabled
            || include_turnstile && config.turnstile_enabled)
        {
            if include_turnstile && self.6 {
                return Err(Error::Captcha(Failure::TurnstileConfig));
            }
            return Ok(());
        }
        if [
            config.turnstile_enabled,
            config.tencent_captcha_enabled,
            config.aliyun_captcha_enabled,
        ]
        .into_iter()
        .filter(|enabled| *enabled)
        .count()
            > 1
        {
            return Err(Error::Captcha(Failure::Conflict));
        }
        let (request, timeout, failure) = if config.turnstile_enabled {
            let secret = self
                .captcha_credential(&mut tx, "turnstile_secret_key", Failure::TurnstileConfig)
                .await?;
            if proof.turnstile_token.is_empty() {
                return Err(Error::Captcha(Failure::TurnstileVerify));
            }
            let mut form = form_urlencoded::Serializer::new(String::new());
            form.append_pair("secret", &secret)
                .append_pair("response", &proof.turnstile_token);
            if !peer.is_unspecified() {
                form.append_pair("remoteip", &peer.to_string());
            }
            let request = reqwest::Client::new()
                .post("https://challenges.cloudflare.com/turnstile/v0/siteverify")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(form.finish())
                .build()
                .map_err(|_| Error::Unavailable)?;
            (request, 10, Failure::TurnstileVerify)
        } else if config.tencent_captcha_enabled {
            let missing = Failure::TencentConfig;
            let app = config
                .tencent_captcha_app_id
                .trim()
                .parse::<u64>()
                .ok()
                .filter(|n| *n > 0)
                .ok_or(Error::Captcha(missing))?;
            let secret = self
                .captcha_credential(&mut tx, "tencent_captcha_app_secret_key", missing)
                .await?;
            let id = self
                .captcha_credential(&mut tx, "tencent_captcha_cloud_secret_id", missing)
                .await?;
            let key = self
                .captcha_credential(&mut tx, "tencent_captcha_cloud_secret_key", missing)
                .await?;
            let ticket = proof.tencent_captcha_ticket.trim();
            let randstr = proof.tencent_captcha_randstr.trim();
            if ticket.is_empty() || ticket.starts_with("trerror_") || randstr.is_empty() {
                return Err(Error::Captcha(Failure::TencentVerify));
            }
            let host = if config.tencent_captcha_region == "intl" {
                "captcha.intl.tencentcloudapi.com"
            } else {
                "captcha.tencentcloudapi.com"
            };
            let body=serde_json::json!({"CaptchaType":9,"Ticket":ticket,"UserIp":peer.to_string(),"Randstr":randstr,"CaptchaAppId":app,"AppSecretKey":secret.as_str()}).to_string();
            (
                signed::tencent(host, &id, &key, body)?,
                5,
                Failure::TencentVerify,
            )
        } else {
            let missing = Failure::AliyunConfig;
            let scene = config.aliyun_captcha_scene_id.trim();
            if scene.is_empty() {
                return Err(Error::Captcha(missing));
            }
            let id = self
                .captcha_credential(&mut tx, "aliyun_captcha_access_key_id", missing)
                .await?;
            let key = self
                .captcha_credential(&mut tx, "aliyun_captcha_access_key_secret", missing)
                .await?;
            if proof.turnstile_token.trim().is_empty() {
                return Err(Error::Captcha(Failure::AliyunVerify));
            }
            let host = if config.aliyun_captcha_region == "sgp" {
                "captcha.ap-southeast-1.aliyuncs.com"
            } else {
                "captcha.cn-shanghai.aliyuncs.com"
            };
            let body = form_urlencoded::Serializer::new(String::new())
                .append_pair("CaptchaVerifyParam", &proof.turnstile_token)
                .append_pair("SceneId", scene)
                .finish();
            (
                signed::aliyun(host, &id, &key, body)?,
                10,
                Failure::AliyunVerify,
            )
        };
        tx.commit().await?;
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(timeout))
            .build()
            .map_err(|_| Error::Unavailable)?;
        let mut response = client
            .execute(request)
            .await
            .map_err(|_| Error::Captcha(failure))?;
        if !response.status().is_success() {
            return Err(Error::Captcha(failure));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| Error::Captcha(failure))?
        {
            if bytes.len() + chunk.len() > 65536 {
                return Err(Error::Captcha(failure));
            }
            bytes.extend_from_slice(&chunk);
        }
        let data: serde_json::Value =
            serde_json::from_slice(&bytes).map_err(|_| Error::Captcha(failure))?;
        let accepted = if config.turnstile_enabled {
            data.get("success").and_then(|v| v.as_bool()) == Some(true)
        } else if config.tencent_captcha_enabled {
            data.pointer("/Response/Error").is_none()
                && data
                    .pointer("/Response/CaptchaCode")
                    .and_then(|v| v.as_i64())
                    == Some(1)
        } else {
            data.pointer("/Result/VerifyResult")
                .and_then(|v| v.as_bool())
                == Some(true)
        };
        if !accepted {
            return Err(Error::Captcha(failure));
        }
        Ok(())
    }
}
