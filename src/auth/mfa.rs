//! TOTP enrollment, identity verification, and interactive second-factor sessions.
mod repo;

use super::{Auth, Error, Identity, Subject, random_hex, success};
use axum::{
    Json, Router,
    extract::{State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
    middleware,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use totp_rs::{Algorithm, TOTP};

#[derive(Clone, Copy)]
pub(crate) enum Failure {
    Off,
    Already,
    Missing,
    Code,
    SetupExpired,
    LoginExpired,
    Attempts,
    EmailCodeRequired,
    PasswordRequired,
    EmailOff,
}
impl From<Failure> for Error {
    fn from(e: Failure) -> Self {
        Self::Mfa(e)
    }
}
impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        use Failure::*;
        let (reason, msg) = match self {
            Off => ("TOTP_NOT_ENABLED", "totp feature is not enabled"),
            Already => (
                "TOTP_ALREADY_ENABLED",
                "totp is already enabled for this account",
            ),
            Missing => ("TOTP_NOT_SETUP", "totp is not set up for this account"),
            Code => ("TOTP_INVALID_CODE", "invalid totp code"),
            SetupExpired => ("TOTP_SETUP_EXPIRED", "totp setup session expired"),
            LoginExpired => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({"code":400,"message":"Invalid or expired 2FA session"})),
                )
                    .into_response();
            }
            Attempts => (
                "TOTP_TOO_MANY_ATTEMPTS",
                "too many verification attempts, please try again later",
            ),
            EmailCodeRequired => (
                "VERIFY_CODE_REQUIRED",
                "email verification code is required",
            ),
            PasswordRequired => ("PASSWORD_REQUIRED", "password is required"),
            EmailOff => (
                "EMAIL_VERIFY_NOT_ENABLED",
                "email verification is not enabled",
            ),
        };
        let status = if matches!(self, Attempts) {
            StatusCode::TOO_MANY_REQUESTS
        } else {
            StatusCode::BAD_REQUEST
        };
        (
            status,
            Json(json!({"code":status.as_u16(),"message":msg,"reason":reason})),
        )
            .into_response()
    }
}
pub(super) fn routes(store: &super::Store) -> Router<Auth> {
    Router::new()
        .route("/setup", post(setup))
        .route("/enable", post(enable))
        .route("/disable", post(disable))
        .route("/step-up", post(step_up))
        .route_layer(middleware::from_fn_with_state(
            (store.clone(), super::rate::Limiter::default()),
            super::rate::check,
        ))
        .route("/status", get(status))
        .route("/verification-method", get(method))
        .route("/send-code", post(send_code))
}
type Reply = Result<Json<Value>, Error>;
type Input<T> = Result<Json<T>, JsonRejection>;

fn generator(seed: Vec<u8>, email: &str) -> Result<TOTP, Error> {
    // We check the adjacent time steps explicitly to persist the one actually consumed.
    TOTP::new(
        Algorithm::SHA1,
        6,
        0,
        30,
        seed,
        Some("EasySub2api".into()),
        email.into(),
    )
    .map_err(|_| Error::MfaUnavailable)
}
fn valid_code(code: &str) -> Result<(), Error> {
    if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::BadInput);
    }
    Ok(())
}
async fn status(who: Subject, State(auth): State<Auth>) -> Reply {
    let (enabled, feature, at) = auth.store.factor_status(&who.id).await?;
    let mut data = json!({"enabled":enabled,"feature_enabled":feature});
    if let Some(at) = at {
        data["enabled_at"] = at.into();
    }
    Ok(success(data))
}
async fn method(who: Subject, State(auth): State<Auth>) -> Reply {
    let (user, _, verify_email) = auth.store.factor_identity(&who).await?;
    let method = match Method::for_user(&user, verify_email) {
        Method::Email => "email",
        Method::Password => "password",
    };
    Ok(success(json!({"method":method})))
}
async fn send_code(who: Subject, State(auth): State<Auth>, headers: HeaderMap) -> Reply {
    let (user, _, verify_email) = auth.store.factor_identity(&who).await?;
    if !verify_email {
        return Err(Failure::EmailOff.into());
    }
    let chinese = headers
        .get("accept-language")
        .and_then(|v| v.to_str().ok())
        .filter(|s| !s.trim().is_empty())
        .map(super::chinese_locale);
    super::send_code::queue_verify_code(&auth, user.email, chinese).await?;
    Ok(success(json!({"success":true})))
}

#[derive(Default, Deserialize)]
struct Proof {
    #[serde(default)]
    password: String,
    #[serde(default)]
    email_code: String,
}

#[derive(Clone, Copy, PartialEq)]
enum Method {
    Email,
    Password,
}

impl Method {
    fn for_user(user: &Identity, verify_email: bool) -> Self {
        if verify_email && user.role != "admin" {
            Self::Email
        } else {
            Self::Password
        }
    }
}

async fn verify_identity(
    auth: &Auth,
    who: &Subject,
    proof: Proof,
    enroll: bool,
) -> Result<(Identity, Method), Error> {
    let (user, feature, verify_email) = auth.store.factor_identity(who).await?;
    if enroll && !feature {
        return Err(Failure::Off.into());
    }
    if enroll && user.totp_enabled {
        return Err(Failure::Already.into());
    }
    if !enroll && !user.totp_enabled {
        return Err(Failure::Missing.into());
    }
    let method = Method::for_user(&user, verify_email);
    match method {
        Method::Email => {
            if proof.email_code.is_empty() {
                return Err(Failure::EmailCodeRequired.into());
            }
            auth.store
                .consume_signup_code(&user.email, &proof.email_code)
                .await
                .map_err(|err| match err {
                    crate::VerificationCodeError::Invalid => {
                        Error::Registration(super::register::Failure::CodeInvalid)
                    }
                    crate::VerificationCodeError::Attempts => {
                        Error::Registration(super::register::Failure::TooManyAttempts)
                    }
                    _ => Error::Unavailable,
                })?;
        }
        Method::Password => {
            super::passkeys::verify_password(auth, proof.password, &user.password_hash).await?;
        }
    }
    Ok((user, method))
}
async fn setup(who: Subject, State(auth): State<Auth>, body: Input<Proof>) -> Reply {
    let proof = body.map(|body| body.0).unwrap_or_default();
    let (user, method) = verify_identity(&auth, &who, proof, true).await?;
    let mut seed = vec![0; 20];
    getrandom::fill(&mut seed).map_err(|_| Error::Unavailable)?;
    let otp = generator(seed, &user.email)?;
    let token = random_hex::<32>()?;
    auth.store
        .begin_binding(&who, &otp.secret, &token, method)
        .await?;
    Ok(success(
        json!({"secret":otp.get_secret_base32(),"qr_code_url":otp.get_url(),"setup_token":token,"countdown":300}),
    ))
}
#[derive(Deserialize)]
struct Enable {
    setup_token: String,
    totp_code: String,
}
async fn enable(who: Subject, State(auth): State<Auth>, body: Input<Enable>) -> Reply {
    let b = body.map_err(|_| Error::BadInput)?.0;
    valid_code(&b.totp_code)?;
    auth.store
        .finish_binding(&who, &b.setup_token, &b.totp_code)
        .await?;
    Ok(success(json!({"success":true})))
}
async fn disable(who: Subject, State(auth): State<Auth>, body: Input<Proof>) -> Reply {
    let (_, method) =
        verify_identity(&auth, &who, body.map_err(|_| Error::BadInput)?.0, false).await?;
    auth.store.remove_factor(&who, method).await?;
    Ok(success(json!({"success":true})))
}
pub(super) async fn challenge(auth: &Auth, user: &Identity) -> Reply {
    let token = random_hex::<32>()?;
    auth.store.begin_factor_login(user, &token).await?;
    Ok(success(challenge_payload(user, &token)?))
}

pub(super) fn challenge_payload(user: &Identity, token: &str) -> Result<serde_json::Value, Error> {
    let (local, domain) = user.email.rsplit_once('@').ok_or(Error::Unavailable)?;
    let mut chars = local.chars();
    let first = chars.next().ok_or(Error::Unavailable)?;
    let last = if chars.clone().count() > 1 {
        chars.next_back().map(|c| c.to_string()).unwrap_or_default()
    } else {
        String::new()
    };
    Ok(
        json!({"requires_2fa":true,"temp_token":token,"user_email_masked":format!("{first}***{last}@{domain}")}),
    )
}
#[derive(Deserialize)]
pub(super) struct FinishLogin {
    temp_token: String,
    totp_code: String,
}
pub(super) async fn login_2fa(
    State(auth): State<Auth>,
    headers: axum::http::HeaderMap,
    body: Input<FinishLogin>,
) -> Result<Response, Error> {
    let b = body.map_err(|_| Error::BadInput)?.0;
    valid_code(&b.totp_code)?;
    let sid = random_hex::<16>()?;
    let (user, profile, clear_pending) = auth
        .store
        .finish_factor_login(&b.temp_token, &b.totp_code, &sid)
        .await?;
    let response = auth
        .session_response(&user, sid, profile)
        .await?
        .into_response();
    if clear_pending {
        super::pending_code::clear(&headers, response)
    } else {
        Ok(response)
    }
}
#[derive(Deserialize)]
struct StepUp {
    code: String,
}
async fn step_up(who: Subject, State(auth): State<Auth>, body: Input<StepUp>) -> Reply {
    let b = body.map_err(|_| Error::BadInput)?.0;
    valid_code(&b.code)?;
    auth.store.grant_step_up(&who, &b.code).await?;
    Ok(success(json!({"verified":true,"expires_in":900})))
}
