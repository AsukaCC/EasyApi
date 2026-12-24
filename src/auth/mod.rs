pub(crate) mod activity;
pub(crate) mod admin_binding;
mod archive_cipher;
mod avatar;
mod binding;
mod email_oauth;
pub(crate) use email_oauth::callback::json_body as oauth_json_body;
mod connect_identity;
mod connect_profile;
mod connect_start;
pub(crate) mod dingtalk;
mod email_binding;
mod email_summary;
mod invitation;
pub(crate) mod keys;
pub(crate) mod mcp;
mod mfa;
mod notify_code;
mod oidc;
pub(crate) mod passkeys;
mod password;
mod pending_bind;
mod pending_code;
mod pending_signup;
mod profile;
mod profile_sources;
pub(crate) mod promo;
mod rate;
mod register;
mod repo;
mod reset;
pub(crate) mod scoped;
mod send_code;
pub(crate) mod session_network;
pub(crate) mod wechat_oauth;
pub(crate) use send_code::chinese_locale;
mod subject;
mod unbind;
pub(crate) use subject::{Admin, AdminProof, Subject, bind_global_admin};

use crate::Store;
use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode, header},
    middleware,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use jsonwebtoken::{
    Algorithm, Header, Validation, decode, encode, errors::ErrorKind, get_current_timestamp,
};
use repo::Identity;
pub(crate) use repo::{backend_restricts, wallet_summary};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use tokio::sync::Semaphore;

const ACCESS_TTL: u64 = 24 * 3600;
const REFRESH_TTL: i64 = 30 * 24 * 3600;

#[derive(Clone)]
struct Auth {
    store: Store,
    mail: Arc<tokio::sync::OnceCell<tokio::sync::mpsc::Sender<send_code::Job>>>,
    bcrypt_slots: Arc<Semaphore>,
    avatar_slots: Arc<Semaphore>,
}
impl axum::extract::FromRef<Auth> for Store {
    fn from_ref(state: &Auth) -> Self {
        state.store.clone()
    }
}

pub(crate) fn router(store: Store) -> Router {
    auth_router(store, false)
}

#[cfg(feature = "legacy-postgres")]
pub fn login_rehearsal_router(store: Store) -> Router {
    session_network::routes(auth_router(store.clone(), true), store)
}

fn auth_router(store: Store, login_only: bool) -> Router {
    let auth = Auth {
        store,
        mail: Default::default(),
        bcrypt_slots: Arc::new(Semaphore::new(4)),
        avatar_slots: Arc::new(Semaphore::new(2)),
    };
    let limited = Router::new()
        .route("/login", post(login))
        .route("/login/2fa", post(mfa::login_2fa));
    let limited = if login_only {
        limited
    } else {
        limited
            .route(
                "/oauth/github/start",
                get(email_oauth::start)
                    .post(email_oauth::start)
                    .layer(axum::Extension(email_oauth::Provider::Github)),
            )
            .route(
                "/oauth/google/start",
                get(email_oauth::start)
                    .post(email_oauth::start)
                    .layer(axum::Extension(email_oauth::Provider::Google)),
            )
            .route(
                "/oauth/oidc/start",
                get(connect_start::start)
                    .post(connect_start::start)
                    .layer(axum::Extension(connect_identity::Provider::Oidc)),
            )
            .route(
                "/oauth/oidc/bind/start",
                get(connect_start::start).layer((
                    axum::Extension(connect_start::BindStart),
                    axum::Extension(connect_identity::Provider::Oidc),
                )),
            )
            .route(
                "/oauth/dingtalk/start",
                get(connect_start::start)
                    .post(connect_start::start)
                    .layer(axum::Extension(connect_identity::Provider::Dingtalk)),
            )
            .route(
                "/oauth/dingtalk/bind/start",
                get(connect_start::start).layer((
                    axum::Extension(connect_start::BindStart),
                    axum::Extension(connect_identity::Provider::Dingtalk),
                )),
            )
            .route(
                "/oauth/wechat/start",
                get(wechat_oauth::start).post(wechat_oauth::start),
            )
            .route(
                "/oauth/wechat/bind/start",
                get(wechat_oauth::start).layer(axum::Extension(wechat_oauth::BindStart)),
            )
            .route(
                "/oauth/pending/send-verify-code",
                post(pending_code::handle),
            )
            .route(
                "/oauth/pending/create-account",
                post(pending_signup::handle),
            )
            .route(
                "/oauth/wechat/create-account",
                post(pending_signup::handle)
                    .layer(axum::Extension(pending_signup::ProviderOnly("wechat"))),
            )
            .route("/oauth/pending/bind-login", post(pending_bind::handle))
            .route(
                "/oauth/wechat/bind-login",
                post(pending_bind::handle)
                    .layer(axum::Extension(pending_signup::ProviderOnly("wechat"))),
            )
            .route(
                "/oauth/wechat/complete-registration",
                post(wechat_oauth::pending::complete::handle),
            )
            .route(
                "/oauth/oidc/complete-registration",
                post(wechat_oauth::pending::complete::handle),
            )
            .route(
                "/oauth/oidc/bind-login",
                post(pending_bind::handle)
                    .layer(axum::Extension(pending_signup::ProviderOnly("oidc"))),
            )
            .route(
                "/oauth/oidc/create-account",
                post(pending_signup::handle)
                    .layer(axum::Extension(pending_signup::ProviderOnly("oidc"))),
            )
            .route(
                "/oauth/dingtalk/complete-registration",
                post(wechat_oauth::pending::complete::handle),
            )
            .route(
                "/oauth/dingtalk/bind-login",
                post(pending_bind::handle)
                    .layer(axum::Extension(pending_signup::ProviderOnly("dingtalk"))),
            )
            .route(
                "/oauth/dingtalk/create-account",
                post(pending_signup::handle)
                    .layer(axum::Extension(pending_signup::ProviderOnly("dingtalk"))),
            )
            .route("/send-verify-code", post(send_code::handle))
            .route(
                "/oauth/github/complete-registration",
                post(email_oauth::callback::pending::complete::handle)
                    .layer(axum::Extension(email_oauth::Provider::Github)),
            )
            .route(
                "/oauth/google/complete-registration",
                post(email_oauth::callback::pending::complete::handle)
                    .layer(axum::Extension(email_oauth::Provider::Google)),
            )
            .route(
                "/oauth/pending/exchange",
                post(wechat_oauth::pending::exchange),
            )
            .route("/register", post(register::handle))
            .route("/forgot-password", post(send_code::forgot))
            .route("/reset-password", post(reset::handle))
            .route("/validate-promo-code", post(promo::validate))
            .route("/validate-invitation-code", post(invitation::validate))
            .route("/refresh", post(refresh))
            .route("/passkey/login/begin", post(passkeys::login::begin))
            .route(
                "/passkey/login/finish",
                post(passkeys::assertion::finish).layer(DefaultBodyLimit::max(64 * 1024)),
            )
    }
    .route_layer(middleware::from_fn_with_state(
        (auth.store.clone(), rate::Limiter::default()),
        rate::check,
    ));
    let routes = limited.route("/me", get(me));
    let router = if login_only {
        Router::new().nest("/api/v1/auth", routes)
    } else {
        Router::new()
            .nest(
                "/api/v1/auth",
                routes
                    .route(
                        "/oauth/github/callback",
                        get(email_oauth::callback::handle)
                            .layer(axum::Extension(email_oauth::Provider::Github)),
                    )
                    .route(
                        "/oauth/google/callback",
                        get(email_oauth::callback::handle)
                            .layer(axum::Extension(email_oauth::Provider::Google)),
                    )
                    .route(
                        "/oauth/wechat/callback",
                        get(wechat_oauth::callback::handle),
                    )
                    .route("/oauth/dingtalk/callback", get(dingtalk::callback))
                    .route("/oauth/oidc/callback", get(oidc::callback::handle))
                    .route("/oauth/bind-token", post(binding::prepare_cookie))
                    .route("/logout", post(logout))
                    .route("/revoke-all-sessions", post(revoke_all)),
            )
            .nest("/api/v1/user/totp", mfa::routes(&auth.store))
            .route("/api/v1/user/passkeys", get(passkeys::list))
            .route(
                "/api/v1/user/passkeys/register/begin",
                post(passkeys::registration::begin),
            )
            .route(
                "/api/v1/user/passkeys/register/finish",
                post(passkeys::registration::finish).layer(DefaultBodyLimit::max(64 * 1024)),
            )
            .route(
                "/api/v1/user/passkeys/{id}",
                axum::routing::patch(passkeys::rename).delete(passkeys::remove),
            )
            .route(
                "/api/v1/user",
                axum::routing::put(profile::update).layer(DefaultBodyLimit::max(1024 * 1024)),
            )
            .route("/api/v1/user/profile", get(profile::read))
            .route(
                "/api/v1/user/account-bindings/email/send-code",
                post(email_binding::send),
            )
            .route(
                "/api/v1/user/account-bindings/email",
                post(email_binding::bind).delete(unbind::email),
            )
            .route(
                "/api/v1/user/account-bindings/{provider}",
                axum::routing::delete(unbind::handle),
            )
            .route(
                "/api/v1/user/notify-email/send-code",
                post(notify_code::send),
            )
            .route(
                "/api/v1/user/notify-email/verify",
                post(notify_code::verify),
            )
            .route(
                "/api/v1/user/auth-identities/bind/start",
                post(binding::start),
            )
            .route(
                "/api/v1/user/notify-email",
                axum::routing::delete(profile::remove_email),
            )
            .route(
                "/api/v1/user/notify-email/toggle",
                axum::routing::put(profile::toggle_email),
            )
            .route(
                "/api/v1/user/password",
                axum::routing::put(password::change),
            )
    };
    router
        .layer(DefaultBodyLimit::max(16 * 1024))
        .layer(middleware::map_response(|mut r: Response| async move {
            r.headers_mut()
                .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
            r
        }))
        .with_state(auth)
}

#[derive(Clone)]
pub(crate) enum Error {
    NoticeCode(notify_code::Failure),
    OAuthDisabled,
    DingtalkDisabled,
    WechatDisabled,
    WechatMode,
    IdentityOwnerConflict,
    WechatChannelConflict,
    BindAuthRequired,
    OAuthConfig(&'static str),
    OAuthState,
    PendingMissing,
    PendingInvalid,
    PendingEmailConflict,
    PendingTargetMismatch,
    PendingProviderMismatch,
    PendingBrowser,
    PendingExpired,
    PendingConsumed,
    PasskeyDisabled,
    PasskeyMissing,
    PasskeyInput(&'static str),
    PasskeySession,
    PasskeyVerification,
    PasskeyExists,
    Captcha(crate::settings::captcha::action::Failure),
    RegistrationDisabled,
    ResetDisabled,
    ResetUnconfigured,
    InvalidResetToken,
    Registration(register::Failure),
    SignupEmail(signup_email::SignupEmailError),
    MailQueue,
    BadInput,
    IdentityProviderInvalid,
    IdentityRedirectInvalid,
    IdentityUnbindLastMethod,
    OidcEmailUnverified,
    AvatarInvalid,
    AvatarTooLarge,
    AvatarNotImage,
    Credentials,
    PasswordIncorrect,
    PasswordTooShort,
    EmailNotFound,
    PasswordHashFailed,
    Inactive,
    MfaUnavailable,
    Mfa(mfa::Failure),
    MissingHeader,
    BadHeader,
    EmptyToken,
    InvalidToken,
    Expired,
    Revoked,
    AccessRevoked,
    SessionBindingMismatch,
    RefreshBindingMismatch,
    InvalidRefresh,
    ExpiredRefresh,
    Rate,
    AdminRequired,
    AdminUnauthorized,
    InvalidAdminKey,
    NoGlobalAdmin,
    MachineStepUp,
    KeyPermission,
    BackendLogin,
    BackendRegistration,
    BackendRefresh,
    BackendSelfService,
    Unavailable,
}
impl From<sqlx::Error> for Error {
    fn from(_: sqlx::Error) -> Self {
        Self::Unavailable
    }
}
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let (status, reason, message) = match self {
            Self::NoticeCode(e) => e.parts(),
            Self::PendingConsumed => (
                StatusCode::UNAUTHORIZED,
                "PENDING_AUTH_SESSION_CONSUMED",
                "pending auth session has already been used",
            ),
            Self::PendingInvalid => (
                StatusCode::BAD_REQUEST,
                "PENDING_AUTH_SESSION_INVALID",
                "pending auth registration context is invalid",
            ),
            Self::PendingProviderMismatch => (
                StatusCode::BAD_REQUEST,
                "",
                "Pending oauth session provider mismatch",
            ),
            Self::PendingTargetMismatch => (
                StatusCode::CONFLICT,
                "PENDING_AUTH_TARGET_USER_MISMATCH",
                "pending oauth session must be completed by the targeted user",
            ),
            Self::PendingEmailConflict => (
                StatusCode::CONFLICT,
                "USER_EMAIL_CONFLICT",
                "normalized email matched multiple users",
            ),
            Self::PendingMissing => (
                StatusCode::NOT_FOUND,
                "PENDING_AUTH_SESSION_NOT_FOUND",
                "pending auth session not found",
            ),
            Self::PendingBrowser => (
                StatusCode::UNAUTHORIZED,
                "PENDING_AUTH_BROWSER_MISMATCH",
                "pending auth completion code does not match this browser session",
            ),
            Self::PendingExpired => (
                StatusCode::UNAUTHORIZED,
                "PENDING_AUTH_SESSION_EXPIRED",
                "pending auth session has expired",
            ),
            Self::DingtalkDisabled => (
                StatusCode::NOT_FOUND,
                "OAUTH_DISABLED",
                "dingtalk oauth login is disabled",
            ),
            Self::WechatDisabled => (
                StatusCode::NOT_FOUND,
                "OAUTH_DISABLED",
                "wechat oauth is disabled",
            ),
            Self::IdentityOwnerConflict => (
                StatusCode::CONFLICT,
                "AUTH_IDENTITY_OWNERSHIP_CONFLICT",
                "auth identity already belongs to another user",
            ),
            Self::WechatChannelConflict => (
                StatusCode::CONFLICT,
                "AUTH_IDENTITY_CHANNEL_OWNERSHIP_CONFLICT",
                "auth identity channel already belongs to another user",
            ),
            Self::WechatMode => (
                StatusCode::BAD_REQUEST,
                "INVALID_MODE",
                "wechat oauth mode must be open or mp",
            ),
            Self::BindAuthRequired => (
                StatusCode::UNAUTHORIZED,
                "UNAUTHORIZED",
                "authentication required",
            ),
            Self::OAuthDisabled => (
                StatusCode::NOT_FOUND,
                "OAUTH_DISABLED",
                "oauth login is disabled",
            ),
            Self::OAuthConfig(message) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "OAUTH_CONFIG_INVALID",
                message,
            ),
            Self::OAuthState => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "OAUTH_STATE_GEN_FAILED",
                "failed to generate oauth state",
            ),
            Self::ResetUnconfigured => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "",
                "Password reset is not configured",
            ),
            Self::ResetDisabled => (
                StatusCode::FORBIDDEN,
                "PASSWORD_RESET_DISABLED",
                "password reset is not enabled",
            ),
            Self::InvalidResetToken => (
                StatusCode::BAD_REQUEST,
                "INVALID_RESET_TOKEN",
                "invalid or expired password reset token",
            ),
            Self::Registration(failure) => failure.parts(),
            Self::RegistrationDisabled => (
                StatusCode::FORBIDDEN,
                "REGISTRATION_DISABLED",
                "registration is currently disabled",
            ),
            Self::SignupEmail(e) => return e.into_response(),
            Self::MailQueue => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "",
                "enqueue verify code: email queue is full",
            ),
            Self::Captcha(ref failure) => failure.response(),
            Self::PasskeyDisabled => (
                StatusCode::FORBIDDEN,
                "PASSKEY_DISABLED",
                "passkey authentication is not enabled",
            ),
            Self::PasskeyMissing => (
                StatusCode::NOT_FOUND,
                "PASSKEY_NOT_FOUND",
                "passkey not found",
            ),
            Self::PasskeyInput(message) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({"code":400,"message":message})),
                )
                    .into_response();
            }
            Self::PasskeySession => (
                StatusCode::BAD_REQUEST,
                "PASSKEY_SESSION_INVALID",
                "passkey session is invalid or expired",
            ),
            Self::PasskeyVerification => (
                StatusCode::UNAUTHORIZED,
                "PASSKEY_VERIFICATION_FAILED",
                "passkey verification failed",
            ),
            Self::PasskeyExists => (
                StatusCode::CONFLICT,
                "PASSKEY_ALREADY_EXISTS",
                "this passkey is already registered",
            ),
            Self::Mfa(e) => return e.into_response(),
            Self::IdentityProviderInvalid => (
                StatusCode::BAD_REQUEST,
                "IDENTITY_PROVIDER_INVALID",
                "identity provider is invalid",
            ),
            Self::OidcEmailUnverified => (
                StatusCode::BAD_REQUEST,
                "EMAIL_NOT_VERIFIED",
                "email is not verified",
            ),
            Self::IdentityUnbindLastMethod => (
                StatusCode::CONFLICT,
                "IDENTITY_UNBIND_LAST_METHOD",
                "bind another sign-in method before unbinding this provider",
            ),
            Self::IdentityRedirectInvalid => (
                StatusCode::BAD_REQUEST,
                "IDENTITY_REDIRECT_INVALID",
                "identity redirect path is invalid",
            ),
            Self::AdminUnauthorized => (
                StatusCode::UNAUTHORIZED,
                "UNAUTHORIZED",
                "Authorization required",
            ),
            Self::NoGlobalAdmin => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "INTERNAL_ERROR",
                "No admin user found",
            ),
            Self::MachineStepUp => (
                StatusCode::FORBIDDEN,
                "STEP_UP_ADMIN_API_KEY_FORBIDDEN",
                "Machine credentials cannot access this endpoint; a two-factor verified browser session is required",
            ),
            Self::InvalidAdminKey => (
                StatusCode::UNAUTHORIZED,
                "INVALID_ADMIN_KEY",
                "Invalid admin API key",
            ),
            Self::KeyPermission => (StatusCode::FORBIDDEN, "FORBIDDEN", "管理密钥未获此操作权限"),
            Self::AdminRequired => (StatusCode::FORBIDDEN, "FORBIDDEN", "Admin access required"),
            Self::BackendLogin | Self::BackendRefresh => (
                StatusCode::FORBIDDEN,
                "BACKEND_MODE_ADMIN_ONLY",
                "Backend mode is active. Only admin login is allowed.",
            ),
            Self::BackendSelfService => (
                StatusCode::FORBIDDEN,
                "",
                "Backend mode is active. User self-service is disabled.",
            ),
            Self::BackendRegistration => (
                StatusCode::FORBIDDEN,
                "",
                "Backend mode is active. Registration and self-service auth flows are disabled.",
            ),
            Self::MissingHeader => (
                StatusCode::UNAUTHORIZED,
                "UNAUTHORIZED",
                "Authorization header is required",
            ),
            Self::BadHeader => (
                StatusCode::UNAUTHORIZED,
                "INVALID_AUTH_HEADER",
                "Authorization header format must be 'Bearer {token}'",
            ),
            Self::EmptyToken => (
                StatusCode::UNAUTHORIZED,
                "EMPTY_TOKEN",
                "Token cannot be empty",
            ),
            Self::BadInput => (
                StatusCode::BAD_REQUEST,
                "INVALID_REQUEST",
                "Invalid request",
            ),
            Self::AvatarInvalid => (
                StatusCode::BAD_REQUEST,
                "AVATAR_INVALID",
                "avatar must be a valid image data URL or http(s) URL",
            ),
            Self::AvatarTooLarge => (
                StatusCode::BAD_REQUEST,
                "AVATAR_TOO_LARGE",
                "avatar image must be 100KB or smaller",
            ),
            Self::AvatarNotImage => (
                StatusCode::BAD_REQUEST,
                "AVATAR_NOT_IMAGE",
                "avatar content must be an image",
            ),
            Self::Credentials => (
                StatusCode::UNAUTHORIZED,
                "INVALID_CREDENTIALS",
                "invalid email or password",
            ),
            Self::PasswordTooShort => (
                StatusCode::BAD_REQUEST,
                "PASSWORD_TOO_SHORT",
                "password must be at least 6 characters",
            ),
            Self::PasswordIncorrect => (
                StatusCode::BAD_REQUEST,
                "PASSWORD_INCORRECT",
                "current password is incorrect",
            ),
            Self::EmailNotFound => (
                StatusCode::BAD_REQUEST,
                "EMAIL_NOT_FOUND",
                "notification email not found",
            ),
            Self::PasswordHashFailed => {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({"code":500,"message":"internal error"})),
                )
                    .into_response();
            }
            Self::Inactive => (
                StatusCode::FORBIDDEN,
                "USER_NOT_ACTIVE",
                "user is not active",
            ),
            Self::MfaUnavailable => (
                StatusCode::SERVICE_UNAVAILABLE,
                "MFA_UNAVAILABLE",
                "Second factor verification unavailable",
            ),
            Self::InvalidToken => (StatusCode::UNAUTHORIZED, "INVALID_TOKEN", "Invalid token"),
            Self::Expired => (
                StatusCode::UNAUTHORIZED,
                "TOKEN_EXPIRED",
                "Token has expired",
            ),
            Self::Revoked => (
                StatusCode::UNAUTHORIZED,
                "TOKEN_REVOKED",
                "token has been revoked",
            ),
            Self::SessionBindingMismatch => (
                StatusCode::UNAUTHORIZED,
                "SESSION_BINDING_MISMATCH",
                "Session network fingerprint changed, please login again",
            ),
            Self::RefreshBindingMismatch => (
                StatusCode::UNAUTHORIZED,
                "SESSION_BINDING_MISMATCH",
                "session network fingerprint changed, please login again",
            ),
            Self::AccessRevoked => (
                StatusCode::UNAUTHORIZED,
                "TOKEN_REVOKED",
                "Token has been revoked",
            ),
            Self::InvalidRefresh => (
                StatusCode::UNAUTHORIZED,
                "REFRESH_TOKEN_INVALID",
                "invalid refresh token",
            ),
            Self::ExpiredRefresh => (
                StatusCode::UNAUTHORIZED,
                "REFRESH_TOKEN_EXPIRED",
                "refresh token has expired",
            ),
            Self::Rate => (
                StatusCode::TOO_MANY_REQUESTS,
                "RATE_LIMITED",
                "Too many requests",
            ),
            Self::Unavailable => (
                StatusCode::SERVICE_UNAVAILABLE,
                "SERVICE_UNAVAILABLE",
                "service temporarily unavailable",
            ),
        };
        if matches!(
            self,
            Self::MissingHeader
                | Self::BadHeader
                | Self::EmptyToken
                | Self::Expired
                | Self::InvalidToken
                | Self::SessionBindingMismatch
                | Self::AccessRevoked
                | Self::AdminUnauthorized
                | Self::InvalidAdminKey
                | Self::NoGlobalAdmin
                | Self::KeyPermission
                | Self::AdminRequired
        ) {
            return (status, Json(json!({"code":reason,"message":message}))).into_response();
        }
        if matches!(
            self,
            Self::BackendRefresh
                | Self::BackendSelfService
                | Self::BackendRegistration
                | Self::PendingProviderMismatch
        ) {
            return (
                status,
                Json(json!({"code":status.as_u16(),"message":message})),
            )
                .into_response();
        }
        (
            status,
            Json(json!({"code":status.as_u16(),"message":message,"reason":reason})),
        )
            .into_response()
    }
}

impl Identity {
    fn eligible(&self) -> Result<(), Error> {
        if self.status != "active" {
            return Err(Error::Inactive);
        }
        Ok(())
    }
    async fn profile(&self, conn: &mut sqlx::SqliteConnection) -> Result<Value, Error> {
        let mut wallet = repo::wallet_summary(conn, &self.id).await?;
        wallet["has_available_channels"] =
            json!(crate::settings::available_channels::configured_for(conn, Some(&self.id)).await?);
        let fields = json!({"id":self.id,"email":self.email,"role":self.role,"status":self.status,"username":self.username,"concurrency":self.concurrency,"rpm_limit":self.rpm_limit,"created_at":self.created_at,"updated_at":self.updated_at});
        wallet
            .as_object_mut()
            .ok_or(Error::Unavailable)?
            .extend(fields.as_object().unwrap().clone());
        Ok(wallet)
    }
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct Claims {
    user_id: String,
    email: String,
    role: String,
    token_version: i64,
    sid: String,
    iat: u64,
    exp: u64,
    nbf: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bnd: Option<String>,
}
impl Auth {
    fn pair(&self, user: &Identity, sid: String, refresh: String) -> Result<Value, Error> {
        let mut data = self.access(user, sid)?;
        data["refresh_token"] = json!(refresh);
        data["expires_in"] = json!(ACCESS_TTL);
        Ok(data)
    }

    fn access(&self, user: &Identity, sid: String) -> Result<Value, Error> {
        let now = get_current_timestamp();
        let claims = Claims {
            user_id: user.id.clone(),
            email: user.email.clone(),
            role: user.role.clone(),
            token_version: user.token_version,
            sid,
            iat: now,
            exp: now + ACCESS_TTL,
            nbf: now,
            bnd: session_network::current_hash(),
        };
        let access = encode(
            &Header::new(Algorithm::HS256),
            &claims,
            &self.store.1.encode,
        )
        .map_err(|_| Error::Unavailable)?;
        Ok(json!({"access_token":access,"token_type":"Bearer"}))
    }
}
impl Store {
    pub(crate) fn bearer(headers: &HeaderMap) -> Result<&str, Error> {
        let header = headers
            .get(header::AUTHORIZATION)
            .ok_or(Error::MissingHeader)?
            .to_str()
            .map_err(|_| Error::BadHeader)?;
        if header.is_empty() {
            return Err(Error::MissingHeader);
        }
        let (kind, token) = header.split_once(' ').ok_or(Error::BadHeader)?;
        if !kind.eq_ignore_ascii_case("bearer") {
            return Err(Error::BadHeader);
        }
        let token = token.trim();
        if token.is_empty() {
            return Err(Error::EmptyToken);
        }
        if token.len() > 8192 {
            return Err(Error::InvalidToken);
        }
        Ok(token)
    }

    fn claims(&self, headers: &HeaderMap) -> Result<Claims, Error> {
        if let Some(claims) = mcp::transport::private_claims() {
            return Ok(claims);
        }
        self.decode_claims(Self::bearer(headers)?)
    }

    fn decode_claims(&self, token: &str) -> Result<Claims, Error> {
        let mut policy = Validation::new(Algorithm::HS256);
        policy.leeway = 0;
        policy.validate_nbf = true;
        policy.set_required_spec_claims(&["exp", "nbf"]);
        decode::<Claims>(token, &self.1.decode, &policy)
            .map(|v| v.claims)
            .map_err(|e| match e.kind() {
                ErrorKind::ExpiredSignature => Error::Expired,
                _ => Error::InvalidToken,
            })
    }
}

fn random_hex<const N: usize>() -> Result<String, Error> {
    let mut buf = [0u8; N];
    getrandom::fill(&mut buf).map_err(|_| Error::Unavailable)?;
    Ok(hex::encode(buf))
}
fn new_refresh() -> Result<String, Error> {
    Ok(format!("rt_{}", random_hex::<32>()?))
}
fn refresh_digest(raw: &str) -> Result<[u8; 32], Error> {
    if !raw
        .strip_prefix("rt_")
        .is_some_and(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()))
    {
        return Err(Error::InvalidRefresh);
    }
    Ok(Sha256::digest(raw.as_bytes()).into())
}
fn success(data: Value) -> Json<Value> {
    Json(json!({"code":0,"message":"success","data":data}))
}

#[derive(Deserialize)]
struct Login {
    email: String,
    password: String,
    #[serde(flatten)]
    proof: crate::settings::captcha::action::Proof,
}
async fn login(
    State(auth): State<Auth>,
    axum::Extension(rate::ClientIp(ip)): axum::Extension<rate::ClientIp>,
    payload: Result<Json<Login>, JsonRejection>,
) -> Result<Json<Value>, Error> {
    let Login {
        email,
        password,
        proof,
    } = payload.map_err(|_| Error::BadInput)?.0;
    if password.is_empty() || email.len() > 254 || !email_address::EmailAddress::is_valid(&email) {
        return Err(Error::BadInput);
    }
    auth.store.verify_auth_captcha(proof, ip).await?;
    let user = verify_login_password(&auth, &email, password).await?;
    if user.totp_enabled {
        return mfa::challenge(&auth, &user).await;
    }
    auth.issue_session(&user, true).await
}

async fn verify_login_password(
    auth: &Auth,
    email: &str,
    password: String,
) -> Result<Identity, Error> {
    if password.len() > 72 {
        return Err(Error::Credentials);
    }
    let slot = auth
        .bcrypt_slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| Error::Rate)?;
    let user = auth.store.login_identity(email).await?;
    let hash = user.as_ref().map(|u| u.password_hash.clone());
    let valid = tokio::task::spawn_blocking(move || {
        let _permit = slot;
        match hash {
            Some(hash) => bcrypt::verify(password, &hash).unwrap_or(false),
            None => {
                let _ = bcrypt::hash_with_salt(password, bcrypt::DEFAULT_COST, [0; 16]);
                false
            }
        }
    })
    .await
    .map_err(|_| Error::Unavailable)?;
    let user = user.filter(|_| valid).ok_or(Error::Credentials)?;
    user.eligible()?;
    Ok(user)
}

impl Auth {
    async fn issue_session(
        &self,
        user: &Identity,
        record_login: bool,
    ) -> Result<Json<Value>, Error> {
        let sid = random_hex::<16>()?;
        let profile = self.store.start_session(user, &sid, record_login).await?;
        self.session_response(user, sid, profile).await
    }

    async fn session_response(
        &self,
        user: &Identity,
        sid: String,
        profile: Value,
    ) -> Result<Json<Value>, Error> {
        let mut data = self.access(user, sid.clone())?;
        if let Ok(raw) = new_refresh() {
            let digest = refresh_digest(&raw)?;
            match self.store.attach_refresh(&sid, &digest).await {
                Ok(true) => {
                    data["refresh_token"] = json!(raw);
                    data["expires_in"] = json!(ACCESS_TTL);
                }
                Ok(false) => return Err(Error::AccessRevoked),
                Err(_) => eprintln!("Refresh token storage unavailable during session issuance"),
            }
        }
        data["user"] = profile;
        Ok(success(data))
    }
}

#[derive(Deserialize)]
struct Refresh {
    refresh_token: String,
}
async fn refresh(
    State(auth): State<Auth>,
    payload: Result<Json<Refresh>, JsonRejection>,
) -> Result<Json<Value>, Error> {
    let raw = payload.map_err(|_| Error::BadInput)?.0.refresh_token;
    if raw.is_empty() {
        return Err(Error::BadInput);
    }
    let old = refresh_digest(&raw)?;
    let new = new_refresh()?;
    let (sid, user) = auth.store.rotate(&old, &refresh_digest(&new)?).await?;
    Ok(success(auth.pair(&user, sid, new)?))
}

async fn me(State(auth): State<Auth>, headers: HeaderMap) -> Result<Json<Value>, Error> {
    let claims = auth.store.claims(&headers)?;
    let mut user = auth.store.session_profile(&claims).await?;
    user["run_mode"] = json!("standard");
    Ok(success(user))
}

async fn logout(
    State(auth): State<Auth>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, Error> {
    if let Ok(req) = serde_json::from_slice::<Refresh>(&body)
        && let Ok(hash) = refresh_digest(&req.refresh_token)
        && auth.store.end_session(&hash).await.is_err()
    {
        eprintln!("Logout refresh revocation failed");
    }
    if auth
        .store
        .consume_pending_on_logout(&headers)
        .await
        .is_err()
    {
        eprintln!("Logout pending registration cleanup failed");
    }
    let mut response = (
        [(header::SET_COOKIE, binding::cookie(&headers, None)?)],
        success(json!({"message":"Logged out successfully"})),
    )
        .into_response();
    let secure = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("https"));
    let secure_attr = if secure { "; Secure" } else { "" };
    for (path, names) in [
        (
            "/api/v1/auth/oauth",
            &["oauth_pending_session", "oauth_pending_browser_session"][..],
        ),
        (
            "/api/v1/auth/oauth/dingtalk",
            &[
                "dingtalk_oauth_state",
                "dingtalk_oauth_redirect",
                "dingtalk_oauth_intent",
                "dingtalk_oauth_bind_user",
            ],
        ),
        (
            "/api/v1/auth/oauth/oidc",
            &[
                "oidc_oauth_state",
                "oidc_oauth_verifier",
                "oidc_oauth_redirect",
                "oidc_oauth_nonce",
                "oidc_oauth_intent",
                "oidc_oauth_bind_user",
            ],
        ),
        (
            "/api/v1/auth/oauth/wechat",
            &[
                "wechat_oauth_state",
                "wechat_oauth_redirect",
                "wechat_oauth_intent",
                "wechat_oauth_mode",
                "wechat_oauth_bind_user",
            ],
        ),
        (
            "/api/v1/auth/oauth/wechat/payment",
            &[
                "wechat_payment_oauth_state",
                "wechat_payment_oauth_redirect",
                "wechat_payment_oauth_context",
                "wechat_payment_oauth_scope",
            ],
        ),
    ] {
        for name in names {
            let value = axum::http::HeaderValue::from_str(&format!(
                "{name}=; Path={path}; Max-Age=0; HttpOnly; SameSite=Lax{secure_attr}"
            ))
            .map_err(|_| Error::Unavailable)?;
            response.headers_mut().append(header::SET_COOKIE, value);
        }
    }
    Ok(response)
}

async fn revoke_all(State(auth): State<Auth>, headers: HeaderMap) -> Result<Json<Value>, Error> {
    auth.store
        .end_all_sessions(&auth.store.claims(&headers)?)
        .await?;
    Ok(success(
        json!({"message":"All sessions have been revoked. Please log in again."}),
    ))
}
mod signup_domain;
pub(crate) mod signup_email;
pub(crate) mod signup_verification;
