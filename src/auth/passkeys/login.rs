use super::{Auth, Error, Reply, success};
use crate::{Store, settings::captcha::action::Proof};
use axum::{
    Extension, Json,
    extract::{ConnectInfo, State, rejection::JsonRejection},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;
use std::net::{Ipv4Addr, SocketAddr};
use webauthn_rs_core::proto::UserVerificationPolicy;
use zeroize::Zeroizing;

impl Store {
    pub(super) async fn passkey_login_enabled(
        &self,
        db: &mut SqliteConnection,
    ) -> Result<(), Error> {
        if self.5.is_some()
            && sqlx::query_scalar::<_, bool>(
                "SELECT coalesce(passkey_enabled,1) FROM panel_settings WHERE singleton=1",
            )
            .fetch_one(db)
            .await?
        {
            Ok(())
        } else {
            Err(Error::PasskeyDisabled)
        }
    }

    async fn start_passkey_login(&self) -> Result<Value, Error> {
        let deployment = self.5.as_ref().ok_or(Error::PasskeyDisabled)?;
        let builder = deployment
            .core
            .new_challenge_authenticate_builder(Vec::new(), Some(UserVerificationPolicy::Required))
            .map_err(|_| Error::Unavailable)?;
        let (options, state) = deployment
            .core
            .generate_challenge_authenticate(builder)
            .map_err(|_| Error::Unavailable)?;
        let mut random = [0; 32];
        getrandom::fill(&mut random).map_err(|_| Error::Unavailable)?;
        let token = URL_SAFE_NO_PAD.encode(random);
        let digest = Sha256::digest(token.as_bytes());
        let raw = Zeroizing::new(serde_json::to_vec(&state).map_err(|_| Error::Unavailable)?);
        let envelope = self.archive_seal(&format!("login:{}", hex::encode(digest)), &raw)?;
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        self.passkey_login_enabled(&mut tx).await?;
        sqlx::query("DELETE FROM passkey_login_challenges WHERE expires<=unixepoch()")
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT INTO passkey_login_challenges(digest,envelope) VALUES(?,?)")
            .bind(digest.as_slice())
            .bind(envelope)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(json!({"session_token":token,"options":options}))
    }
}

pub(in crate::auth) async fn begin(
    State(auth): State<Auth>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    body: Result<Json<Proof>, JsonRejection>,
) -> Reply {
    auth.store
        .passkey_login_enabled(&mut *auth.store.0.acquire().await?)
        .await?;
    let ip = peer.map_or(
        Ipv4Addr::UNSPECIFIED.into(),
        |Extension(ConnectInfo(addr))| addr.ip(),
    );
    auth.store
        .verify_action_captcha(body.ok().map(|b| b.0).unwrap_or_default(), ip)
        .await?;
    Ok(success(auth.store.start_passkey_login().await?))
}
