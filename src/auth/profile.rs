use super::{Auth, Error, success};
use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
    http::HeaderMap,
};
use serde::Deserialize;
use serde_json::{Number, Value};

pub(super) async fn read(
    State(auth): State<Auth>,
    headers: HeaderMap,
) -> Result<Json<Value>, Error> {
    Ok(success(
        auth.store
            .session_profile(&auth.store.claims(&headers)?)
            .await?,
    ))
}

#[derive(Deserialize)]
pub(super) struct Email {
    email: String,
}

#[derive(Deserialize)]
pub(super) struct ToggleEmail {
    email: String,
    disabled: Option<bool>,
}

pub(super) async fn remove_email(
    State(auth): State<Auth>,
    headers: HeaderMap,
    body: Result<Json<Email>, JsonRejection>,
) -> Result<Json<Value>, Error> {
    let claims = auth.store.claims(&headers)?;
    auth.store.session_identity(&claims).await?;
    let email = body.map_err(|_| Error::BadInput)?.0.email;
    Ok(success(
        auth.store.edit_notice_email(&claims, &email, None).await?,
    ))
}

pub(super) async fn toggle_email(
    State(auth): State<Auth>,
    headers: HeaderMap,
    body: Result<Json<ToggleEmail>, JsonRejection>,
) -> Result<Json<Value>, Error> {
    let claims = auth.store.claims(&headers)?;
    auth.store.session_identity(&claims).await?;
    let input = body.map_err(|_| Error::BadInput)?.0;
    Ok(success(
        auth.store
            .edit_notice_email(
                &claims,
                &input.email,
                Some(input.disabled.unwrap_or_default()),
            )
            .await?,
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ProfileChanges {
    pub username: Option<String>,
    pub balance_notify_enabled: Option<bool>,
    balance_notify_threshold: Option<Number>,
}

pub(super) async fn update(
    State(auth): State<Auth>,
    headers: HeaderMap,
    body: Result<Json<ProfileChanges>, JsonRejection>,
) -> Result<Json<Value>, Error> {
    let claims = auth.store.claims(&headers)?;
    auth.store.session_identity(&claims).await?;
    let changes = body.map_err(|_| Error::BadInput)?.0;
    if changes.username.as_ref().is_some_and(|v| v.len() > 100) {
        return Err(Error::BadInput);
    }
    let threshold = changes
        .balance_notify_threshold
        .as_ref()
        .map(threshold)
        .transpose()?;
    Ok(success(
        auth.store
            .update_profile(&claims, &changes, threshold)
            .await?,
    ))
}

// The original form sends zero to restore the site default. A missing or null key preserves it.
fn threshold(n: &Number) -> Result<Option<String>, Error> {
    let magnitude = crate::decimal::Decimal::magnitude(n).ok_or(Error::BadInput)?;
    if n.as_str().starts_with('-') || magnitude.digits.is_empty() {
        return Ok(None);
    }
    let amount = magnitude
        .units(8)
        .and_then(crate::wallet::Amount::from_units)
        .ok_or(Error::BadInput)?;
    Ok(Some(amount.text()))
}
