//! Fetch a bounded export into the projection requested by the admin operation.
use super::{AccountLists, Error, Result};
use crate::{
    Store,
    accounts::{check_destination, oauth_response},
};
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use zeroize::Zeroizing;

#[derive(Deserialize)]
pub(super) struct Input {
    pub base_url: String,
    pub username: String,
    pub password: String,
}

#[derive(Serialize)]
struct Login<'a> {
    username: &'a str,
    password: &'a str,
}

#[derive(Deserialize)]
struct LoginResponse {
    success: bool,
    token: Option<String>,
}

#[derive(Deserialize)]
struct ExportResponse<T> {
    success: bool,
    data: Option<T>,
}

fn endpoint(base: &Url, parts: &[&str]) -> Url {
    let mut url = base.clone();
    url.path_segments_mut()
        .expect("validated HTTP(S) base")
        .pop_if_empty()
        .extend(parts.iter().copied());
    url
}

pub(super) async fn preview(store: &Store, input: Input) -> Result<AccountLists> {
    fetch(store, &input)
        .await
        .map_err(|msg| Error::Crs("preview", msg))
}

impl AsRef<Input> for Input {
    fn as_ref(&self) -> &Input {
        self
    }
}

pub(super) async fn fetch<T: serde::de::DeserializeOwned>(
    store: &Store,
    input: &Input,
) -> std::result::Result<T, &'static str> {
    if input.username.trim().is_empty() || input.password.trim().is_empty() {
        return Err("username and password are required");
    }
    let policy = &store.8.url_allowlist;
    let base = policy.crs_base(&input.base_url).ok_or("invalid base_url")?;
    let builder = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .timeout(Duration::from_secs(20));
    let client = check_destination(builder, &base, policy.allow_private_hosts)
        .await
        .map_err(|_| "invalid destination")?
        .build()
        .map_err(|_| "HTTP client unavailable")?;
    let login = client
        .post(endpoint(&base, &["web", "auth", "login"]))
        .json(&Login {
            username: &input.username,
            password: &input.password,
        })
        .send()
        .await
        .map_err(|_| "CRS login unavailable")?;
    if !login.status().is_success() {
        return Err("CRS login rejected");
    }
    let login: LoginResponse = oauth_response::read_json(login, 1 << 20)
        .await
        .map_err(|_| "invalid login response")?;
    let token = login
        .token
        .filter(|v| login.success && !v.trim().is_empty())
        .ok_or("CRS login rejected")?;
    let token = Zeroizing::new(token);
    // CRS rejects the export when this flag is absent or false. The caller selects the projection.
    let export = client
        .get(endpoint(&base, &["admin", "sync", "export-accounts"]))
        .query(&[("include_secrets", "true")])
        .bearer_auth(token.as_str())
        .send()
        .await
        .map_err(|_| "CRS export unavailable")?;
    if !export.status().is_success() {
        return Err("CRS export rejected");
    }
    let bytes = Zeroizing::new(
        oauth_response::read_bytes(export, 5 << 20)
            .await
            .map_err(|_| "invalid export response")?,
    );
    let result: ExportResponse<T> =
        serde_json::from_slice(&bytes).map_err(|_| "invalid export response")?;
    result
        .data
        .filter(|_| result.success)
        .ok_or("CRS export rejected")
}
