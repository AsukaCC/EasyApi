pub(super) mod callback;
#[cfg(feature = "legacy-postgres")]
mod legacy;
mod ownership;
pub(super) mod pending;
use super::{
    Error,
    email_oauth::{add_cookie, add_path_cookie, return_path},
    rate::ClientIp,
};
use crate::Store;
use axum::{
    Extension,
    body::Bytes,
    extract::{RawQuery, State},
    http::{HeaderMap, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use reqwest::Url;
use serde_json::json;

const PATH: &str = "/api/v1/auth/oauth/wechat";

#[derive(Clone, Copy)]
pub(super) struct BindStart;

pub(in crate::auth) fn secure(h: &HeaderMap) -> bool {
    h.get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|s| s.trim().eq_ignore_ascii_case("https"))
}
pub(crate) fn callback_url(base: &str, h: &HeaderMap, suffix: &str) -> Option<String> {
    if let Ok(url) = Url::parse(base.trim())
        && matches!(url.scheme(), "http" | "https")
        && url.has_host()
    {
        let prefix = url.path().trim_end_matches('/');
        let suffix = if prefix.ends_with("/api/v1") {
            suffix.trim_start_matches("/api/v1")
        } else {
            suffix
        };
        return Some(format!(
            "{}{prefix}{suffix}",
            url.origin().ascii_serialization()
        ));
    }
    let host = h
        .get("x-forwarded-host")
        .or_else(|| h.get(header::HOST))
        .and_then(|v| v.to_str().ok())?;
    let authority = host.parse::<axum::http::uri::Authority>().ok()?;
    let scheme = if secure(h) { "https" } else { "http" };
    Some(format!("{scheme}://{authority}{suffix}"))
}

pub(super) async fn start(
    State(store): State<Store>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    bind: Option<Extension<BindStart>>,
    method: Method,
    headers: HeaderMap,
    RawQuery(raw): RawQuery,
    body: Bytes,
) -> Result<Response, Error> {
    if bind.is_none() {
        let proof = if method == Method::POST {
            serde_json::from_slice(&body).unwrap_or_default()
        } else {
            Default::default()
        };
        store.verify_action_captcha(proof, ip).await?;
    }
    let params: Vec<_> =
        form_urlencoded::parse(raw.as_deref().unwrap_or_default().as_bytes()).collect();
    let param = |name: &str| {
        params
            .iter()
            .find(|(k, _)| k == name)
            .map_or("", |(_, v)| v.trim())
    };
    let mode = match param("mode").to_ascii_lowercase().as_str() {
        "mp" => "mp",
        "open" => "open",
        "" if headers
            .get(header::USER_AGENT)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|s| s.to_ascii_lowercase().contains("micromessenger")) =>
        {
            "mp"
        }
        "" => "open",
        _ => return Err(Error::WechatMode),
    };
    let cfg = store.wechat_web_authorization(mode, &headers).await?;
    let intent = if bind.is_some() {
        "bind_current_user"
    } else {
        match param("intent").to_ascii_lowercase().as_str() {
            "bind" | "bind_current_user" => "bind_current_user",
            "adopt" | "adopt_existing_user_by_email" => "adopt_existing_user_by_email",
            _ => "login",
        }
    };
    let state = super::random_hex::<32>()?;
    let browser = super::random_hex::<32>()?;
    let tls = secure(&headers);
    let mut cookies = HeaderMap::new();
    for (name, value) in [
        ("wechat_oauth_state", state.as_str()),
        ("wechat_oauth_redirect", return_path(param("redirect"))),
        ("wechat_oauth_mode", mode),
        ("wechat_oauth_intent", intent),
    ] {
        add_path_cookie(&mut cookies, PATH, name, value, tls)?;
    }
    for (name, value) in [
        ("oauth_promo_code", param("promo_code")),
        ("oauth_pending_browser_session", &browser),
        ("oauth_pending_session", ""),
    ] {
        add_cookie(&mut cookies, name, value, tls)?;
    }
    let target = if intent == "bind_current_user" {
        cookies.append(header::SET_COOKIE, super::binding::cookie(&headers, None)?);
        match super::binding::bind_proof(&store, &headers, "wechat", &state, &browser).await {
            Ok(v) => v,
            Err(e) => return Ok((cookies, e.into_response()).into_response()),
        }
    } else {
        String::new()
    };
    add_path_cookie(&mut cookies, PATH, "wechat_oauth_bind_user", &target, tls)?;
    let endpoint = if mode == "mp" {
        "https://open.weixin.qq.com/connect/oauth2/authorize"
    } else {
        "https://open.weixin.qq.com/connect/qrconnect"
    };
    let mut url = Url::parse(endpoint).expect("fixed WeChat endpoint");
    url.query_pairs_mut().extend_pairs([
        ("appid", cfg.app_id.as_str()),
        ("redirect_uri", cfg.redirect.as_str()),
        ("response_type", "code"),
        ("scope", cfg.scope),
        ("state", &state),
    ]);
    url.set_fragment(Some("wechat_redirect"));
    let response = if method == Method::POST {
        super::success(json!({"authorize_url":url.as_str()})).into_response()
    } else {
        (StatusCode::FOUND, [(header::LOCATION, url.as_str())]).into_response()
    };
    Ok((cookies, response).into_response())
}
