use super::{PATH, add_cookie, add_path_cookie, pending, return_path, secure};
use crate::{
    Store,
    auth::{
        Error,
        email_oauth::callback::{cookie, json_body, redirect},
    },
};
use axum::{
    extract::{RawQuery, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

#[derive(Serialize, Deserialize)]
pub(in crate::auth) struct Profile {
    pub subject: String,
    pub openid: String,
    pub unionid: String,
    pub channel: String,
    pub channel_app_id: String,
    pub channel_subject: String,
    pub mode: String,
    pub username: String,
    pub email: String,
    pub suggested_display_name: String,
    pub suggested_avatar_url: String,
}

fn field<'a>(doc: &'a Value, key: &str) -> &'a str {
    doc[key].as_str().unwrap_or_default().trim()
}

async fn fetch(
    cfg: &crate::settings::wechat_connect::WebAuthorization,
    mode: &str,
    code: &str,
) -> Result<Profile, &'static str> {
    let failure = "wechat_identity_fetch_failed";
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| failure)?;
    let token = json_body(
        client
            .get("https://api.weixin.qq.com/sns/oauth2/access_token")
            .query(&[
                ("appid", cfg.app_id.as_str()),
                ("secret", cfg.secret.as_str()),
                ("code", code),
                ("grant_type", "authorization_code"),
            ]),
    )
    .await
    .ok_or(failure)?;
    let valid =
        |doc: &Value| doc.is_object() && doc.get("errcode").is_none_or(|v| v.as_i64() == Some(0));
    if !valid(&token) || field(&token, "access_token").is_empty() {
        return Err(failure);
    }
    let info = json_body(
        client
            .get("https://api.weixin.qq.com/sns/userinfo")
            .query(&[
                ("access_token", field(&token, "access_token")),
                ("openid", field(&token, "openid")),
                ("lang", "zh_CN"),
            ]),
    )
    .await
    .ok_or(failure)?;
    if !valid(&info) {
        return Err(failure);
    }
    let identifier = |k| match field(&info, k) {
        "" => field(&token, k),
        v => v,
    };
    let unionid = identifier("unionid");
    let openid = identifier("openid");
    let subject = if !unionid.is_empty() {
        unionid
    } else if cfg.union_required || openid.is_empty() {
        return Err("wechat_missing_unionid");
    } else {
        openid
    };
    let nickname = field(&info, "nickname");
    Ok(Profile {
        subject: subject.into(),
        unionid: unionid.into(),
        openid: openid.into(),
        mode: mode.into(),
        channel: mode.into(),
        channel_subject: openid.into(),
        channel_app_id: cfg.app_id.clone(),
        email: format!("wechat-{subject}@wechat-connect.invalid"),
        username: if nickname.is_empty() {
            format!("wechat_{}", &subject[..subject.floor_char_boundary(512)])
        } else {
            nickname.into()
        },
        suggested_display_name: nickname.into(),
        suggested_avatar_url: field(&info, "headimgurl").into(),
    })
}

fn failure(front: &str, code: &str, message: &str, desc: &str) -> Result<Response, Error> {
    let cap = |s: &str| s[..s.floor_char_boundary(512)].to_owned();
    redirect(
        front,
        &[
            ("error", code),
            ("error_message", &cap(message)),
            ("error_description", &cap(desc)),
        ],
    )
}

pub(in crate::auth) async fn handle(
    State(store): State<Store>,
    headers: HeaderMap,
    RawQuery(raw): RawQuery,
) -> Result<Response, Error> {
    let params: Vec<_> =
        form_urlencoded::parse(raw.as_deref().unwrap_or_default().as_bytes()).collect();
    let param = |name: &str| {
        params
            .iter()
            .find(|(k, _)| k == name)
            .map_or("", |(_, v)| v.trim())
    };
    let front = store.wechat_frontend_callback().await;
    let state = param("state");
    let code = param("code");
    let mut res = if !param("error").is_empty() {
        failure(
            &front,
            "provider_error",
            param("error"),
            param("error_description"),
        )?
    } else if state.is_empty() || code.is_empty() {
        failure(&front, "missing_params", "missing code/state", "")?
    } else {
        let mut result = complete(&store, &headers, &front, state, code).await?;
        for name in [
            "wechat_oauth_state",
            "wechat_oauth_redirect",
            "wechat_oauth_intent",
            "wechat_oauth_mode",
            "wechat_oauth_bind_user",
        ] {
            add_path_cookie(result.headers_mut(), PATH, name, "", secure(&headers))?;
        }
        add_cookie(
            result.headers_mut(),
            "oauth_promo_code",
            "",
            secure(&headers),
        )?;
        result
    };
    res.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    Ok(res)
}

async fn complete(
    store: &Store,
    h: &HeaderMap,
    front: &str,
    state: &str,
    code: &str,
) -> Result<Response, Error> {
    if cookie(h, "wechat_oauth_state").as_deref() != Some(state) {
        return failure(front, "invalid_state", "invalid oauth state", "");
    }
    let browser = cookie(h, "oauth_pending_browser_session").unwrap_or_default();
    if browser.trim().is_empty() {
        return failure(
            front,
            "missing_browser_session",
            "missing oauth browser session",
            "",
        );
    }
    let mode = cookie(h, "wechat_oauth_mode").unwrap_or_default();
    if mode.is_empty() {
        return failure(front, "invalid_state", "missing oauth mode", "");
    }
    if !matches!(mode.as_str(), "open" | "mp") {
        return failure(
            front,
            "provider_error",
            "INVALID_MODE",
            "wechat oauth mode must be open or mp",
        );
    }
    let cfg = match store.wechat_web_authorization(&mode, h).await {
        Ok(cfg) => cfg,
        Err(Error::WechatDisabled) => {
            return failure(
                front,
                "provider_error",
                "OAUTH_DISABLED",
                "wechat oauth is disabled",
            );
        }
        Err(Error::OAuthConfig(detail)) => {
            return failure(front, "provider_error", "OAUTH_CONFIG_INVALID", detail);
        }
        Err(_) => {
            return failure(
                front,
                "provider_error",
                "CONFIG_NOT_READY",
                "wechat oauth settings service not ready",
            );
        }
    };
    let profile = match fetch(&cfg, &mode, code).await {
        Ok(p) => p,
        Err(reason) => return failure(front, "provider_error", reason, ""),
    };
    let intent = cookie(h, "wechat_oauth_intent").unwrap_or_default();
    let target = return_path(&cookie(h, "wechat_oauth_redirect").unwrap_or_default()).to_owned();
    let token = match pending::create(store, h, state, &browser, &intent, target, profile).await {
        Ok(token) => token,
        Err(Error::BindAuthRequired) => {
            return failure(
                front,
                "auth_required",
                "AUTH_REQUIRED",
                "current user is required to bind wechat account",
            );
        }
        Err(e @ (Error::IdentityOwnerConflict | Error::WechatChannelConflict)) => {
            let (reason, message) = if matches!(e, Error::IdentityOwnerConflict) {
                (
                    "AUTH_IDENTITY_OWNERSHIP_CONFLICT",
                    "auth identity already belongs to another user",
                )
            } else {
                (
                    "AUTH_IDENTITY_CHANNEL_OWNERSHIP_CONFLICT",
                    "auth identity channel already belongs to another user",
                )
            };
            return failure(
                front,
                if intent == "bind_current_user" {
                    "ownership_conflict"
                } else {
                    "session_error"
                },
                reason,
                message,
            );
        }
        Err(Error::Inactive) => {
            return failure(
                front,
                "session_error",
                "USER_NOT_ACTIVE",
                "user is not active",
            );
        }
        Err(_) => return failure(front, "session_error", "failed to continue oauth login", ""),
    };
    let mut response = (
        StatusCode::FOUND,
        [
            (header::LOCATION, front.split('#').next().unwrap_or(front)),
            (header::PRAGMA, "no-cache"),
        ],
    )
        .into_response();
    add_cookie(
        response.headers_mut(),
        "oauth_pending_session",
        &token,
        secure(h),
    )?;
    Ok(response)
}
