use super::{
    Error, binding,
    connect_identity::Provider,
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
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::json;
use sha2::{Digest, Sha256};

#[derive(Clone, Copy)]
pub(super) struct BindStart;

pub(super) async fn start(
    State(store): State<Store>,
    Extension(provider): Extension<Provider>,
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
    let (id, path, mut url, client, redirect, scope, pkce, validate) = match provider {
        Provider::Oidc => {
            let cfg = store.oidc_configuration().await?;
            let url = reqwest::Url::parse(cfg.text("oidc_connect_authorize_url"))
                .map_err(|_| Error::OAuthConfig("oauth authorize url invalid"))?;
            (
                "oidc",
                super::oidc::PATH,
                url,
                cfg.text("oidc_connect_client_id").to_owned(),
                cfg.text("oidc_connect_redirect_url").to_owned(),
                cfg.text("oidc_connect_scopes").to_owned(),
                cfg.flag("oidc_connect_use_pkce"),
                cfg.flag("oidc_connect_validate_id_token"),
            )
        }
        Provider::Dingtalk => {
            let Ok(cfg) = store.dingtalk_authorization().await else {
                return Ok((
                    StatusCode::FOUND,
                    [(
                        header::LOCATION,
                        "/auth/dingtalk/callback#error=dingtalk_not_enabled",
                    )],
                )
                    .into_response());
            };
            (
                "dingtalk",
                "/api/v1/auth/oauth/dingtalk",
                cfg.url,
                cfg.client_id,
                cfg.redirect,
                cfg.scopes,
                false,
                false,
            )
        }
    };
    let params: Vec<_> =
        form_urlencoded::parse(raw.as_deref().unwrap_or_default().as_bytes()).collect();
    let query = |key: &str| {
        params
            .iter()
            .find(|(name, _)| name == key)
            .map_or("", |(_, s)| s.trim())
    };
    let bind = bind.is_some()
        || matches!(
            query("intent").to_ascii_lowercase().as_str(),
            "bind" | "bind_current_user"
        );
    let state = super::random_hex::<32>()?;
    let browser = super::random_hex::<32>()?;
    let secure = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("https"));
    let mut cookies = HeaderMap::new();
    for (name, value) in [
        ("state", state.as_str()),
        ("redirect", return_path(query("redirect"))),
        ("intent", if bind { "bind_current_user" } else { "login" }),
    ] {
        add_path_cookie(
            &mut cookies,
            path,
            &format!("{id}_oauth_{name}"),
            value,
            secure,
        )?;
    }
    for (name, value) in [
        ("oauth_pending_browser_session", browser.as_str()),
        ("oauth_pending_session", ""),
        ("oauth_promo_code", query("promo_code")),
    ] {
        add_cookie(&mut cookies, name, value, secure)?;
    }
    let bind_proof = if bind {
        cookies.append(header::SET_COOKIE, binding::cookie(&headers, None)?);
        match binding::bind_proof(&store, &headers, id, &state, &browser).await {
            Ok(proof) => proof,
            Err(e) => return Ok((cookies, e.into_response()).into_response()),
        }
    } else {
        String::new()
    };
    add_path_cookie(
        &mut cookies,
        path,
        &format!("{id}_oauth_bind_user"),
        &bind_proof,
        secure,
    )?;
    let mut params: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(key, _)| {
            let key = key.as_ref();
            let replaced = matches!(
                key,
                "response_type" | "client_id" | "redirect_uri" | "scope" | "state"
            ) || match provider {
                Provider::Oidc => {
                    matches!(key, "nonce" | "code_challenge" | "code_challenge_method")
                }
                Provider::Dingtalk => key == "prompt",
            };
            !replaced
        })
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    for (name, value) in [
        ("response_type", "code"),
        ("client_id", client.as_str()),
        ("redirect_uri", redirect.as_str()),
        ("scope", scope.as_str()),
        ("state", &state),
    ] {
        params.push((name.into(), value.into()));
    }
    if matches!(provider, Provider::Dingtalk) {
        params.push(("prompt".into(), "consent".into()));
    }
    if pkce {
        let verifier = super::random_hex::<32>()?;
        add_path_cookie(&mut cookies, path, "oidc_oauth_verifier", &verifier, secure)?;
        params.push((
            "code_challenge".into(),
            URL_SAFE_NO_PAD.encode(Sha256::digest(verifier)),
        ));
        params.push(("code_challenge_method".into(), "S256".into()));
    }
    if validate {
        let nonce = super::random_hex::<32>()?;
        add_path_cookie(&mut cookies, path, "oidc_oauth_nonce", &nonce, secure)?;
        params.push(("nonce".into(), nonce));
    }
    url.query_pairs_mut().clear().extend_pairs(params);
    let response = if method == Method::POST {
        super::success(json!({"authorize_url":url.as_str()})).into_response()
    } else {
        (StatusCode::FOUND, [(header::LOCATION, url.as_str())]).into_response()
    };
    Ok((cookies, response).into_response())
}
