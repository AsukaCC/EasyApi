use super::{Auth, Error, success};
use crate::Store;
use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

#[derive(Deserialize)]
pub(super) struct Input {
    email: String,
    token: String,
    new_password: String,
}

impl Store {
    pub(super) async fn check_password_reset_enabled(&self) -> Result<(), Error> {
        Self::require_reset_on(&mut *self.0.acquire().await?).await
    }

    async fn require_reset_on(conn: &mut sqlx::SqliteConnection) -> Result<(), Error> {
        let enabled:bool = sqlx::query_scalar("SELECT count(*)=2 FROM registration_settings WHERE name IN ('password_reset_enabled','email_verify_enabled') AND value='true'").fetch_one(conn).await?;
        if enabled {
            Ok(())
        } else {
            Err(Error::ResetDisabled)
        }
    }
    /// Issue a fresh secret only for the still-active recipient selected by the mail worker.
    pub async fn issue_password_reset_token(
        &self,
        owner: &str,
        email: &str,
    ) -> anyhow::Result<Zeroizing<String>> {
        let mut bytes = Zeroizing::new([0u8; 32]);
        getrandom::fill(bytes.as_mut_slice())?;
        let token = Zeroizing::new(hex::encode(bytes.as_slice()));
        let digest = Sha256::digest(token.as_bytes());
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        sqlx::query_scalar::<_,String>("INSERT INTO password_reset_tokens(user_id,digest,expires_at)
            SELECT id,?1,unixepoch()+1800 FROM users WHERE id=?2 AND email=?3 COLLATE NOCASE AND status='active' AND deleted_at IS NULL
            ON CONFLICT(user_id) DO UPDATE SET digest=excluded.digest,expires_at=excluded.expires_at RETURNING user_id")
            .bind(&digest[..]).bind(owner).bind(email).fetch_one(&mut *tx).await?;
        sqlx::query("DELETE FROM password_reset_tokens WHERE user_id IN (SELECT user_id FROM password_reset_tokens WHERE expires_at<=unixepoch() ORDER BY expires_at LIMIT 128)").execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(token)
    }

    async fn consume_reset(&self, email: &str, token: &str) -> Result<(String, i64), Error> {
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        Self::require_reset_on(&mut tx).await?;
        let digest = Sha256::digest(token.as_bytes());
        let owner:String = sqlx::query_scalar("DELETE FROM password_reset_tokens WHERE digest=? AND expires_at>unixepoch()
            AND EXISTS(SELECT 1 FROM users WHERE id=password_reset_tokens.user_id AND email=? COLLATE NOCASE AND deleted_at IS NULL) RETURNING user_id")
            .bind(&digest[..]).bind(email).fetch_optional(&mut *tx).await?.ok_or(Error::InvalidResetToken)?;
        let (status, version): (String, i64) =
            sqlx::query_as("SELECT status,token_version FROM users WHERE id=?")
                .bind(&owner)
                .fetch_one(&mut *tx)
                .await?;
        tx.commit().await?;
        if status != "active" {
            return Err(Error::Inactive);
        }
        Ok((owner, version))
    }
}

pub(super) async fn handle(
    State(auth): State<Auth>,
    body: Result<Json<Input>, JsonRejection>,
) -> Result<Json<Value>, Error> {
    auth.store.backend_registration_guard().await?;
    let input = body.map_err(|_| Error::BadInput)?.0;
    if input.email.len() > 254
        || input.email.contains(['\n', '\r'])
        || !email_address::EmailAddress::is_valid(&input.email)
        || input.token.is_empty()
        || input.new_password.chars().count() < 6
    {
        return Err(Error::BadInput);
    }
    let permit = auth
        .bcrypt_slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| Error::Rate)?;
    let (owner, version) = auth.store.consume_reset(&input.email, &input.token).await?;
    let password = Zeroizing::new(input.new_password);
    if password.len() > 72 {
        return Err(Error::PasswordHashFailed);
    }
    let hash = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        bcrypt::hash(password.as_bytes(), 10)
    })
    .await
    .map_err(|_| Error::Unavailable)?
    .map_err(|_| Error::PasswordHashFailed)?;
    // The identity-change trigger revokes sessions and increments the version in this write.
    let changed = sqlx::query("UPDATE users SET password_hash=?,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=? AND token_version=? AND status='active' AND deleted_at IS NULL")
        .bind(hash).bind(owner).bind(version).execute(&auth.store.0).await?;
    if changed.rows_affected() != 1 {
        return Err(Error::InvalidResetToken);
    }
    Ok(success(
        json!({"message":"Your password has been reset successfully. You can now log in with your new password."}),
    ))
}
