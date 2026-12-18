mod provider;
mod sync;
pub(crate) use provider::AppTokenCache;
pub(super) use provider::Profile;

use super::{
    Error,
    email_oauth::{
        add_cookie, add_path_cookie,
        callback::{cookie, redirect},
        return_path,
    },
    wechat_oauth::{pending, secure},
};
use crate::{Store, settings::dingtalk::Authorization};
use axum::{
    extract::{RawQuery, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};

const PATH: &str = "/api/v1/auth/oauth/dingtalk";
pub(super) async fn callback(
    State(store): State<Store>,
    headers: HeaderMap,
    RawQuery(raw): RawQuery,
) -> Result<Response, Error> {
    let cfg = store.dingtalk_authorization().await?;
    let params: Vec<_> =
        form_urlencoded::parse(raw.as_deref().unwrap_or_default().as_bytes()).collect();
    let read = |key: &str| {
        params
            .iter()
            .find(|(k, _)| k == key)
            .map_or("", |(_, v)| v.trim())
    };
    let cap = |s: &str| s[..s.floor_char_boundary(512)].to_owned();
    let mut response = if !read("error").is_empty() {
        redirect(
            &cfg.frontend,
            &[
                ("error", "provider_error"),
                ("error_message", &cap(read("error"))),
                ("error_description", &cap(read("error_description"))),
            ],
        )?
    } else if read("state").is_empty() || read("code").is_empty() {
        redirect(
            &cfg.frontend,
            &[
                ("error", "missing_params"),
                ("error_message", "missing code/state"),
            ],
        )?
    } else {
        let mut response = finish(&store, &cfg, &headers, read("state"), read("code")).await?;
        for name in [
            "dingtalk_oauth_state",
            "dingtalk_oauth_redirect",
            "dingtalk_oauth_intent",
            "dingtalk_oauth_bind_user",
        ] {
            add_path_cookie(response.headers_mut(), PATH, name, "", secure(&headers))?;
        }
        add_cookie(
            response.headers_mut(),
            "oauth_promo_code",
            "",
            secure(&headers),
        )?;
        response
    };
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    Ok(response)
}
async fn finish(
    store: &Store,
    cfg: &Authorization,
    h: &HeaderMap,
    state: &str,
    code: &str,
) -> Result<Response, Error> {
    let failure = |reason: &str, message: &str| {
        redirect(
            &cfg.frontend,
            &[("error", reason), ("error_message", message)],
        )
    };
    if cookie(h, "dingtalk_oauth_state").as_deref() != Some(state) {
        return failure("csrf", "state mismatch");
    }
    let browser = cookie(h, "oauth_pending_browser_session").unwrap_or_default();
    if browser.trim().is_empty() {
        return failure("missing_browser_session", "missing browser session cookie");
    }
    let intent = cookie(h, "dingtalk_oauth_intent").unwrap_or_default();
    let profile = match provider::fetch(cfg, &store.19, code).await {
        Ok(profile) => profile,
        Err(e) => return failure(e.code, &e.message),
    };
    let path = return_path(&cookie(h, "dingtalk_oauth_redirect").unwrap_or_default()).to_owned();
    let request = pending::Authorization {
        h,
        state,
        browser: &browser,
        intent: &intent,
        redirect: path,
    };
    let token = match pending::create_dingtalk(store, request, profile).await {
        Ok(t) => t,
        Err(Error::BindAuthRequired) => {
            return failure("invalid_state", "invalid bind user cookie");
        }
        Err(_) => return failure("session_error", "could not create pending oauth session"),
    };
    let mut res = (
        StatusCode::FOUND,
        [
            (
                header::LOCATION,
                cfg.frontend.split('#').next().unwrap_or(&cfg.frontend),
            ),
            (header::PRAGMA, "no-cache"),
        ],
    )
        .into_response();
    add_cookie(
        res.headers_mut(),
        "oauth_pending_session",
        &token,
        secure(h),
    )?;
    Ok(res)
}

#[cfg(test)]
mod tests;
