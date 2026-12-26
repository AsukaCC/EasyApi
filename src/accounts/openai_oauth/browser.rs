use super::{authorized, sessions::Session};
use crate::{
    Store,
    accounts::{Error, dto::Object, oauth_response, pkce::Pkce, refresh::openai},
    auth::scoped::{AdminCredential, ScopedPermission},
    proxies,
};
use axum::{
    body::Bytes,
    extract::{State, rejection::BytesRejection},
    http::StatusCode,
    response::{Response, Result},
};
use serde::Deserialize;
use serde_json::json;
use sqlx::SqliteConnection;

const CALLBACK: &str = "http://localhost:1455/auth/callback";

#[derive(Default, Deserialize)]
struct Start {
    proxy_id: Option<String>,
    redirect_uri: Option<String>,
}

pub(in crate::accounts) async fn proxy_on(
    store: &Store,
    db: &mut SqliteConnection,
    raw: Option<&str>,
) -> crate::accounts::Result<Option<reqwest::Url>> {
    let Some(id) = raw else { return Ok(None) };
    let url = proxies::oauth_proxy_url(db, &store.1, id)
        .await?
        .ok_or(Error::ProxyFailure(
            StatusCode::BAD_REQUEST,
            "OPENAI_OAUTH_PROXY_NOT_FOUND",
            "proxy not found",
        ))?;
    Ok(Some(url))
}

pub(in crate::accounts) async fn start(
    State(store): State<Store>,
    actor: AdminCredential,
    body: std::result::Result<Bytes, BytesRejection>,
) -> Result<Response> {
    // The pinned URL generator accepts an empty body and falls back to defaults on binding errors.
    let input = serde_json::from_slice::<Start>(&proxies::body_bytes(body)?).unwrap_or_default();
    let mut tx = store.0.begin().await.map_err(Error::from)?;
    authorized(&mut tx, &actor, ScopedPermission::FullAccess).await?;
    let proxy = proxy_on(&store, &mut tx, input.proxy_id.as_deref()).await?;
    tx.commit().await.map_err(Error::from)?;
    let redirect = input
        .redirect_uri
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| CALLBACK.into());
    let pkce = Pkce::openai()?;
    let mut url = reqwest::Url::parse("https://auth.openai.com/oauth/authorize")
        .expect("static authorization URL");
    url.query_pairs_mut().extend_pairs([
        ("client_id", openai::CLIENT_ID),
        ("code_challenge", &pkce.challenge),
        ("code_challenge_method", "S256"),
        ("codex_cli_simplified_flow", "true"),
        ("id_token_add_organizations", "true"),
        ("redirect_uri", &redirect),
        ("response_type", "code"),
        ("scope", "openid profile email offline_access"),
        ("state", &pkce.state),
    ]);
    let reply = proxies::success(json!({"auth_url":url.as_str(),"session_id":pkce.session_id}));
    store.10.insert(
        pkce.session_id,
        Session {
            state: pkce.state,
            verifier: pkce.verifier,
            redirect,
            proxy,
        },
    );
    Ok(reply)
}

#[derive(Default, Deserialize)]
pub(in crate::accounts) struct Callback {
    session_id: Option<String>,
    code: Option<String>,
    state: Option<String>,
    redirect_uri: Option<String>,
    pub(in crate::accounts) proxy_id: Option<String>,
}

impl Callback {
    pub(in crate::accounts) async fn redeem(
        &self,
        store: &Store,
        actor: &AdminCredential,
        request_name: &str,
    ) -> Result<(Object, Option<reqwest::Url>)> {
        let mut tx = store.0.begin().await.map_err(Error::from)?;
        authorized(&mut tx, actor, ScopedPermission::FullAccess).await?;
        let id = self.session_id.as_deref().unwrap_or_default();
        let code = self.code.as_deref().unwrap_or_default();
        let state = self.state.as_deref().unwrap_or_default();
        let mut missing = Vec::new();
        for (field, value) in [("SessionID", id), ("Code", code), ("State", state)] {
            if value.is_empty() {
                missing.push(format!(
                    "Key: '{request_name}{field}' Error:Field validation for '{field}' failed on the 'required' tag"
                ));
            }
        }
        if !missing.is_empty() {
            return Err(Error::JsonBinding(missing.join("\n")).into());
        }
        let grant = store.10.claim(id, state)?;
        let selected = proxy_on(store, &mut tx, self.proxy_id.as_deref()).await?;
        tx.commit().await.map_err(Error::from)?;
        let proxy = selected.as_ref().or(grant.proxy.as_ref());
        let client = oauth_response::client(proxy.map(reqwest::Url::as_str))?;
        let redirect = self
            .redirect_uri
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(&grant.redirect);
        let mut info =
            openai::exchange_code(&client, code, &grant.verifier, redirect, proxy.is_some())
                .await?;
        store.10.consume(id);
        drop(grant);
        openai::enrich_info(&client, &mut info).await;
        Ok((info, selected))
    }
}

pub(in crate::accounts) async fn exchange(
    State(store): State<Store>,
    actor: AdminCredential,
    body: std::result::Result<Bytes, BytesRejection>,
) -> Result<Response> {
    let input = serde_json::from_slice::<Option<Callback>>(&proxies::body_bytes(body)?)
        .map_err(|_| Error::Bad("Invalid request"))?
        .unwrap_or_default();
    let (info, _) = input
        .redeem(&store, &actor, "OpenAIExchangeCodeRequest.")
        .await?;
    let mut tx = store.0.begin().await.map_err(Error::from)?;
    authorized(&mut tx, &actor, ScopedPermission::FullAccess).await?;
    tx.commit().await.map_err(Error::from)?;
    Ok(proxies::success(info.into()))
}
