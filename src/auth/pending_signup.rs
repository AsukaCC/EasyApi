use super::{
    Auth, Error, Identity,
    email_oauth::callback::{self as email, cookie},
    pending_code::{self, Action},
    rate::ClientIp,
    register,
    wechat_oauth::pending as wechat,
};
use crate::{Store, VerificationCodeError, settings::captcha::action::Proof};
use axum::{
    Extension, Json,
    extract::{State, rejection::JsonRejection},
    http::HeaderMap,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::Value;
use sqlx::{Acquire, Sqlite, Transaction};

#[derive(Clone, Copy)]
pub(super) struct ProviderOnly(pub &'static str);

#[derive(Deserialize)]
pub(super) struct Input {
    email: String,
    password: String,
    verify_code: Option<String>,
    invitation_code: Option<String>,
    aff_code: Option<String>,
    #[serde(flatten)]
    proof: Proof,
    #[serde(flatten)]
    adoption: Adoption,
}

#[derive(Default, Deserialize, serde::Serialize)]
pub(super) struct Adoption {
    pub adopt_display_name: Option<bool>,
    pub adopt_avatar: Option<bool>,
}

impl Adoption {
    pub(super) async fn apply(
        &self,
        db: &mut sqlx::SqliteConnection,
        id: &str,
        name: &str,
        url: &str,
    ) -> Result<(Option<String>, Option<String>), Error> {
        let name = name.trim().chars().take(100).collect::<String>();
        let name = (self.adopt_display_name == Some(true) && !name.is_empty()).then_some(name);
        let url = url.trim();
        let avatar = (self.adopt_avatar == Some(true)
            && reqwest::Url::parse(url)
                .is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.has_host())
            && !url.contains(['\r', '\n', '\\']))
        .then(|| url.to_owned());
        if let Some(name) = &name {
            sqlx::query("UPDATE users SET username=?,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?").bind(name).bind(id).execute(&mut *db).await?;
        }
        if let Some(url) = &avatar {
            sqlx::query("INSERT INTO user_avatars(user_id,storage_provider,url) VALUES(?,'remote_url',?)
                ON CONFLICT(user_id) DO UPDATE SET url=excluded.url,storage_provider='remote_url',storage_key='',byte_size=0,content_type='',sha256='',updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')")
                .bind(id).bind(url).execute(db).await?;
        }
        Ok((name, avatar))
    }
}

pub(super) async fn handle(
    State(auth): State<Auth>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    Extension(zone): Extension<chrono_tz::Tz>,
    only: Option<Extension<ProviderOnly>>,
    h: HeaderMap,
    body: Result<Json<Input>, JsonRejection>,
) -> Result<Response, Error> {
    let input = body.map_err(|_| Error::BadInput)?.0;
    let address = pending_code::address(&input.email)?;
    if input.password.chars().count() < 6 {
        return Err(Error::BadInput);
    }
    let store = &auth.store;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let provider_only = only.map(|v| v.0.0);
    let bypass = match pending_code::next_action(store, &mut tx, &h, &address, provider_only).await
    {
        Ok(Action::Choose(data)) => {
            tx.commit().await?;
            return Ok(Json(data).into_response());
        }
        Err(e) => return pending_code::failure(&h, e),
        Ok(Action::Create { member_bypass, .. }) => member_bypass,
    };
    tx.commit().await?;
    store.backend_registration_guard().await?;
    store.verify_auth_captcha(input.proof, ip).await?;
    let code = input.verify_code.as_deref().unwrap_or_default().trim();
    let mut tx = store.0.begin().await?;
    check_enabled(&mut tx, bypass).await?;
    tx.commit().await?;
    if !crate::user_directory::bindable(&address) {
        return Err(Error::SignupEmail(crate::SignupEmailError::Reserved));
    }
    if code.is_empty() {
        return Err(Error::Registration(register::Failure::CodeRequired));
    }
    let hash = register::hash_password(&auth, input.password).await?;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let (provider, bypass) =
        match pending_code::next_action(store, &mut tx, &h, &address, provider_only).await {
            Ok(Action::Choose(data)) => {
                tx.commit().await?;
                return Ok(Json(data).into_response());
            }
            Err(e) => return pending_code::failure(&h, e),
            Ok(Action::Create {
                provider,
                member_bypass,
            }) => (provider, member_bypass),
        };
    check_enabled(&mut tx, bypass).await?;
    if let Err(e) = store.consume_signup_code_on(&mut tx, &address, code).await {
        let reason = match e {
            VerificationCodeError::Invalid => register::Failure::CodeInvalid,
            VerificationCodeError::Attempts => register::Failure::TooManyAttempts,
            _ => return Err(Error::Unavailable),
        };
        tx.commit().await?;
        return Err(Error::Registration(reason));
    }
    let invitation = input.invitation_code.as_deref().unwrap_or_default().trim();
    if crate::settings::effective_registration_policy(&mut tx)
        .await?
        .invitation_code_enabled
        && invitation.is_empty()
    {
        return Err(Error::Registration(register::Failure::InvitationRequired));
    }
    let (id, defaults) = if bypass {
        Store::insert_verified_dingtalk_member(&mut tx, &address, &hash).await?
    } else {
        Store::insert_signup_user(&mut tx, &address, &hash, true, &provider).await?
    };
    Store::commit_signup_invitation(
        tx.begin().await?,
        &id,
        input.aff_code.as_deref().unwrap_or_default(),
        invitation,
    )
    .await
    .map_err(crate::SignupCreationError::Invitation)?;
    let token = cookie(&h, "oauth_pending_session").ok_or(Error::PendingMissing)?;
    let result = if matches!(provider.as_str(), "wechat" | "oidc" | "dingtalk") {
        wechat::bind_signup(store, &mut tx, &h, &token, &id, &input.adoption).await
    } else {
        email::pending::bind_signup(&mut tx, &h, &token, &id, &input.adoption, invitation).await
    };
    let promo = match result {
        Ok(s) => s,
        Err(e) => return pending_code::failure(&h, e),
    };
    let user: Identity = sqlx::query_as("SELECT * FROM users WHERE id=?")
        .bind(&id)
        .fetch_one(&mut *tx)
        .await?;
    let pair: Value = email::insert_session(&auth, &mut tx, &user).await?;
    tx.commit().await?;
    register::finish_grants(store, &id, &defaults, Some(&promo), zone).await;
    pending_code::clear(&h, Json(pair).into_response())
}

async fn check_enabled(tx: &mut Transaction<'_, Sqlite>, bypass: bool) -> Result<(), Error> {
    if super::repo::backend_restricts(tx, "user").await? {
        return Err(Error::BackendRegistration);
    }
    if !bypass
        && !crate::settings::effective_registration_policy(tx)
            .await?
            .registration_enabled
    {
        return Err(Error::RegistrationDisabled);
    }
    Ok(())
}
