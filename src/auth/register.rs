use super::{Auth, Error, rate::ClientIp};
use crate::{
    SignupCreationError, SignupEmailError, SignupInvitationError, VerificationCodeError, settings,
};
use axum::{
    Extension, Json,
    extract::{State, rejection::JsonRejection},
    http::StatusCode,
};
use serde::Deserialize;
use serde_json::Value;

#[derive(Debug, Clone, Copy)]
pub(crate) enum Failure {
    CodeRequired,
    CodeInvalid,
    TooManyAttempts,
    InvitationRequired,
    InvitationInvalid,
}

impl Failure {
    pub(super) fn parts(self) -> (StatusCode, &'static str, &'static str) {
        use StatusCode as S;
        match self {
            Self::CodeRequired => (
                S::BAD_REQUEST,
                "EMAIL_VERIFY_REQUIRED",
                "email verification is required",
            ),
            Self::CodeInvalid => (
                S::BAD_REQUEST,
                "INVALID_VERIFY_CODE",
                "invalid or expired verification code",
            ),
            Self::TooManyAttempts => (
                S::TOO_MANY_REQUESTS,
                "VERIFY_CODE_MAX_ATTEMPTS",
                "too many failed attempts, please request a new code",
            ),
            Self::InvitationRequired => (
                S::BAD_REQUEST,
                "INVITATION_CODE_REQUIRED",
                "invitation code is required",
            ),
            Self::InvitationInvalid => (
                S::BAD_REQUEST,
                "INVITATION_CODE_INVALID",
                "invalid, disabled, or expired invitation code",
            ),
        }
    }
}

impl From<SignupCreationError> for Error {
    fn from(error: SignupCreationError) -> Self {
        match error {
            SignupCreationError::Disabled => Self::RegistrationDisabled,
            SignupCreationError::VerificationRequired => Self::Registration(Failure::CodeRequired),
            SignupCreationError::Email(e) => Self::SignupEmail(e),
            SignupCreationError::Invitation(SignupInvitationError::Required) => {
                Self::Registration(Failure::InvitationRequired)
            }
            SignupCreationError::Invitation(SignupInvitationError::Invalid) => {
                Self::Registration(Failure::InvitationInvalid)
            }
            _ => Self::Unavailable,
        }
    }
}

#[derive(Deserialize)]
pub(super) struct Input {
    email: String,
    password: String,
    verify_code: Option<String>,
    promo_code: Option<String>,
    aff_code: Option<String>,
    invitation_code: Option<String>,
    #[serde(flatten)]
    proof: settings::captcha::action::Proof,
}

pub(super) async fn handle(
    State(auth): State<Auth>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    Extension(zone): Extension<chrono_tz::Tz>,
    body: Result<Json<Input>, JsonRejection>,
) -> Result<Json<Value>, Error> {
    let store = &auth.store;
    store.backend_registration_guard().await?;
    let input = body.map_err(|_| Error::BadInput)?.0;
    if input.email.len() > 254
        || input.email.contains(['\r', '\n'])
        || !email_address::EmailAddress::is_valid(&input.email)
        || input.password.chars().count() < 6
    {
        return Err(Error::BadInput);
    }
    let policy = {
        let mut tx = store.0.begin().await?;
        let visible = settings::affiliate(&mut tx).await?.affiliate_user_visible;
        let policy = settings::registration_policy(&mut tx, visible).await?;
        tx.commit().await?;
        policy
    };
    let code = input.verify_code.as_deref().unwrap_or_default();
    if !policy.email_verify_enabled || code.trim().is_empty() {
        store.verify_auth_captcha(input.proof, ip).await?;
    }
    if !policy.registration_enabled {
        return Err(Error::RegistrationDisabled);
    }
    if !crate::user_directory::bindable(&crate::user_directory::normalized(&input.email)) {
        return Err(Error::SignupEmail(SignupEmailError::Reserved));
    }
    let affiliate = input.aff_code.as_deref().unwrap_or_default();
    let invitation = input.invitation_code.as_deref().unwrap_or_default();
    if policy.invitation_code_enabled && affiliate.trim().is_empty() && invitation.trim().is_empty()
    {
        return Err(Error::Registration(Failure::InvitationRequired));
    }
    if policy.email_verify_enabled {
        if code.is_empty() {
            return Err(Error::Registration(Failure::CodeRequired));
        }
        store
            .consume_signup_code(&input.email, code)
            .await
            .map_err(|e| match e {
                VerificationCodeError::Invalid => Error::Registration(Failure::CodeInvalid),
                VerificationCodeError::Attempts => Error::Registration(Failure::TooManyAttempts),
                _ => Error::Unavailable,
            })?;
    }
    let mut tx = store.0.begin().await?;
    crate::Store::check_signup_inbox(&mut tx, &input.email)
        .await
        .map_err(Error::SignupEmail)?;
    tx.commit().await?;
    let hash = hash_password(&auth, input.password).await?;
    let (id, defaults) = store
        .persist_email_signup(
            &input.email,
            &hash,
            affiliate,
            invitation,
            policy.email_verify_enabled,
        )
        .await?;
    finish_grants(store, &id, &defaults, input.promo_code.as_deref(), zone).await;
    let user = store
        .login_identity(&input.email)
        .await?
        .filter(|u| u.id == id)
        .ok_or(Error::Unavailable)?;
    auth.issue_session(&user, false).await
}

pub(super) async fn hash_password(auth: &Auth, password: String) -> Result<String, Error> {
    let password = zeroize::Zeroizing::new(password);
    if password.len() > 72 {
        return Err(Error::PasswordHashFailed);
    }
    let slot = auth
        .bcrypt_slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| Error::Rate)?;
    tokio::task::spawn_blocking(move || {
        let _permit = slot;
        bcrypt::hash(password.as_bytes(), 10)
    })
    .await
    .map_err(|_| Error::Unavailable)?
    .map_err(|_| Error::PasswordHashFailed)
}

pub(super) async fn finish_grants(
    store: &crate::Store,
    id: &str,
    defaults: &crate::EmailSignupDefaults,
    promo: Option<&str>,
    zone: chrono_tz::Tz,
) {
    let count = defaults.subscriptions.as_array().map_or(0, Vec::len);
    if count > 0
        && crate::subscription_defaults::drain(store, id, count, zone)
            .await
            .is_err()
    {
        eprintln!("Signup subscription work deferred");
    }
    if defaults.snapshot_quotas(store, id).await.is_err() {
        eprintln!("Signup platform quota snapshot failed");
    }
    if let Some(code) = promo.filter(|c| !c.trim().is_empty())
        && super::promo::redeem(store, id, code).await.is_err()
    {
        eprintln!("Signup promo credit failed");
    }
}
