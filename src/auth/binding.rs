use super::{Auth, Error, Store, success};
use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Deserialize;
use serde_json::{Value, json};

pub(super) fn cookie(headers: &HeaderMap, token: Option<&str>) -> Result<HeaderValue, Error> {
    let secure = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|s| s.trim().eq_ignore_ascii_case("https"));
    let age = if token.is_some() { 600 } else { 0 };
    let value = format!(
        "oauth_bind_access_token={}; Path=/api/v1/auth/oauth; Max-Age={age}; HttpOnly; SameSite=Lax{}",
        token.unwrap_or_default(),
        if secure { "; Secure" } else { "" }
    );
    let mut header = HeaderValue::from_str(&value).map_err(|_| Error::InvalidToken)?;
    header.set_sensitive(true);
    Ok(header)
}

pub(super) async fn prepare_cookie(
    State(auth): State<Auth>,
    headers: HeaderMap,
) -> Result<Response, Error> {
    let token = Store::bearer(&headers)?;
    auth.store
        .session_identity(&auth.store.decode_claims(token)?)
        .await?;
    Ok((
        StatusCode::NO_CONTENT,
        [(header::SET_COOKIE, cookie(&headers, Some(token))?)],
    )
        .into_response())
}

#[derive(Deserialize)]
pub(super) struct Start {
    provider: String,
    redirect_to: Option<String>,
}

pub(super) async fn start(
    State(auth): State<Auth>,
    headers: HeaderMap,
    body: Result<Json<Start>, JsonRejection>,
) -> Result<Json<Value>, Error> {
    auth.store
        .session_identity(&auth.store.claims(&headers)?)
        .await?;
    let input = body.map_err(|_| Error::BadInput)?.0;
    if input.provider.is_empty() {
        return Err(Error::BadInput);
    }
    let provider = input.provider.trim().to_ascii_lowercase();
    if !matches!(provider.as_str(), "oidc" | "wechat" | "dingtalk") {
        return Err(Error::IdentityProviderInvalid);
    }
    let redirect = input
        .redirect_to
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("/settings/profile");
    if !redirect.starts_with('/') || redirect.starts_with("//") || redirect.len() > 2048 {
        return Err(Error::IdentityRedirectInvalid);
    }
    // Go's url.QueryEscape keeps '~' literal and escapes '*'.
    let query = form_urlencoded::Serializer::new(String::new())
        .append_pair("intent", "bind_current_user")
        .append_pair("redirect", redirect)
        .finish()
        .replace("%7E", "~")
        .replace('*', "%2A");
    Ok(success(
        json!({"provider":provider,"authorize_url":format!("/api/v1/auth/oauth/{provider}/bind/start?{query}"),"method":"GET","use_browser_redirect":true}),
    ))
}

pub(super) async fn bind_proof(
    store: &Store,
    headers: &HeaderMap,
    provider: &str,
    state: &str,
    browser: &str,
) -> Result<String, Error> {
    let raw = headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|p| p.trim().split_once('='))
        .find(|(k, _)| *k == "oauth_bind_access_token")
        .map(|(_, v)| v)
        .ok_or(Error::BindAuthRequired)?;
    let claims = store
        .decode_claims(raw)
        .map_err(|_| Error::BindAuthRequired)?;
    store
        .session_identity(&claims)
        .await
        .map_err(|_| Error::BindAuthRequired)?;
    let expiry = (jsonwebtoken::get_current_timestamp() + 600).min(claims.exp);
    let data = serde_json::to_vec(&json!({
        "user_id": claims.user_id,
        "sid": claims.sid,
        "token_version": claims.token_version,
        "expires_at": expiry,
    }))
    .map_err(|_| Error::Unavailable)?;
    let blob = store.archive_seal(&format!("{provider}/oauth/bind/{state}/{browser}"), &data)?;
    Ok(URL_SAFE_NO_PAD.encode(blob))
}
