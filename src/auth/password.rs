use super::{Auth, Error, success};
use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
    http::HeaderMap,
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
pub(super) struct ChangePassword {
    old_password: Option<String>,
    new_password: Option<String>,
}

pub(super) async fn change(
    State(auth): State<Auth>,
    headers: HeaderMap,
    payload: Result<Json<ChangePassword>, JsonRejection>,
) -> Result<Json<Value>, Error> {
    let claims = auth.store.claims(&headers)?;
    let user = auth.store.session_identity(&claims).await?;
    let input = payload.map_err(|_| Error::BadInput)?.0;
    let old = input
        .old_password
        .filter(|p| !p.is_empty())
        .ok_or(Error::BadInput)?;
    let new = input
        .new_password
        .filter(|p| p.chars().count() >= 6)
        .ok_or(Error::BadInput)?;
    let permit = auth
        .bcrypt_slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| Error::Rate)?;
    let (before, after) = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        if old.len() > 72 || !bcrypt::verify(old, &user.password_hash).unwrap_or(false) {
            return Err(Error::PasswordIncorrect);
        }
        if new.len() > 72 {
            return Err(Error::PasswordHashFailed);
        }
        // Go bcrypt.DefaultCost is 10.
        let hash = bcrypt::hash(new, 10).map_err(|_| Error::PasswordHashFailed)?;
        Ok((user.password_hash, hash))
    })
    .await
    .map_err(|_| Error::Unavailable)??;
    auth.store
        .replace_session_password(&claims, &before, &after)
        .await?;
    Ok(success(json!({"message":"Password changed successfully"})))
}
