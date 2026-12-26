use super::{Error, Failure, Identity, Method, Subject, generator};
use crate::{
    Store,
    auth::{ACCESS_TTL, repo::backend_restricts},
};
use chacha20poly1305::{
    XNonce,
    aead::{Aead, Payload},
};
use sha2::{Digest, Sha256};
use sqlx::{Sqlite, SqliteConnection, Transaction};

async fn current(conn: &mut SqliteConnection, who: &Subject) -> Result<Identity, Error> {
    let user:Identity=sqlx::query_as("SELECT u.* FROM users u JOIN auth_sessions s ON s.user_id=u.id AND s.token_version=u.token_version AND s.mfa_verified=u.totp_enabled WHERE u.id=? AND s.sid=? AND s.refresh_expires>unixepoch() AND u.status='active' AND u.deleted_at IS NULL")
        .bind(&who.id).bind(&who.sid).fetch_optional(&mut *conn).await?.ok_or(Error::AccessRevoked)?;
    if backend_restricts(conn, &user.role).await? {
        return Err(Error::BackendSelfService);
    }
    Ok(user)
}
async fn email_verification(conn: &mut SqliteConnection) -> Result<bool, Error> {
    Ok(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM registration_settings WHERE name='email_verify_enabled' AND value='true')")
        .fetch_one(conn).await?)
}

async fn require_current_method(
    db: &mut SqliteConnection,
    user: &Identity,
    verified: Method,
) -> Result<(), Error> {
    let required = Method::for_user(user, email_verification(db).await?);
    if required != verified {
        return Err(match required {
            Method::Email => Failure::EmailCodeRequired,
            Method::Password => Failure::PasswordRequired,
        }
        .into());
    }
    Ok(())
}
async fn can_enroll(conn: &mut SqliteConnection, who: &Subject) -> Result<Identity, Error> {
    let user = current(conn, who).await?;
    if user.totp_enabled {
        return Err(Failure::Already.into());
    }
    Ok(user)
}
fn hash(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

impl Store {
    pub(super) async fn factor_status(&self, id: &str) -> Result<(bool, Option<i64>), Error> {
        Ok(sqlx::query_as("SELECT u.totp_enabled,f.enabled_at FROM users u LEFT JOIN totp_factors f ON f.user_id=u.id WHERE u.id=?").bind(id).fetch_one(&self.0).await?)
    }
    pub(super) async fn factor_identity(&self, who: &Subject) -> Result<(Identity, bool), Error> {
        let mut conn = self.0.acquire().await?;
        Ok((
            current(&mut conn, who).await?,
            email_verification(&mut conn).await?,
        ))
    }
    fn seal(&self, id: &str, seed: &[u8]) -> Result<Vec<u8>, Error> {
        let mut nonce = [0; 24];
        getrandom::fill(&mut nonce).map_err(|_| Error::Unavailable)?;
        let cipher = self
            .1
            .totp
            .encrypt(
                XNonce::from_slice(&nonce),
                Payload {
                    msg: seed,
                    aad: id.as_bytes(),
                },
            )
            .map_err(|_| Error::MfaUnavailable)?;
        let mut result = nonce.to_vec();
        result.extend(cipher);
        Ok(result)
    }
    #[cfg(feature = "legacy-postgres")]
    pub fn seal_rehearsal_factor(&self, id: &str, seed: &[u8]) -> anyhow::Result<Vec<u8>> {
        self.seal(id, seed)
            .map_err(|_| anyhow::anyhow!("cannot seal rehearsal factor"))
    }
    #[cfg(feature = "legacy-postgres")]
    pub async fn install_rehearsal_factor(
        &self,
        db: &mut SqliteConnection,
        id: &str,
        seed: &[u8],
        enabled_at: i64,
    ) -> anyhow::Result<()> {
        use anyhow::{Context, ensure};
        use subtle::ConstantTimeEq;
        // Keep the factor closed until the complete migration installs its replay barrier.
        let sealed = self.seal_rehearsal_factor(id, seed)?;
        sqlx::query(
            "INSERT INTO totp_factors(user_id,sealed,enabled_at,last_step) VALUES(?,?,?,?)",
        )
        .bind(id)
        .bind(sealed)
        .bind(enabled_at)
        .bind(i64::MAX)
        .execute(&mut *db)
        .await
        .context("cannot project rehearsal factor")?;
        let saved: Vec<u8> = sqlx::query_scalar(
            "SELECT sealed FROM totp_factors WHERE user_id=? AND enabled_at=? AND last_step=?",
        )
        .bind(id)
        .bind(enabled_at)
        .bind(i64::MAX)
        .fetch_one(db)
        .await
        .context("cannot read projected factor")?;
        let verified = zeroize::Zeroizing::new(
            self.unseal(id, &saved)
                .map_err(|_| anyhow::anyhow!("cannot authenticate projected factor"))?,
        );
        ensure!(
            bool::from(seed.ct_eq(verified.as_slice())),
            "projected factor differs"
        );
        Ok(())
    }
    fn unseal(&self, id: &str, blob: &[u8]) -> Result<Vec<u8>, Error> {
        let (nonce, data) = blob.split_at_checked(24).ok_or(Error::MfaUnavailable)?;
        self.1
            .totp
            .decrypt(
                XNonce::from_slice(nonce),
                Payload {
                    msg: data,
                    aad: id.as_bytes(),
                },
            )
            .map_err(|_| Error::MfaUnavailable)
    }
    pub(super) async fn begin_binding(
        &self,
        who: &Subject,
        seed: &[u8],
        token: &str,
        method: Method,
    ) -> Result<(), Error> {
        let sealed = self.seal(&who.id, seed)?;
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let user = can_enroll(&mut tx, who).await?;
        require_current_method(&mut tx, &user, method).await?;
        sqlx::query("INSERT INTO totp_setups(user_id,sid,token_hash,sealed,expires) VALUES(?,?,?,?,unixepoch()+300) ON CONFLICT(user_id) DO UPDATE SET sid=excluded.sid,token_hash=excluded.token_hash,sealed=excluded.sealed,expires=excluded.expires")
            .bind(&who.id).bind(&who.sid).bind(hash(token)).bind(sealed).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
    // Return the write transaction to the caller on success. Commit failed attempt counters
    // here; returning a normal transaction error would roll them back with the operation.
    async fn verify_step<'a>(
        &self,
        mut tx: Transaction<'a, Sqlite>,
        user: &Identity,
        blob: &[u8],
        last: i64,
        code: &str,
    ) -> Result<(Transaction<'a, Sqlite>, i64), Error> {
        let now: i64 = sqlx::query_scalar("SELECT unixepoch()")
            .fetch_one(&mut *tx)
            .await?;
        let blocked:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM totp_attempts WHERE user_id=? AND failures>=5 AND expires>?)").bind(&user.id).bind(now).fetch_one(&mut *tx).await?;
        if blocked {
            return Err(Failure::Attempts.into());
        }
        let otp = generator(self.unseal(&user.id, blob)?, &user.email)?;
        let step = now / 30;
        // Prefer the latest matching step in the rare case adjacent codes collide.
        let matched = (step - 1..=step + 1)
            .rev()
            .find(|s| otp.check(code, (*s * 30) as u64));
        let Some(used) = matched else {
            sqlx::query("INSERT INTO totp_attempts(user_id,failures,expires) VALUES(?,1,?+900) ON CONFLICT(user_id) DO UPDATE SET failures=CASE WHEN expires<=? THEN 1 ELSE failures+1 END,expires=excluded.expires").bind(&user.id).bind(now).bind(now).execute(&mut *tx).await?;
            tx.commit().await?;
            return Err(Failure::Code.into());
        };
        // A code still on the authenticator after a successful check is not a
        // new guess. Reject it without increasing or clearing the failure count.
        if used <= last {
            return Err(Failure::CodeUsed.into());
        }
        sqlx::query("DELETE FROM totp_attempts WHERE user_id=?")
            .bind(&user.id)
            .execute(&mut *tx)
            .await?;
        Ok((tx, used))
    }
    pub(super) async fn finish_binding(
        &self,
        who: &Subject,
        token: &str,
        code: &str,
    ) -> Result<(), Error> {
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let user = can_enroll(&mut tx, who).await?;
        let sealed:Vec<u8>=sqlx::query_scalar("SELECT sealed FROM totp_setups WHERE user_id=? AND sid=? AND token_hash=? AND expires>unixepoch()").bind(&who.id).bind(&who.sid).bind(hash(token)).fetch_optional(&mut *tx).await?.ok_or(Failure::SetupExpired)?;
        let (mut tx, used) = self.verify_step(tx, &user, &sealed, -1, code).await?;
        sqlx::query("INSERT INTO totp_factors(user_id,sealed,last_step) VALUES(?,?,?)")
            .bind(&who.id)
            .bind(sealed)
            .bind(used)
            .execute(&mut *tx)
            .await?;
        // The existing identity trigger revokes all sessions; pending setups cascade with them.
        sqlx::query("UPDATE users SET totp_enabled=1 WHERE id=?")
            .bind(&who.id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    pub(super) async fn factor_password_hash(&self, who: &Subject) -> Result<String, Error> {
        let mut conn = self.0.acquire().await?;
        let user = current(&mut conn, who).await?;
        if !user.totp_enabled {
            return Err(Failure::Missing.into());
        }
        Ok(user.password_hash)
    }

    pub(super) async fn remove_factor(
        &self,
        who: &Subject,
        verified_hash: &str,
        code: &str,
    ) -> Result<(), Error> {
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let user = current(&mut tx, who).await?;
        if !user.totp_enabled {
            return Err(Failure::Missing.into());
        }
        // Password verification runs outside the write lock. Recheck both the
        // session and the verified password before consuming the factor.
        if user.password_hash != verified_hash {
            return Err(Error::AccessRevoked);
        }
        let mut tx = self.use_factor(tx, &user, code).await?;
        sqlx::query("DELETE FROM totp_factors WHERE user_id=?")
            .bind(&who.id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE users SET totp_enabled=0 WHERE id=?")
            .bind(&who.id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }
    pub(super) async fn begin_factor_login(
        &self,
        user: &Identity,
        token: &str,
    ) -> Result<(), Error> {
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        Self::insert_factor_challenge(&mut tx, user, token, None).await?;
        tx.commit().await?;
        Ok(())
    }
    pub(in crate::auth) async fn insert_factor_challenge(
        tx: &mut Transaction<'_, Sqlite>,
        user: &Identity,
        token: &str,
        context: Option<&str>,
    ) -> Result<(), Error> {
        if backend_restricts(tx, &user.role).await? {
            return Err(Error::BackendLogin);
        }
        sqlx::query("DELETE FROM totp_logins WHERE token_hash IN (SELECT token_hash FROM totp_logins WHERE expires<=unixepoch() LIMIT 128)").execute(&mut **tx).await?;
        let r=sqlx::query("INSERT INTO totp_logins(token_hash,user_id,token_version,expires,oauth_context) SELECT ?,u.id,u.token_version,unixepoch()+300,? FROM users u JOIN totp_factors f ON f.user_id=u.id WHERE u.id=? AND u.token_version=? AND u.deleted_at IS NULL AND u.status='active' AND u.totp_enabled=1").bind(hash(token)).bind(context).bind(&user.id).bind(user.token_version).execute(&mut **tx).await?;
        if r.rows_affected() != 1 {
            return Err(Error::MfaUnavailable);
        }
        Ok(())
    }
    async fn use_factor<'a>(
        &self,
        mut tx: Transaction<'a, Sqlite>,
        user: &Identity,
        code: &str,
    ) -> Result<Transaction<'a, Sqlite>, Error> {
        let (blob, last): (Vec<u8>, i64) =
            sqlx::query_as("SELECT sealed,last_step FROM totp_factors WHERE user_id=?")
                .bind(&user.id)
                .fetch_optional(&mut *tx)
                .await?
                .ok_or(Failure::Missing)?;
        let (mut tx, used) = self.verify_step(tx, user, &blob, last, code).await?;
        sqlx::query("UPDATE totp_factors SET last_step=? WHERE user_id=?")
            .bind(used)
            .bind(&user.id)
            .execute(&mut *tx)
            .await?;
        Ok(tx)
    }
    pub(super) async fn finish_factor_login(
        &self,
        token: &str,
        code: &str,
        sid: &str,
    ) -> Result<(Identity, serde_json::Value, bool), Error> {
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let key = hash(token);
        let user:Identity=sqlx::query_as("SELECT u.* FROM users u JOIN totp_logins l ON l.user_id=u.id AND l.token_version=u.token_version WHERE l.token_hash=? AND l.expires>unixepoch() AND u.status='active' AND u.deleted_at IS NULL AND u.totp_enabled=1").bind(&key).fetch_optional(&mut *tx).await?.ok_or(Failure::LoginExpired)?;
        if backend_restricts(&mut tx, &user.role).await? {
            return Err(Error::BackendLogin);
        }
        let mut tx = self.use_factor(tx, &user, code).await?;
        let context: Option<String> = sqlx::query_scalar(
            "DELETE FROM totp_logins WHERE token_hash=? RETURNING oauth_context",
        )
        .bind(key)
        .fetch_one(&mut *tx)
        .await?;
        let mut clear_pending = false;
        if let Some(context) = context {
            let stored: serde_json::Value =
                serde_json::from_str(&context).map_err(|_| Error::Unavailable)?;
            if stored.get("kind").is_some() {
                let action: crate::auth::pending_bind::FactorAction =
                    serde_json::from_value(stored).map_err(|_| Error::Unavailable)?;
                clear_pending = action.finish(&mut tx, &user).await?;
            } else {
                crate::auth::email_oauth::callback::complete_factor(&mut tx, &user, &context)
                    .await?;
            }
        }
        sqlx::query("INSERT INTO auth_sessions(sid,user_id,token_version,refresh_hash,refresh_expires,mfa_verified,refresh_enabled) VALUES(?,?,?,randomblob(32),unixepoch()+?,1,0)").bind(sid).bind(&user.id).bind(user.token_version).bind(ACCESS_TTL as i64).execute(&mut *tx).await?;
        let user = if clear_pending {
            sqlx::query_as("SELECT * FROM users WHERE id=?")
                .bind(&user.id)
                .fetch_one(&mut *tx)
                .await?
        } else {
            user
        };
        let profile = user.successful_login_profile(&mut tx).await?;
        tx.commit().await?;
        Ok((user, profile, clear_pending))
    }
    pub(crate) async fn verify_admin_factor<'a>(
        &self,
        mut tx: Transaction<'a, Sqlite>,
        claims: &crate::auth::Claims,
        code: &str,
    ) -> Result<(Transaction<'a, Sqlite>, String, String), Error> {
        let user = Self::access_on(&mut tx, claims).await?;
        if user.role != "admin" {
            return Err(Error::AdminRequired);
        }
        if !user.totp_enabled {
            return Err(Failure::Missing.into());
        }
        Ok((self.use_factor(tx, &user, code).await?, user.id, user.email))
    }

    pub(super) async fn grant_step_up(&self, who: &Subject, code: &str) -> Result<(), Error> {
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let user = current(&mut tx, who).await?;
        if !user.totp_enabled {
            return Err(Failure::Missing.into());
        }
        let mut tx = self.use_factor(tx, &user, code).await?;
        sqlx::query(
            "UPDATE auth_sessions SET step_up_until=unixepoch()+900 WHERE sid=? AND user_id=?",
        )
        .bind(&who.sid)
        .bind(&who.id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }
}
