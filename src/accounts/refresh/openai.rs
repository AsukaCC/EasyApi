//! Rotate OpenAI OAuth credentials or validate an explicitly marked personal access token.
pub(super) mod account_info;
#[cfg(test)]
mod tests;
use crate::accounts::{Error, Result, dto::Object, oauth_response, openai_claims};
use chrono::{DateTime, SecondsFormat, Utc};
use reqwest::{Client, StatusCode};
use serde::Deserialize;
use serde_json::Value;
use std::time::{Duration, SystemTime};

pub(in crate::accounts) const CLIENT_ID: &str = "app_EMoamEEZ73f0CkXaXp7hrann";
const TOKEN_URL: &str = "https://auth.openai.com/oauth/token";
const WHOAMI: &str = "https://auth.openai.com/api/accounts/v1/user-auth-credential/whoami";
const INVALID: Error = Error::ProxyFailure(
    StatusCode::BAD_GATEWAY,
    "OPENAI_OAUTH_TOKEN_REFRESH_FAILED",
    "invalid token refresh response",
);
pub(super) const OAUTH_FIELDS: [&str; 5] = [
    "refresh_token",
    "id_token",
    "expires_at",
    "expires_in",
    "client_id",
];

fn text<'a>(creds: &'a Object, key: &str) -> &'a str {
    match creds.get(key) {
        Some(Value::String(s)) => s,
        Some(Value::Number(n)) => n.as_str(),
        _ => "",
    }
}
pub(super) fn has_refresh_token(fields: &Object) -> bool {
    !text(fields, "refresh_token").is_empty()
}

pub(in crate::accounts) fn personal(fields: &Object) -> bool {
    ["auth_mode", "openai_auth_mode"]
        .iter()
        .map(|k| text(fields, k).trim())
        .any(|s| {
            s.eq_ignore_ascii_case("personalAccessToken")
                || s.eq_ignore_ascii_case("personal_access_token")
        })
}
pub(in crate::accounts) fn needs_pat_metadata(fields: &Object) -> bool {
    personal(fields) && text(fields, "chatgpt_account_id").trim().is_empty()
}
pub(in crate::accounts) fn clear_oauth(fields: &mut Object) {
    for key in OAUTH_FIELDS {
        fields.remove(key);
    }
}

#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    refresh_token: Option<String>,
    id_token: Option<String>,
    expires_in: Option<i64>,
}
impl Tokens {
    fn info(self, client_id: &str, now: i64) -> Result<Object> {
        if self.access_token.trim().is_empty() {
            return Err(INVALID);
        }
        let mut patch = Object::new();
        patch.insert("access_token".into(), self.access_token.into());
        let expiry = now
            .checked_add(self.expires_in.unwrap_or(0))
            .ok_or(INVALID)?;
        patch.insert("expires_in".into(), self.expires_in.unwrap_or(0).into());
        patch.insert("expires_at".into(), expiry.into());
        patch.insert(
            "refresh_token".into(),
            self.refresh_token.unwrap_or_default().into(),
        );
        if !client_id.trim().is_empty() {
            patch.insert("client_id".into(), client_id.trim().into());
        }
        if let Some(id_token) = self.id_token.filter(|s| !s.is_empty()) {
            #[derive(Deserialize)]
            struct LiveClaims {
                exp: Option<i64>,
                #[serde(flatten)]
                metadata: openai_claims::Claims,
            }
            if let Some(claims) = openai_claims::decode::<LiveClaims>(&id_token)
                && claims
                    .exp
                    .is_none_or(|exp| exp <= 0 || now <= exp.saturating_add(120))
            {
                for (key, value) in claims.metadata.fields() {
                    if let Some(v) = value.filter(|s| !s.is_empty()) {
                        patch.insert(key.into(), v.into());
                    }
                }
            }
            patch.insert("id_token".into(), id_token.into());
        }
        Ok(patch)
    }

    fn patch(self, client_id: &str, now: i64) -> Result<Object> {
        account_credentials(self.info(client_id, now)?)
    }
}

pub(in crate::accounts) fn account_credentials(mut patch: Object) -> Result<Object> {
    patch.remove("privacy_mode");
    patch.remove("expires_in");
    let expiry = patch
        .remove("expires_at")
        .and_then(|n| n.as_i64())
        .ok_or(INVALID)?;
    if expiry > 0 {
        let stamp = DateTime::from_timestamp(expiry, 0).ok_or(INVALID)?;
        patch.insert(
            "expires_at".into(),
            stamp.to_rfc3339_opts(SecondsFormat::Secs, true).into(),
        );
    }
    if text(&patch, "refresh_token").trim().is_empty() {
        patch.remove("refresh_token");
    }
    Ok(patch)
}

#[derive(Deserialize)]
struct Whoami {
    email: Option<String>,
    chatgpt_account_id: Option<String>,
    chatgpt_user_id: Option<String>,
    chatgpt_plan_type: Option<String>,
    chatgpt_account_is_fedramp: Option<bool>,
}
const PAT_RESPONSE: Error = Error::ProxyFailure(
    StatusCode::BAD_GATEWAY,
    "OPENAI_CODEX_PAT_RESPONSE_INVALID",
    "invalid Codex personal access token validation response",
);
impl Whoami {
    fn patch(self, token: &str) -> Result<Object> {
        let mut patch = Object::new();
        for (key, value) in [
            ("email", self.email),
            ("chatgpt_account_id", self.chatgpt_account_id),
            ("chatgpt_user_id", self.chatgpt_user_id),
            ("plan_type", self.chatgpt_plan_type),
        ] {
            let value = value
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or(PAT_RESPONSE)?;
            patch.insert(key.into(), value.into());
        }
        patch.insert(
            "chatgpt_account_is_fedramp".into(),
            self.chatgpt_account_is_fedramp.ok_or(PAT_RESPONSE)?.into(),
        );
        for (key, value) in [
            ("access_token", token),
            ("auth_mode", "personalAccessToken"),
            ("openai_auth_mode", "personal_access_token"),
            ("token_type", "Bearer"),
        ] {
            patch.insert(key.into(), value.into());
        }
        Ok(patch)
    }
}

async fn validate_personal(client: &Client, access: &str, url: &str) -> Result<Object> {
    let token = access.trim();
    if token.is_empty() {
        return Err(Error::ProxyFailure(
            StatusCode::BAD_REQUEST,
            "OPENAI_CODEX_PAT_REQUIRED",
            "access token is required",
        ));
    }
    if !token.starts_with("at-") {
        return Err(Error::ProxyFailure(
            StatusCode::BAD_REQUEST,
            "OPENAI_CODEX_PAT_INVALID_PREFIX",
            "Codex personal access token must start with at-",
        ));
    }
    let failed = Error::ProxyFailure(
        StatusCode::BAD_GATEWAY,
        "OPENAI_CODEX_PAT_VALIDATE_FAILED",
        "failed to validate Codex personal access token",
    );
    let response = client
        .get(url)
        .bearer_auth(token)
        .header("accept", "application/json")
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|_| failed.clone())?;
    if matches!(
        response.status(),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
    ) {
        return Err(Error::ProxyFailure(
            StatusCode::BAD_REQUEST,
            "OPENAI_CODEX_PAT_INVALID",
            "Codex personal access token is invalid or expired",
        ));
    }
    if !response.status().is_success() {
        return Err(failed);
    }
    oauth_response::read_json::<Whoami>(response, 64 * 1024)
        .await
        .map_err(|_| PAT_RESPONSE)?
        .patch(token)
}

pub(in crate::accounts) async fn verify_pat(client: &Client, access: &str) -> Result<Object> {
    validate_personal(client, access, WHOAMI).await
}

async fn request_tokens(
    client: &Client,
    refresh_token: &str,
    client_id: &str,
    proxied: bool,
    url: &str,
) -> Result<Tokens> {
    let form = [
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token),
        ("scope", "openid profile email"),
        (
            "client_id",
            if client_id.is_empty() {
                CLIENT_ID
            } else {
                client_id
            },
        ),
    ];
    let response = post_tokens(client, &form, proxied, url, "token refresh request failed").await?;
    if !response.status().is_success() {
        return Err(Error::ProxyFailure(
            StatusCode::BAD_GATEWAY,
            "OPENAI_OAUTH_TOKEN_REFRESH_FAILED",
            "token refresh rejected by provider",
        ));
    }
    oauth_response::bounded_json(response)
        .await
        .map_err(|_| INVALID)
}

async fn post_tokens(
    client: &Client,
    form: &[(&str, &str)],
    proxied: bool,
    url: &str,
    failed: &'static str,
) -> Result<reqwest::Response> {
    let request_error = if proxied {
        Error::ProxyFailure(
            StatusCode::BAD_GATEWAY,
            "OPENAI_OAUTH_REQUEST_FAILED",
            failed,
        )
    } else {
        Error::ProxyFailure(
            StatusCode::BAD_GATEWAY,
            "OPENAI_OAUTH_PROXY_REQUIRED",
            "OpenAI OAuth request failed: no proxy is configured and this server could not reach OpenAI directly. Select a proxy that can access OpenAI, then retry; if the authorization code has expired, regenerate the authorization URL.",
        )
    };
    client
        .post(url)
        .form(form)
        .timeout(Duration::from_secs(120))
        .send()
        .await
        .map_err(|_| request_error)
}

async fn exchange(client: &Client, fields: &Object, proxied: bool, url: &str) -> Result<Object> {
    let client_id = text(fields, "client_id").trim();
    request_tokens(
        client,
        text(fields, "refresh_token"),
        client_id,
        proxied,
        url,
    )
    .await?
    .patch(
        client_id,
        DateTime::<Utc>::from(SystemTime::now()).timestamp(),
    )
}

pub(in crate::accounts) async fn exchange_code(
    client: &Client,
    code: &str,
    verifier: &str,
    redirect: &str,
    proxied: bool,
) -> Result<Object> {
    code_at(client, code, verifier, redirect, proxied, TOKEN_URL).await
}

async fn code_at(
    client: &Client,
    code: &str,
    verifier: &str,
    redirect: &str,
    proxied: bool,
    url: &str,
) -> Result<Object> {
    let form = [
        ("grant_type", "authorization_code"),
        ("client_id", CLIENT_ID),
        ("code", code),
        ("redirect_uri", redirect),
        ("code_verifier", verifier),
    ];
    let rejected = Error::ProxyFailure(
        StatusCode::BAD_GATEWAY,
        "OPENAI_OAUTH_TOKEN_EXCHANGE_FAILED",
        "token exchange failed",
    );
    let response =
        post_tokens(client, &form, proxied, url, "token exchange request failed").await?;
    if !response.status().is_success() {
        return Err(rejected);
    }
    let tokens: Tokens = oauth_response::bounded_json(response)
        .await
        .map_err(|_| rejected.clone())?;
    tokens
        .info(
            CLIENT_ID,
            DateTime::<Utc>::from(SystemTime::now()).timestamp(),
        )
        .map_err(|_| rejected)
}

pub(in crate::accounts) async fn enrich_info(client: &Client, info: &mut Object) {
    let privacy = account_info::enrich(client, info).await;
    info.insert("privacy_mode".into(), privacy.into());
}

pub(in crate::accounts) async fn caller_exchange(
    client: &Client,
    refresh_token: &str,
    client_id: &str,
    proxied: bool,
) -> Result<Object> {
    let tokens = request_tokens(client, refresh_token, client_id, proxied, TOKEN_URL).await?;
    let mut info = tokens.info(
        client_id,
        DateTime::<Utc>::from(SystemTime::now()).timestamp(),
    )?;
    enrich_info(client, &mut info).await;
    Ok(info)
}

pub(super) async fn rotate(fields: &Object, client: &Client, proxied: bool) -> Result<Object> {
    let access = text(fields, "access_token");
    if personal(fields) {
        return verify_pat(client, access).await;
    }
    if has_refresh_token(fields) {
        return exchange(client, fields, proxied, TOKEN_URL).await;
    }
    if access.is_empty() {
        return Err(Error::ProxyFailure(
            StatusCode::BAD_REQUEST,
            "OPENAI_OAUTH_NO_REFRESH_TOKEN",
            "no refresh token available",
        ));
    }
    let mut patch = Object::new();
    for key in [
        "access_token",
        "id_token",
        "email",
        "chatgpt_account_id",
        "chatgpt_user_id",
        "organization_id",
        "plan_type",
        "subscription_expires_at",
    ] {
        let value = text(fields, key);
        if !value.is_empty() {
            patch.insert(key.into(), value.into());
        }
    }
    let client_id = text(fields, "client_id").trim();
    if !client_id.is_empty() {
        patch.insert("client_id".into(), client_id.into());
    }
    let raw = text(fields, "expires_at");
    let expiry = raw
        .parse::<DateTime<Utc>>()
        .ok()
        .map(|v| v.timestamp())
        .or_else(|| raw.parse().ok());
    if let Some(dt) = expiry
        .filter(|v| *v > 0)
        .and_then(|s| DateTime::from_timestamp(s, 0))
    {
        patch.insert(
            "expires_at".into(),
            dt.to_rfc3339_opts(SecondsFormat::Secs, true).into(),
        );
    }
    Ok(patch)
}
