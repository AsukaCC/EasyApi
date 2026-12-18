use crate::{
    Store,
    user_directory::{
        bindable,
        email_blacklist::{inbox, local_probe},
        normalized,
    },
};
use futures_util::TryStreamExt;
use sqlx::{Sqlite, Transaction};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignupEmailError {
    Reserved,
    Exists,
    Blocked,
    Suffix(Vec<String>),
    DomainLimit,
    Unavailable,
}

impl From<sqlx::Error> for SignupEmailError {
    fn from(_: sqlx::Error) -> Self {
        Self::Unavailable
    }
}

impl Store {
    /// Call before inserting the new user, within the signup write transaction.
    pub async fn check_signup_inbox(
        tx: &mut Transaction<'_, Sqlite>,
        email: &str,
    ) -> Result<(), SignupEmailError> {
        let address = normalized(email);
        if !bindable(&address) {
            return Err(SignupEmailError::Reserved);
        }
        Self::ensure_inbox_available(tx, &address, None).await?;
        Self::check_signup_email_policy(tx, &address).await
    }

    pub(super) async fn ensure_inbox_available(
        db: &mut sqlx::SqliteConnection,
        address: &str,
        current_user: Option<&str>,
    ) -> Result<(), SignupEmailError> {
        let identity = inbox(address);
        let mut candidates = sqlx::query_scalar::<_, String>(
            "SELECT email FROM users WHERE deleted_at IS NULL AND (signup_email_probe=? OR signup_email_probe IS NULL)
             AND (?2 IS NULL OR id<>?2)"
        ).bind(local_probe(address)).bind(current_user).fetch(db);
        while let Some(stored) = candidates.try_next().await? {
            let stored = normalized(&stored);
            if stored == address || identity.is_some() && inbox(&stored) == identity {
                return Err(SignupEmailError::Exists);
            }
        }
        Ok(())
    }

    pub(super) async fn check_signup_email_policy(
        db: &mut sqlx::SqliteConnection,
        address: &str,
    ) -> Result<(), SignupEmailError> {
        Self::check_email_blacklist(db, address).await?;
        super::signup_domain::check(db, address).await
    }

    pub(super) async fn check_email_blacklist(
        db: &mut sqlx::SqliteConnection,
        address: &str,
    ) -> Result<(), SignupEmailError> {
        let identity = inbox(address);
        let blocked: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM registration_email_blacklist WHERE inbox=?)",
        )
        .bind(identity.as_deref().unwrap_or(address))
        .fetch_one(&mut *db)
        .await?;
        if blocked {
            return Err(SignupEmailError::Blocked);
        }
        Ok(())
    }
}
