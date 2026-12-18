use super::{Error, REFRESH_TTL};
use crate::Store;

impl Identity {
    pub(super) async fn successful_login_profile(
        &self,
        db: &mut sqlx::SqliteConnection,
    ) -> Result<serde_json::Value, Error> {
        let now:String=sqlx::query_scalar("UPDATE users SET last_login_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=? RETURNING last_login_at")
            .bind(&self.id).fetch_one(&mut *db).await?;
        sqlx::query("UPDATE user_directory_profiles SET last_active_at=? WHERE user_id=?")
            .bind(&now)
            .bind(&self.id)
            .execute(&mut *db)
            .await?;
        let subject = crate::user_directory::normalized(&self.email);
        if crate::user_directory::bindable(&subject) {
            sqlx::query(
                "INSERT INTO email_login_identities(subject,user_id,identity_id,verified_at,source)
                VALUES(?,?,?,?,'auth_service_login_backfill') ON CONFLICT(subject) DO NOTHING",
            )
            .bind(subject)
            .bind(&self.id)
            .bind(uuid::Uuid::now_v7().to_string())
            .bind(now)
            .execute(&mut *db)
            .await?;
        }
        self.profile(db).await
    }
}

pub(crate) async fn backend_restricts(
    conn: &mut sqlx::SqliteConnection,
    role: &str,
) -> Result<bool, Error> {
    if role == "admin" {
        return Ok(false);
    }
    Ok(
        sqlx::query_scalar("SELECT backend_mode_enabled FROM panel_settings WHERE singleton=1")
            .fetch_one(conn)
            .await?,
    )
}

#[derive(sqlx::FromRow)]
pub(super) struct Identity {
    pub id: String,
    pub email: String,
    pub username: String,
    pub role: String,
    pub status: String,
    pub password_hash: String,
    pub token_version: i64,
    pub totp_enabled: bool,
    pub concurrency: i64,
    pub rpm_limit: i64,
    pub created_at: String,
    pub updated_at: String,
}

pub(crate) async fn wallet_summary(
    conn: &mut sqlx::SqliteConnection,
    id: &str,
) -> Result<serde_json::Value, Error> {
    sqlx::query_as::<_,crate::wallet::Balances>("SELECT recharge_balance,bonus_balance,frozen_recharge_balance,frozen_bonus_balance,total_recharged FROM wallet_balances WHERE user_id=?")
            .bind(id).fetch_one(conn).await?.summary().ok_or(Error::Unavailable)
}
impl Store {
    pub(crate) async fn panel_user_on(
        &self,
        conn: &mut sqlx::SqliteConnection,
        headers: &axum::http::HeaderMap,
    ) -> Result<serde_json::Value, Error> {
        Self::access_on(conn, &self.claims(headers)?)
            .await?
            .profile(conn)
            .await
    }
    pub(crate) async fn panel_owner_on(
        &self,
        conn: &mut sqlx::SqliteConnection,
        headers: &axum::http::HeaderMap,
    ) -> Result<String, Error> {
        Ok(self.panel_owner_role_on(conn, headers).await?.0)
    }
    pub(crate) async fn panel_owner_role_on(
        &self,
        conn: &mut sqlx::SqliteConnection,
        headers: &axum::http::HeaderMap,
    ) -> Result<(String, String), Error> {
        let identity = Self::access_on(conn, &self.claims(headers)?).await?;
        if backend_restricts(conn, &identity.role).await? {
            return Err(Error::BackendSelfService);
        }
        Ok((identity.id, identity.role))
    }
    pub(super) async fn login_identity(&self, email: &str) -> Result<Option<Identity>, Error> {
        let mut hits = sqlx::query_as::<_, Identity>(
            "SELECT * FROM users WHERE deleted_at IS NULL AND email=? COLLATE NOCASE LIMIT 2",
        )
        .bind(email)
        .fetch_all(&self.0)
        .await?;
        if hits.len() > 1 {
            return Err(Error::Unavailable);
        }
        Ok(hits.pop())
    }

    pub(super) async fn start_session(
        &self,
        user: &Identity,
        sid: &str,
        record_login: bool,
    ) -> Result<serde_json::Value, Error> {
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        if backend_restricts(&mut tx, &user.role).await? {
            return Err(Error::BackendLogin);
        }
        sqlx::query("DELETE FROM auth_sessions WHERE sid IN (SELECT sid FROM auth_sessions WHERE refresh_expires<=unixepoch() LIMIT 128)").execute(&mut *tx).await?;
        // Recheck eligibility after bcrypt; revocation may have raced the password check.
        let result=sqlx::query("INSERT INTO auth_sessions(sid,user_id,token_version,refresh_hash,refresh_expires,refresh_enabled) SELECT ?,id,token_version,randomblob(32),unixepoch()+?,0 FROM users WHERE id=? AND token_version=? AND deleted_at IS NULL AND status='active' AND totp_enabled=0")
            .bind(sid).bind(super::ACCESS_TTL as i64).bind(&user.id).bind(user.token_version).execute(&mut *tx).await?;
        if result.rows_affected() != 1 {
            return Err(Error::Revoked);
        }
        let profile = if record_login {
            user.successful_login_profile(&mut tx).await?
        } else {
            user.profile(&mut tx).await?
        };
        tx.commit().await?;
        Ok(profile)
    }

    pub(super) async fn attach_refresh(
        &self,
        sid: &str,
        digest: &[u8],
    ) -> Result<bool, sqlx::Error> {
        Ok(sqlx::query("UPDATE auth_sessions SET refresh_enabled=1,refresh_hash=?,refresh_expires=unixepoch()+?,binding_hash=? WHERE sid=? AND refresh_enabled=0 AND refresh_expires>unixepoch()")
            .bind(digest).bind(REFRESH_TTL).bind(super::session_network::current_hash()).bind(sid).execute(&self.0).await?.rows_affected()==1)
    }

    pub(super) async fn rotate(&self, old: &[u8], new: &[u8]) -> Result<(String, Identity), Error> {
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let (sid,user_id,version,expired,binding):(String,String,i64,bool,Option<String>)=sqlx::query_as("SELECT sid,user_id,token_version,refresh_expires<=unixepoch(),binding_hash FROM auth_sessions WHERE refresh_hash=? AND refresh_enabled=1").bind(old).fetch_optional(&mut *tx).await?.ok_or(Error::InvalidRefresh)?;
        if expired {
            return Err(Error::ExpiredRefresh);
        }
        let user: Identity = sqlx::query_as(
            "SELECT u.* FROM users u JOIN auth_sessions s ON s.user_id=u.id WHERE u.id=? AND u.token_version=? AND u.deleted_at IS NULL AND s.sid=? AND s.mfa_verified=u.totp_enabled",
        )
        .bind(user_id)
        .bind(version)
        .bind(&sid)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Error::Revoked)?;
        user.eligible()?;
        let current = super::session_network::current_hash();
        if let (Some(expected), Some(actual)) = (binding.as_deref(), current.as_deref())
            && expected != actual
            && Self::network_binding_enabled(&mut tx).await?
        {
            sqlx::query("DELETE FROM auth_sessions WHERE sid=?")
                .bind(&sid)
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            return Err(Error::RefreshBindingMismatch);
        }
        if backend_restricts(&mut tx, &user.role).await? {
            return Err(Error::BackendRefresh);
        }
        sqlx::query(
            "UPDATE auth_sessions SET refresh_hash=?,refresh_expires=unixepoch()+?,binding_hash=? WHERE sid=?",
        )
        .bind(new)
        .bind(REFRESH_TTL)
        .bind(current)
        .bind(&sid)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok((sid, user))
    }

    pub(super) async fn session_identity(&self, claims: &super::Claims) -> Result<Identity, Error> {
        let user = self.identity_for_access(claims).await?;
        if user.role != "admin"
            && backend_restricts(&mut *self.0.acquire().await?, &user.role).await?
        {
            return Err(Error::BackendSelfService);
        }
        Ok(user)
    }

    pub(super) async fn identity_for_access(
        &self,
        claims: &super::Claims,
    ) -> Result<Identity, Error> {
        Self::access_on(&mut *self.0.acquire().await?, claims).await
    }

    pub(super) async fn session_profile(
        &self,
        claims: &super::Claims,
    ) -> Result<serde_json::Value, Error> {
        let mut tx = self.0.begin().await?;
        let user = Self::access_on(&mut tx, claims).await?;
        if backend_restricts(&mut tx, &user.role).await? {
            return Err(Error::BackendSelfService);
        }
        let profile = self.owner_profile(&mut tx, &user).await?;
        tx.commit().await?;
        Ok(profile)
    }

    pub(super) async fn update_profile(
        &self,
        claims: &super::Claims,
        changes: &super::profile::ProfileChanges,
        threshold: Option<Option<String>>,
        avatar: Option<super::avatar::Avatar>,
    ) -> Result<serde_json::Value, Error> {
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let mut user = Self::access_on(&mut tx, claims).await?;
        if backend_restricts(&mut tx, &user.role).await? {
            return Err(Error::BackendSelfService);
        }
        let notice_changed = changes.balance_notify_enabled.is_some() || threshold.is_some();
        match avatar {
            Some(super::avatar::Avatar::Clear) => {
                sqlx::query("DELETE FROM user_avatars WHERE user_id=?")
                    .bind(&user.id)
                    .execute(&mut *tx)
                    .await?;
            }
            Some(super::avatar::Avatar::Save {
                provider,
                url,
                mime,
                bytes,
                sha,
            }) => {
                sqlx::query("INSERT INTO user_avatars(user_id,storage_provider,url,content_type,byte_size,sha256) VALUES(?,?,?,?,?,?)
                    ON CONFLICT(user_id) DO UPDATE SET storage_provider=excluded.storage_provider,storage_key='',url=excluded.url,content_type=excluded.content_type,byte_size=excluded.byte_size,sha256=excluded.sha256,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')")
                    .bind(&user.id).bind(provider).bind(url).bind(mime).bind(bytes).bind(sha).execute(&mut *tx).await?;
            }
            None => {}
        }
        if notice_changed {
            let updated = sqlx::query("UPDATE user_directory_profiles SET notify_enabled=coalesce(?,notify_enabled),threshold_value=CASE WHEN ? THEN ? ELSE threshold_value END WHERE user_id=?")
                .bind(changes.balance_notify_enabled).bind(threshold.is_some()).bind(threshold.flatten()).bind(&user.id)
                .execute(&mut *tx).await?;
            if updated.rows_affected() != 1 {
                return Err(Error::Unavailable);
            }
        }
        if changes.username.is_some() || notice_changed {
            (user.username,user.updated_at) = sqlx::query_as("UPDATE users SET username=coalesce(?,username),updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=? RETURNING username,updated_at")
                .bind(&changes.username).bind(&user.id).fetch_one(&mut *tx).await?;
        }
        let profile = self.owner_profile(&mut tx, &user).await?;
        tx.commit().await?;
        Ok(profile)
    }

    pub(super) async fn edit_notice_email(
        &self,
        claims: &super::Claims,
        email: &str,
        disabled: Option<bool>,
    ) -> Result<serde_json::Value, Error> {
        if !crate::user_directory::valid_email(email) {
            return Err(Error::BadInput);
        }
        // Go uses strings.EqualFold, including Unicode simple case folding.
        let pattern = regex::Regex::new(&format!(r"(?i)\A{}\z", regex::escape(email)))
            .map_err(|_| Error::BadInput)?;
        let matches =
            |v: &serde_json::Value| v["email"].as_str().is_some_and(|s| pattern.is_match(s));
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let mut user = Self::access_on(&mut tx, claims).await?;
        if backend_restricts(&mut tx, &user.role).await? {
            return Err(Error::BackendSelfService);
        }
        let mut entries = crate::user_directory::NoticePreferences::for_owner(&mut tx, &user.id)
            .await
            .map_err(|_| Error::Unavailable)?
            .ok_or(Error::Unavailable)?
            .emails()
            .map_err(|_| Error::Unavailable)?;
        let index = entries
            .iter()
            .position(matches)
            .ok_or(Error::EmailNotFound)?;
        match disabled {
            Some(flag) => entries[index]["disabled"] = flag.into(),
            None => entries.retain(|v| !matches(v)),
        }
        sqlx::query("UPDATE user_directory_profiles SET notice_emails=? WHERE user_id=?")
            .bind(serde_json::Value::Array(entries).to_string())
            .bind(&user.id)
            .execute(&mut *tx)
            .await?;
        user.updated_at = sqlx::query_scalar("UPDATE users SET updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=? RETURNING updated_at")
            .bind(&user.id).fetch_one(&mut *tx).await?;
        let profile = self.owner_profile(&mut tx, &user).await?;
        tx.commit().await?;
        Ok(profile)
    }

    pub(super) async fn owner_profile(
        &self,
        db: &mut sqlx::SqliteConnection,
        user: &Identity,
    ) -> Result<serde_json::Value, Error> {
        let mut profile = user.profile(db).await?;
        for provider in [
            super::connect_profile::BindingProvider::Wechat,
            super::connect_profile::BindingProvider::Oidc,
            super::connect_profile::BindingProvider::Dingtalk,
        ] {
            self.add_connect_summary(db, user, &mut profile, provider)
                .await?;
        }
        super::email_summary::add(db, &user.id, &user.email, &mut profile).await?;
        if let Some(url) = sqlx::query_scalar::<_, String>(
            "SELECT url FROM user_avatars WHERE user_id=? AND url<>''",
        )
        .bind(&user.id)
        .fetch_optional(&mut *db)
        .await?
        {
            profile["avatar_url"] = url.into();
        }
        super::profile_sources::add(db, &user.id, &user.username, &mut profile).await?;
        // Older migrated installations may predate the directory projection.
        if let Some(notices) = crate::user_directory::NoticePreferences::for_owner(db, &user.id)
            .await
            .map_err(|_| Error::Unavailable)?
        {
            notices
                .add_to(&mut profile)
                .map_err(|_| Error::Unavailable)?;
        }
        Ok(profile)
    }

    pub(super) async fn access_on(
        conn: &mut sqlx::SqliteConnection,
        claims: &super::Claims,
    ) -> Result<Identity, Error> {
        if let Some(principal) = super::mcp::transport::private_principal() {
            return principal.identity(conn, claims).await;
        }
        let user:Identity=sqlx::query_as("SELECT u.* FROM users u JOIN auth_sessions s ON u.id=s.user_id AND u.token_version=s.token_version WHERE s.sid=? AND u.id=? AND u.token_version=? AND u.deleted_at IS NULL AND s.refresh_expires>unixepoch() AND s.mfa_verified=u.totp_enabled")
            .bind(&claims.sid).bind(&claims.user_id).bind(claims.token_version).fetch_optional(conn).await?.ok_or(Error::AccessRevoked)?;
        user.eligible()?;
        Ok(user)
    }

    pub(super) async fn end_session(&self, hash: &[u8]) -> Result<(), Error> {
        sqlx::query("DELETE FROM auth_sessions WHERE refresh_hash=? AND refresh_enabled=1")
            .bind(hash)
            .execute(&self.0)
            .await?;
        Ok(())
    }

    pub(super) async fn end_all_sessions(&self, claims: &super::Claims) -> Result<(), Error> {
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let role:String=sqlx::query_scalar("SELECT u.role FROM users u JOIN auth_sessions s ON s.user_id=u.id AND s.token_version=u.token_version WHERE s.sid=? AND u.id=? AND u.token_version=? AND s.refresh_expires>unixepoch()").bind(&claims.sid).bind(&claims.user_id).bind(claims.token_version).fetch_optional(&mut *tx).await?.ok_or(Error::AccessRevoked)?;
        if backend_restricts(&mut tx, &role).await? {
            return Err(Error::BackendSelfService);
        }
        sqlx::query("UPDATE mcp_oauth_grants SET revoked_at_us=CAST(unixepoch('subsec')*1000000 AS INTEGER) WHERE user_id=? AND revoked_at_us IS NULL")
            .bind(&claims.user_id).execute(&mut *tx).await?;
        Self::revoke_sessions_on(&mut tx, claims).await?;
        tx.commit().await?;
        Ok(())
    }

    pub(super) async fn revoke_sessions_on(
        db: &mut sqlx::SqliteConnection,
        claims: &super::Claims,
    ) -> Result<(), Error> {
        // Bump the version so that an in-flight login using the old snapshot cannot insert later.
        let res=sqlx::query("UPDATE users SET token_version=token_version+1 WHERE id=? AND token_version=? AND EXISTS(SELECT 1 FROM auth_sessions WHERE sid=? AND user_id=users.id AND refresh_expires>unixepoch())")
            .bind(&claims.user_id).bind(claims.token_version).bind(&claims.sid).execute(&mut *db).await?;
        if res.rows_affected() != 1 {
            return Err(Error::AccessRevoked);
        }
        sqlx::query("DELETE FROM auth_sessions WHERE user_id=?")
            .bind(&claims.user_id)
            .execute(&mut *db)
            .await?;
        Ok(())
    }

    pub(super) async fn replace_session_password(
        &self,
        claims: &super::Claims,
        before: &str,
        after: &str,
    ) -> Result<(), Error> {
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let user = Self::access_on(&mut tx, claims).await?;
        if backend_restricts(&mut tx, &user.role).await? {
            return Err(Error::BackendSelfService);
        }
        // revoke_on_identity_change increments token_version and deletes all owner sessions.
        let changed = sqlx::query("UPDATE users SET password_hash=?, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=? AND password_hash=?")
            .bind(after).bind(user.id).bind(before).execute(&mut *tx).await?;
        if changed.rows_affected() != 1 {
            return Err(Error::AccessRevoked);
        }
        tx.commit().await?;
        Ok(())
    }
}
