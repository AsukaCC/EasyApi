use super::{
    Auth, Error, Identity,
    email_oauth::{
        callback::{self as email, cookie},
        first_bind,
    },
    pending_code,
    pending_signup::Adoption,
};
use crate::Store;
use axum::{
    Extension, Json,
    extract::{State, rejection::JsonRejection},
    http::HeaderMap,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{Sqlite, SqliteConnection, Transaction};

#[derive(Deserialize, Serialize)]
pub(super) struct PendingKey {
    pub session: [u8; 32],
    pub browser: [u8; 32],
}
impl PendingKey {
    pub(super) fn from_headers(headers: &HeaderMap) -> Result<Self, Error> {
        let session = cookie(headers, "oauth_pending_session")
            .filter(|s| !s.trim().is_empty())
            .ok_or(Error::PendingMissing)?;
        let browser = cookie(headers, "oauth_pending_browser_session")
            .filter(|s| !s.trim().is_empty())
            .ok_or(Error::PendingBrowser)?;
        Ok(Self {
            session: Sha256::digest(session).into(),
            browser: Sha256::digest(browser).into(),
        })
    }

    async fn target(&self, db: &mut SqliteConnection) -> Result<Option<String>, Error> {
        email::pending::bind_target(db, self).await
    }
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum FactorAction {
    PendingBind {
        key: PendingKey,
        adoption: Adoption,
        zone: String,
    },
}

async fn bind(
    tx: &mut Transaction<'_, Sqlite>,
    key: &PendingKey,
    user: &Identity,
    adoption: &Adoption,
    zone: chrono_tz::Tz,
) -> Result<(), Error> {
    let provider = email::pending::bind_existing(tx, key, &user.id, adoption).await?;
    first_bind::apply(tx, &user.id, &provider, zone).await?;
    Ok(())
}

impl FactorAction {
    pub(super) async fn finish(
        self,
        tx: &mut Transaction<'_, Sqlite>,
        user: &Identity,
    ) -> Result<bool, Error> {
        match self {
            Self::PendingBind {
                key,
                adoption,
                zone,
            } => {
                bind(
                    tx,
                    &key,
                    user,
                    &adoption,
                    zone.parse().map_err(|_| Error::Unavailable)?,
                )
                .await?;
                Ok(true)
            }
        }
    }
}

#[derive(Deserialize)]
pub(super) struct Input {
    email: String,
    password: String,
    #[serde(flatten)]
    adoption: Adoption,
}
pub(super) async fn handle(
    State(auth): State<Auth>,
    Extension(zone): Extension<chrono_tz::Tz>,
    headers: HeaderMap,
    body: Result<Json<Input>, JsonRejection>,
) -> Result<Response, Error> {
    let input = body.map_err(|_| Error::BadInput)?.0;
    let address = pending_code::address(&input.email)?;
    if input.password.is_empty() {
        return Err(Error::BadInput);
    }
    let key = match PendingKey::from_headers(&headers) {
        Ok(key) => key,
        Err(e) => return pending_code::failure(&headers, e),
    };
    let store = &auth.store;
    if let Err(e) = key.target(&mut *store.0.acquire().await?).await {
        return pending_code::failure(&headers, e);
    }
    let proof = super::verify_login_password(&auth, &address, input.password).await?;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let target = match key.target(&mut tx).await {
        Ok(t) => t,
        Err(e) => return pending_code::failure(&headers, e),
    };
    if target.is_some_and(|id| id != proof.id) {
        return Err(Error::PendingTargetMismatch);
    }
    let user:Identity=sqlx::query_as("SELECT * FROM users WHERE id=? AND email=? COLLATE NOCASE AND password_hash=? AND token_version=? AND deleted_at IS NULL")
        .bind(&proof.id).bind(&proof.email).bind(&proof.password_hash).bind(proof.token_version).fetch_optional(&mut *tx).await?.ok_or(Error::Credentials)?;
    user.eligible()?;
    if super::repo::backend_restricts(&mut tx, &user.role).await? {
        return Err(Error::BackendLogin);
    }
    if user.totp_enabled {
        let temp = super::random_hex::<32>()?;
        let context = serde_json::to_string(&FactorAction::PendingBind {
            key,
            adoption: input.adoption,
            zone: zone.name().into(),
        })
        .map_err(|_| Error::Unavailable)?;
        Store::insert_factor_challenge(&mut tx, &user, &temp, Some(&context)).await?;
        let data = super::mfa::challenge_payload(&user, &temp)?;
        tx.commit().await?;
        return Ok(super::success(data).into_response());
    }
    bind(&mut tx, &key, &user, &input.adoption, zone).await?;
    let pair = email::insert_session(&auth, &mut tx, &user).await?;
    tx.commit().await?;
    pending_code::clear(&headers, Json(pair).into_response())
}
