use super::{Auth, Error, success};
use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
    http::HeaderMap,
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug)]
pub(crate) struct PasswordViolation {
    pub(crate) reason: &'static str,
    pub(crate) message: &'static str,
}

impl From<PasswordViolation> for Error {
    fn from(violation: PasswordViolation) -> Self {
        Self::PasswordPolicy(violation)
    }
}

// Apply only when setting a new password. Existing credentials must remain usable.
pub(crate) fn validate_new_password(raw: &str) -> Result<(), PasswordViolation> {
    static CATEGORIES: std::sync::LazyLock<regex::RegexSet> = std::sync::LazyLock::new(|| {
        regex::RegexSet::new([r"\p{L}", r"\p{N}", r"[\p{P}\p{S}]"])
            .expect("valid Unicode password categories")
    });

    if raw.len() > 72 {
        return Err(PasswordViolation {
            reason: "PASSWORD_TOO_LONG",
            message: "password must be at most 72 bytes",
        });
    }
    if raw.chars().count() < 8 {
        return Err(PasswordViolation {
            reason: "PASSWORD_TOO_SHORT",
            message: "password must be at least 8 characters",
        });
    }
    if CATEGORIES.matches(raw).iter().count() < 2 {
        return Err(PasswordViolation {
            reason: "PASSWORD_TOO_WEAK",
            message: "password must include at least two of letters, numbers and symbols",
        });
    }
    Ok(())
}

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
    let new = input.new_password.ok_or(Error::BadInput)?;
    validate_new_password(&new)?;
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

pub(super) async fn verify_password(
    auth: &Auth,
    password: String,
    hash: &str,
) -> Result<(), Error> {
    if password.is_empty() {
        return Err(super::mfa::Failure::PasswordRequired.into());
    }
    if password.len() > 72 {
        return Err(Error::PasswordIncorrect);
    }
    let slot = auth
        .bcrypt_slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| Error::Rate)?;
    let hash = hash.to_owned();
    let verified = tokio::task::spawn_blocking(move || {
        let _slot = slot;
        bcrypt::verify(password, hash.as_str()).unwrap_or(false)
    })
    .await
    .map_err(|_| Error::Unavailable)?;
    if !verified {
        return Err(Error::PasswordIncorrect);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::validate_new_password;

    #[test]
    fn new_password_requires_two_categories_within_character_and_byte_limits() {
        for value in [
            "a".repeat(8),
            "3".repeat(12),
            "!".repeat(8),
            "字 ".repeat(5),
        ] {
            assert_eq!(
                validate_new_password(&value).unwrap_err().reason,
                "PASSWORD_TOO_WEAK"
            );
        }
        for value in ["字".repeat(6) + "2", "🪐".repeat(6) + "a"] {
            assert_eq!(
                validate_new_password(&value).unwrap_err().reason,
                "PASSWORD_TOO_SHORT"
            );
        }
        for value in [
            "a".repeat(7) + "2",
            "字".repeat(7) + "!",
            "3".repeat(7) + "🪐",
            "字".repeat(23) + "１",
            "a".repeat(71) + "-",
        ] {
            assert!(validate_new_password(&value).is_ok());
        }
        for value in ["字".repeat(24) + "2", "a".repeat(72) + "!"] {
            assert_eq!(
                validate_new_password(&value).unwrap_err().reason,
                "PASSWORD_TOO_LONG"
            );
        }
    }
}
