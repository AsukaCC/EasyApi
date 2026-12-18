use super::{
    Auth, Error, Identity,
    email_oauth::{
        callback::{self as email, cookie},
        first_bind,
    },
    pending_code,
    pending_signup::{Adoption, ProviderOnly},
    wechat_oauth::pending as wechat,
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
    pub(super) wechat: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) oidc: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    dingtalk: bool,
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
            wechat: session.starts_with("wx."),
            oidc: session.starts_with("oidc."),
            dingtalk: session.starts_with("dt."),
            session: Sha256::digest(session).into(),
            browser: Sha256::digest(browser).into(),
        })
    }

    pub(super) fn connect_provider(&self) -> Option<&'static str> {
        if self.wechat {
            Some("wechat")
        } else if self.oidc {
            Some("oidc")
        } else if self.dingtalk {
            Some("dingtalk")
        } else {
            None
        }
    }
    async fn target(
        &self,
        store: &Store,
        db: &mut SqliteConnection,
        only: Option<&str>,
    ) -> Result<Option<String>, Error> {
        if let Some(provider) = self.connect_provider() {
            if only.is_some_and(|p| p != provider) {
                return Err(Error::PendingProviderMismatch);
            }
            wechat::bind_target(store, db, self).await
        } else {
            email::pending::bind_target(db, self, only.is_some()).await
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum FactorAction {
    #[serde(alias = "oidc_login", alias = "dingtalk_login")]
    WechatLogin { session: String, adoption: Adoption },
    PendingBind {
        key: PendingKey,
        adoption: Adoption,
        zone: String,
    },
}

async fn bind(
    store: &Store,
    tx: &mut Transaction<'_, Sqlite>,
    key: &PendingKey,
    user: &Identity,
    adoption: &Adoption,
    zone: chrono_tz::Tz,
) -> Result<(), Error> {
    let provider = if let Some(name) = key.connect_provider() {
        wechat::bind_existing(store, tx, key, &user.id, adoption).await?;
        name.into()
    } else {
        email::pending::bind_existing(tx, key, &user.id, adoption).await?
    };
    first_bind::apply(tx, &user.id, &provider, zone).await?;
    Ok(())
}

impl FactorAction {
    pub(super) async fn finish(
        self,
        store: &Store,
        tx: &mut Transaction<'_, Sqlite>,
        user: &Identity,
    ) -> Result<bool, Error> {
        match self {
            Self::WechatLogin { session, adoption } => {
                wechat::finish_factor(store, tx, user, &session, &adoption).await?;
                Ok(false)
            }
            Self::PendingBind {
                key,
                adoption,
                zone,
            } => {
                bind(
                    store,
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
    only: Option<Extension<ProviderOnly>>,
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
    if let Err(e) = key
        .target(store, &mut *store.0.acquire().await?, only.map(|v| v.0.0))
        .await
    {
        return pending_code::failure(&headers, e);
    }
    let proof = super::verify_login_password(&auth, &address, input.password).await?;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let target = match key.target(store, &mut tx, only.map(|v| v.0.0)).await {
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
    bind(store, &mut tx, &key, &user, &input.adoption, zone).await?;
    let pair = email::insert_session(&auth, &mut tx, &user).await?;
    tx.commit().await?;
    pending_code::clear(&headers, Json(pair).into_response())
}
