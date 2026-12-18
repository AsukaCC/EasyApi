mod credential;

use super::{Auth, Error, Reply, success};
use crate::{
    Store,
    auth::{
        Identity, REFRESH_TTL, new_refresh, random_hex, refresh_digest, repo::backend_restricts,
    },
};
use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;
use webauthn_rs_core::proto::{
    AuthenticationResult, AuthenticationState, Credential, PublicKeyCredential,
};
use zeroize::Zeroizing;

#[derive(Deserialize)]
pub(in crate::auth) struct Finish {
    session_token: String,
    credential: Value,
}

impl Store {
    async fn consume_login_challenge(&self, token: &str) -> Result<AuthenticationState, Error> {
        let token = token.trim();
        if token.is_empty() || token.len() > 128 {
            return Err(Error::PasskeySession);
        }
        let digest = Sha256::digest(token.as_bytes());
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        self.passkey_login_enabled(&mut tx).await?;
        let row:Option<(Vec<u8>,bool)>=sqlx::query_as("DELETE FROM passkey_login_challenges WHERE digest=? RETURNING envelope,expires>unixepoch()").bind(digest.as_slice()).fetch_optional(&mut *tx).await?;
        tx.commit().await?;
        let (blob, _) = row.filter(|(_, live)| *live).ok_or(Error::PasskeySession)?;
        let raw = self.archive_open(&format!("login:{}", hex::encode(digest)), &blob)?;
        serde_json::from_slice(&raw).map_err(|_| Error::PasskeySession)
    }
}

impl Auth {
    async fn issue_passkey_session(
        &self,
        before: credential::Record,
        handle: &[u8],
        verified: AuthenticationResult,
    ) -> Result<Value, Error> {
        let mut tx = self.store.0.begin_with("BEGIN IMMEDIATE").await?;
        self.store.passkey_login_enabled(&mut tx).await?;
        let current = self
            .store
            .assertion_record(&mut tx, verified.cred_id().as_slice(), handle)
            .await?;
        if current.id != before.id
            || current.owner != before.owner
            || current.legacy != before.legacy
            || current.key.cred != before.key.cred
            || current.key.backup_eligible != verified.backup_eligible()
            || !verified.user_verified()
            || (!verified.backup_eligible() && verified.backup_state())
        {
            return Err(Error::PasskeyVerification);
        }
        let user: Identity = sqlx::query_as(
            "SELECT * FROM users WHERE id=? AND deleted_at IS NULL AND status='active'",
        )
        .bind(&current.owner)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Error::PasskeyVerification)?;
        if backend_restricts(&mut tx, &user.role).await? {
            return Err(Error::BackendLogin);
        }
        self.store
            .update_assertion_record(&mut tx, current, &verified)
            .await?;
        let sid = random_hex::<16>()?;
        let refresh = new_refresh()?;
        let digest = refresh_digest(&refresh)?;
        let mut data = self.pair(&user, sid.clone(), refresh)?;
        sqlx::query("DELETE FROM auth_sessions WHERE sid IN (SELECT sid FROM auth_sessions WHERE refresh_expires<=unixepoch() LIMIT 128)").execute(&mut *tx).await?;
        sqlx::query("INSERT INTO auth_sessions(sid,user_id,token_version,refresh_hash,refresh_expires,mfa_verified,binding_hash) VALUES(?,?,?,?,unixepoch()+?,?,?)")
            .bind(sid).bind(&user.id).bind(user.token_version).bind(digest.as_slice()).bind(REFRESH_TTL).bind(user.totp_enabled).bind(crate::auth::session_network::current_hash()).execute(&mut *tx).await?;
        data["user"] = user.successful_login_profile(&mut tx).await?;
        tx.commit().await?;
        Ok(data)
    }
}

pub(in crate::auth) async fn finish(
    State(auth): State<Auth>,
    body: Result<Json<Finish>, JsonRejection>,
) -> Reply {
    auth.store
        .passkey_login_enabled(&mut *auth.store.0.acquire().await?)
        .await?;
    let req = body
        .map_err(|_| Error::PasskeyInput("Invalid passkey response"))?
        .0;
    if req.session_token.is_empty() {
        return Err(Error::PasskeyInput("Invalid passkey response"));
    }
    let mut state = auth
        .store
        .consume_login_challenge(&req.session_token)
        .await?;
    let response: PublicKeyCredential =
        serde_json::from_value(req.credential).map_err(|_| Error::PasskeyVerification)?;
    let raw_id = response.get_credential_id();
    if raw_id.is_empty()
        || response.type_ != "public-key"
        || URL_SAFE_NO_PAD.decode(&response.id).ok().as_deref() != Some(raw_id)
    {
        return Err(Error::PasskeyVerification);
    }
    let handle = response
        .get_user_unique_id()
        .ok_or(Error::PasskeyVerification)?
        .to_vec();
    let mut tx = auth.store.0.begin().await?;
    let record = auth
        .store
        .assertion_record(&mut tx, raw_id, &handle)
        .await?;
    tx.commit().await?;
    let mut key = record.key.clone();
    // The upstream applies its clone-warning policy to the authenticated counter.
    // Compare with the latest persisted count inside the session write transaction.
    key.counter = 0;
    state.set_allowed_credentials(vec![key]);
    let deployment = auth.store.5.clone().ok_or(Error::PasskeyDisabled)?;
    let verified = tokio::task::spawn_blocking(move || {
        deployment.core.authenticate_credential(&response, &state)
    })
    .await
    .map_err(|_| Error::Unavailable)?
    .map_err(|_| Error::PasskeyVerification)?;
    Ok(success(
        auth.issue_passkey_session(record, &handle, verified)
            .await?,
    ))
}
