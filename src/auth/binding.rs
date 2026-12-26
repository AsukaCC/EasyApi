//! Authenticated links use a one-time browser challenge, never a bearer token in the URL.
use super::{
    Auth, Error, Identity, Store,
    email_oauth::{Provider, add_cookie},
    success,
};
use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
    http::HeaderMap,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;

#[derive(Deserialize)]
pub(super) struct Start {
    provider: String,
    redirect_to: Option<String>,
}

pub(super) const BROWSER: &str = "google_link_browser";
pub(super) const PREFIX: &str = "link.";

pub(super) async fn start(
    State(auth): State<Auth>,
    headers: HeaderMap,
    body: Result<Json<Start>, JsonRejection>,
) -> Result<Response, Error> {
    let claims = auth.store.claims(&headers)?;
    let input = body.map_err(|_| Error::BadInput)?.0;
    if input.provider != "google" {
        return Err(Error::IdentityProviderInvalid);
    }
    if input
        .redirect_to
        .as_deref()
        .is_some_and(|s| s != "/profile")
    {
        return Err(Error::IdentityRedirectInvalid);
    }
    let state = format!("{PREFIX}{}", super::random_hex::<32>()?);
    let mut url = Provider::Google.authorize_url(&auth.store, &state).await?;
    url.query_pairs_mut()
        .append_pair("prompt", "select_account");
    let verifier = super::email_oauth::add_google_pkce(&mut url)?;

    auth.store
        .begin_google_link(&claims, &state, &verifier)
        .await?;
    let mut reply = success(json!({"authorize_url":url.as_str()})).into_response();
    let secure = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|s| s.trim().eq_ignore_ascii_case("https"));
    add_cookie(reply.headers_mut(), BROWSER, &verifier, secure)?;
    Ok(reply)
}

impl Store {
    pub(super) async fn begin_google_link(
        &self,
        claims: &super::Claims,
        state: &str,
        verifier: &str,
    ) -> Result<(), Error> {
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let user = Self::access_on(&mut tx, claims).await?;
        if super::backend_restricts(&mut tx, &user.role).await? {
            return Err(Error::BackendSelfService);
        }
        if google_account(&mut tx, &user.id).await?.is_some() {
            return Err(Error::IdentityOwnerConflict);
        }
        sqlx::query("DELETE FROM google_link_requests WHERE expires_at<=unixepoch()")
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT INTO google_link_requests(state_hash,browser_hash,user_id,sid,token_version,expires_at)
            VALUES(?,?,?,?,?,min(?,unixepoch()+600)) ON CONFLICT(sid) DO UPDATE SET
            state_hash=excluded.state_hash,browser_hash=excluded.browser_hash,expires_at=excluded.expires_at,
            user_id=excluded.user_id,token_version=excluded.token_version")
            .bind(Sha256::digest(state).to_vec()).bind(Sha256::digest(verifier).to_vec())
            .bind(&user.id).bind(&claims.sid).bind(user.token_version).bind(claims.exp as i64)
            .execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
}

pub(super) async fn google_account(
    db: &mut SqliteConnection,
    id: &str,
) -> Result<Option<String>, Error> {
    Ok(sqlx::query_scalar("SELECT coalesce(json_extract(metadata,'$.email'),'') FROM email_oauth_identities
        WHERE user_id=? AND provider_type='google' AND provider_key='google' ORDER BY identity_id LIMIT 1")
        .bind(id).fetch_optional(db).await?)
}

pub(super) fn can_remove(user: &Identity) -> bool {
    crate::user_directory::bindable(&crate::user_directory::normalized(&user.email))
        && user.password_hash.parse::<bcrypt::HashParts>().is_ok()
}

pub(super) async fn add_google_summary(
    db: &mut SqliteConnection,
    user: &Identity,
    profile: &mut Value,
) -> Result<(), Error> {
    let linked = google_account(db, &user.id).await?;
    let available = crate::settings::google_available(db).await?;
    if linked.is_none() && !available {
        return Ok(());
    }
    let summary = json!({
        "provider":"google", "bound":linked.is_some(), "display_name":linked,
        "can_bind":linked.is_none() && available,
        "can_unbind":linked.is_some() && can_remove(user)
    });
    profile["google_bound"] = linked.is_some().into();
    for key in ["identities", "auth_bindings", "identity_bindings"] {
        profile[key]["google"] = summary.clone();
    }
    Ok(())
}
