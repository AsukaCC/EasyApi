use super::{edit, restore};
use crate::{EmailSignupDefaults, SignupEmailError, SignupInvitationError, Store, wallet::Amount};
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;
use uuid::Uuid;

#[derive(Debug)]
pub enum SignupCreationError {
    Disabled,
    VerificationRequired,
    Email(SignupEmailError),
    Invitation(SignupInvitationError),
    Unavailable,
}

impl From<sqlx::Error> for SignupCreationError {
    fn from(_: sqlx::Error) -> Self {
        Self::Unavailable
    }
}

impl Store {
    /// Persist a verified registration. The caller performs captcha and any required email challenge before hashing the password.
    pub async fn persist_email_signup(
        &self,
        email: &str,
        password_hash: &str,
        aff_code: &str,
        invitation_code: &str,
        email_verified: bool,
    ) -> Result<(String, EmailSignupDefaults), SignupCreationError> {
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let result =
            Self::insert_signup_user(&mut tx, email, password_hash, email_verified, "email")
                .await?;
        Store::commit_signup_invitation(tx, &result.0, aff_code, invitation_code)
            .await
            .map_err(SignupCreationError::Invitation)?;
        Ok(result)
    }

    pub(crate) async fn insert_signup_user(
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        email: &str,
        password_hash: &str,
        email_verified: bool,
        source: &str,
    ) -> Result<(String, EmailSignupDefaults), SignupCreationError> {
        let enabled:bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM registration_settings WHERE name='registration_enabled' AND value='true') AND NOT backend_mode_enabled FROM panel_settings WHERE singleton=1")
            .fetch_one(&mut **tx).await?;
        if !enabled {
            return Err(SignupCreationError::Disabled);
        }
        if !email_verified && sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM registration_settings WHERE name='email_verify_enabled' AND value='true')").fetch_one(&mut **tx).await? {
            return Err(SignupCreationError::VerificationRequired);
        }
        Store::check_signup_inbox(tx, email)
            .await
            .map_err(SignupCreationError::Email)?;
        Self::insert_signup_with_defaults(tx, email, password_hash, source).await
    }

    /// Caller verified the corporate membership and current registration exception inside this write transaction.
    pub(crate) async fn insert_verified_dingtalk_member(
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        email: &str,
        password_hash: &str,
    ) -> Result<(String, EmailSignupDefaults), SignupCreationError> {
        Store::check_signup_inbox(tx, email)
            .await
            .map_err(SignupCreationError::Email)?;
        Self::insert_signup_with_defaults(tx, email, password_hash, "dingtalk").await
    }

    /// Synthetic addresses come from authenticated provider profiles.
    pub(crate) async fn insert_synthetic_signup(
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        email: &str,
        password_hash: &str,
        provider: &str,
    ) -> Result<(String, EmailSignupDefaults), SignupCreationError> {
        if !matches!(provider, "wechat" | "oidc" | "dingtalk")
            || !email.ends_with(&format!("@{provider}-connect.invalid"))
            || !email_address::EmailAddress::is_valid(email)
        {
            return Err(SignupCreationError::Email(SignupEmailError::Reserved));
        }
        Self::insert_signup_with_defaults(tx, email, password_hash, provider).await
    }

    async fn insert_signup_with_defaults(
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        email: &str,
        password_hash: &str,
        source: &str,
    ) -> Result<(String, EmailSignupDefaults), SignupCreationError> {
        let defaults = Store::provider_defaults(tx, source, "grant_on_signup").await?;
        let id = Uuid::now_v7().to_string();
        let created:String = sqlx::query_scalar("INSERT INTO users(id,email,password_hash,role,concurrency,rpm_limit,signup_source) VALUES(?,?,?,'user',?,?,?) RETURNING created_at")
            .bind(&id).bind(email).bind(password_hash).bind(defaults.concurrency).bind(defaults.rpm_limit).bind(source).fetch_one(&mut **tx).await?;
        edit::bind_identity(
            tx,
            &id,
            &restore::normalized(email),
            &created,
            "user_repo_create",
        )
        .await
        .map_err(|e| match e {
            super::Error::IdentityConflict => SignupCreationError::Email(SignupEmailError::Exists),
            _ => SignupCreationError::Unavailable,
        })?;
        if defaults.balance > Amount::default() {
            initial_credit(tx, &id, defaults.balance).await?;
        }
        if defaults
            .subscriptions
            .as_array()
            .is_some_and(|items| !items.is_empty())
        {
            crate::subscription_defaults::enqueue(
                tx,
                &id,
                &defaults.subscriptions.to_string(),
                true,
            )
            .await?;
        }
        Ok((id, defaults))
    }
}

async fn initial_credit(
    db: &mut SqliteConnection,
    owner: &str,
    amount: Amount,
) -> Result<(), sqlx::Error> {
    let digest = Sha256::digest(format!("wallet-user-initial:{owner}"));
    let value = amount.text();
    let now =
        chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    // The before/after snapshot is valid only on a fresh, zero-balance wallet.
    sqlx::query_scalar::<_, String>(
        "UPDATE wallet_balances SET bonus_balance=? WHERE user_id=?
        AND bonus_balance='0.00000000' AND recharge_balance='0.00000000' RETURNING user_id",
    )
    .bind(&value)
    .bind(owner)
    .fetch_one(&mut *db)
    .await?;
    sqlx::query("INSERT INTO wallet_bonus_grants(id,user_id,original_amount,remaining_amount,source_type,source_id,status,created_at_us,updated_at_us) VALUES(?1,?2,?3,?3,'user_initial_balance',?2,'active',?4,?4)")
        .bind(Uuid::now_v7().to_string()).bind(owner).bind(&value).bind(now).execute(&mut *db).await?;
    sqlx::query_scalar::<_,String>("INSERT INTO signup_wallet_credits(id,user_id,digest,amount,created_at_us)
        SELECT ?1,?2,?3,?4,?5 WHERE NOT EXISTS(SELECT 1 FROM legacy_wallet_idempotency WHERE digest=?3) RETURNING id")
        .bind(Uuid::now_v7().to_string()).bind(owner).bind(&digest[..]).bind(value).bind(now).fetch_one(db).await?;
    Ok(())
}
