use super::{Auth, Error, Identity, mfa, notify_code, register, success};
use crate::{SignupEmailError, Store, VerificationCodeError, user_directory};
use axum::{
    Extension, Json,
    extract::{State, rejection::JsonRejection},
    http::HeaderMap,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::SqliteConnection;

#[derive(Deserialize)]
pub(super) struct Address {
    email: String,
}

#[derive(Deserialize)]
pub(super) struct Binding {
    email: String,
    password: String,
    verify_code: String,
}

fn address(raw: &str) -> Result<String, Error> {
    if !user_directory::valid_email(raw) {
        return Err(Error::BadInput);
    }
    let email = user_directory::normalized(raw);
    if !user_directory::bindable(&email) {
        return Err(Error::SignupEmail(SignupEmailError::Reserved));
    }
    Ok(email)
}

async fn available(db: &mut SqliteConnection, owner: &str, email: &str) -> Result<(), Error> {
    user_directory::require_email_source(db)
        .await
        .map_err(|_| Error::Unavailable)?;
    Store::check_email_blacklist(db, email)
        .await
        .map_err(Error::SignupEmail)?;
    super::signup_domain::check_suffix(db, email, false)
        .await
        .map_err(Error::SignupEmail)?;
    Store::ensure_inbox_available(db, email, Some(owner))
        .await
        .map_err(Error::SignupEmail)?;
    let conflict: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM email_login_identities WHERE subject=? AND user_id<>?)",
    )
    .bind(email)
    .bind(owner)
    .fetch_one(db)
    .await?;
    if conflict {
        return Err(Error::SignupEmail(SignupEmailError::Exists));
    }
    Ok(())
}

pub(super) async fn send(
    State(auth): State<Auth>,
    headers: HeaderMap,
    body: Result<Json<Address>, JsonRejection>,
) -> Result<Json<Value>, Error> {
    let store = &auth.store;
    let claims = store.claims(&headers)?;
    let owner = store.session_identity(&claims).await?;
    let email = address(&body.map_err(|_| Error::BadInput)?.email)?;
    let mut tx = store.0.begin().await?;
    available(&mut tx, &owner.id, &email).await?;
    tx.commit().await?;
    let chinese = match headers
        .get("accept-language")
        .and_then(|v| v.to_str().ok())
        .filter(|v| !v.trim().is_empty())
    {
        Some(v) => super::chinese_locale(v),
        None => store.user_mail_chinese(&owner.id, &email).await,
    };
    let code = store.issue_signup_code(&email).await.map_err(|e| match e {
        VerificationCodeError::Cooldown => Error::NoticeCode(notify_code::Failure::Cooldown),
        _ => Error::Unavailable,
    })?;
    crate::settings::deliver_code(store, email, chinese, code)
        .await
        .map_err(|_| Error::Unavailable)?;
    Ok(success(
        json!({"message":"Verification code sent successfully"}),
    ))
}

pub(super) async fn bind(
    State(auth): State<Auth>,
    Extension(zone): Extension<chrono_tz::Tz>,
    headers: HeaderMap,
    body: Result<Json<Binding>, JsonRejection>,
) -> Result<Json<Value>, Error> {
    let store = &auth.store;
    let claims = store.claims(&headers)?;
    let owner = store.session_identity(&claims).await?;
    let input = body.map_err(|_| Error::BadInput)?.0;
    let email = address(&input.email)?;
    if input.verify_code.is_empty() || input.password.is_empty() {
        return Err(Error::BadInput);
    }
    if input.password.trim().is_empty() {
        return Err(mfa::Failure::PasswordRequired.into());
    }
    store
        .consume_signup_code(&email, input.verify_code.trim())
        .await
        .map_err(|error| match error {
            VerificationCodeError::Invalid => Error::Registration(register::Failure::CodeInvalid),
            VerificationCodeError::Attempts => {
                Error::Registration(register::Failure::TooManyAttempts)
            }
            _ => Error::Unavailable,
        })?;
    let first = !user_directory::bindable(&user_directory::normalized(&owner.email));
    if first && input.password.len() < 6 {
        return Err(Error::PasswordTooShort);
    }
    if !first {
        super::passkeys::verify_password(&auth, input.password.clone(), &owner.password_hash)
            .await?;
    }
    let hash = register::hash_password(&auth, input.password).await?;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let current = Store::access_on(&mut tx, &claims).await?;
    if super::backend_restricts(&mut tx, &current.role).await? {
        return Err(Error::BackendSelfService);
    }
    if current.email != owner.email || current.password_hash != owner.password_hash {
        return Err(Error::AccessRevoked);
    }
    available(&mut tx, &current.id, &email).await?;
    // The identity-change trigger invalidates both access and refresh sessions.
    let now: String = sqlx::query_scalar("UPDATE users SET email=?,password_hash=?, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=? RETURNING updated_at")
        .bind(&email).bind(hash).bind(&current.id).fetch_one(&mut *tx).await?;
    user_directory::replace_email_identity(
        &mut tx,
        &current.id,
        &current.email,
        &email,
        &now,
        "auth_service_email_bind",
    )
    .await
    .map_err(|e| match e {
        user_directory::Error::IdentityConflict => Error::SignupEmail(SignupEmailError::Exists),
        _ => Error::Unavailable,
    })?;
    if first {
        super::email_oauth::first_bind::apply(&mut tx, &current.id, "email", zone).await?;
    }
    let updated: Identity = sqlx::query_as("SELECT * FROM users WHERE id=?")
        .bind(&current.id)
        .fetch_one(&mut *tx)
        .await?;
    let profile = store.owner_profile(&mut tx, &updated).await?;
    tx.commit().await?;
    Ok(success(profile))
}
