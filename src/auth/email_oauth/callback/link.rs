use super::{
    Auth, Config, Provider, VerifiedProfile, add_cookie, auth, cookie, redirect, verified_profile,
};
use crate::{
    Store,
    auth::{Error, Identity, binding},
};
use axum::{http::HeaderMap, response::Response};
use sha2::{Digest, Sha256};

#[derive(sqlx::FromRow)]
struct Link {
    sid: String,
    user_id: String,
    token_version: i64,
    expires_at: i64,
}

impl Store {
    async fn consume_google_link(&self, state: &str, verifier: &str) -> Result<Link, Error> {
        sqlx::query_as(
            "DELETE FROM google_link_requests
            WHERE state_hash=? AND browser_hash=? AND expires_at>unixepoch()
            RETURNING sid,user_id,token_version,expires_at",
        )
        .bind(Sha256::digest(state).to_vec())
        .bind(Sha256::digest(verifier).to_vec())
        .fetch_optional(&self.0)
        .await?
        .ok_or(Error::AccessRevoked)
    }

    async fn attach_google(
        &self,
        link: Link,
        profile: &VerifiedProfile,
        zone: chrono_tz::Tz,
    ) -> Result<(), Error> {
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let user: Identity = sqlx::query_as(
            "SELECT u.* FROM users u JOIN auth_sessions s
            ON u.id=s.user_id AND s.token_version=u.token_version AND s.mfa_verified=u.totp_enabled
            WHERE s.sid=? AND u.id=? AND u.token_version=? AND u.deleted_at IS NULL
              AND s.refresh_expires>unixepoch() AND ?>unixepoch()",
        )
        .bind(&link.sid)
        .bind(&link.user_id)
        .bind(link.token_version)
        .bind(link.expires_at)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Error::AccessRevoked)?;
        user.eligible()?;
        if auth::backend_restricts(&mut tx, &user.role).await? {
            return Err(Error::BackendSelfService);
        }
        if binding::google_account(&mut tx, &user.id).await?.is_some() {
            return Err(Error::IdentityOwnerConflict);
        }
        // Reject identities already used elsewhere, including legacy ownership
        // conflicts. A matching email alone can never select the binding target.
        if let Some((owner, _)) =
            super::resolve_owner(&mut tx, Provider::Google, &profile.subject, &profile.email)
                .await
                .map_err(|_| Error::IdentityOwnerConflict)?
            && owner.id != user.id
        {
            return Err(Error::IdentityOwnerConflict);
        }
        sqlx::query("INSERT INTO email_oauth_identities(identity_id,user_id,provider_type,provider_key,provider_subject,metadata)
            VALUES(?,?,'google','google',?,?)")
            .bind(uuid::Uuid::now_v7().to_string()).bind(&user.id)
            .bind(&profile.subject).bind(profile.metadata.to_string()).execute(&mut *tx).await?;
        auth::email_oauth::first_bind::apply(&mut tx, &user.id, "google", zone).await?;
        tx.commit().await?;
        Ok(())
    }
}

pub(super) async fn finish(
    auth: &Auth,
    config: &Config,
    zone: chrono_tz::Tz,
    headers: &HeaderMap,
    state: &str,
    code: &str,
    error: &str,
) -> Result<Response, Error> {
    let Some(verifier) = cookie(headers, binding::BROWSER) else {
        return redirect("/profile", &[("google_link", "expired")]);
    };
    // Take the challenge before the network call, and recheck the session
    // in the final write transaction after Google responds.
    let link = match auth.store.consume_google_link(state, &verifier).await {
        Ok(link) => link,
        Err(Error::AccessRevoked) => return redirect("/profile", &[("google_link", "expired")]),
        Err(e) => return Err(e),
    };
    let result = if !error.is_empty() || code.is_empty() {
        "cancelled"
    } else {
        match verified_profile(auth, Provider::Google, config, code, Some(&verifier)).await {
            Ok(profile) => match auth.store.attach_google(link, &profile, zone).await {
                Ok(()) => "linked",
                Err(Error::IdentityOwnerConflict) => "conflict",
                Err(Error::AccessRevoked) => "expired",
                Err(_) => "error",
            },
            Err(_) => "error",
        }
    };
    let mut reply = redirect("/profile", &[("google_link", result)])?;
    let secure = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|p| p.trim().eq_ignore_ascii_case("https"));
    add_cookie(reply.headers_mut(), binding::BROWSER, "", secure)?;
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::Claims;

    async fn setup() -> (tempfile::TempDir, Store, Claims) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("test.sqlite")).await.unwrap();
        sqlx::query("INSERT INTO users(id,email,password_hash,role) VALUES ('one','a@example.test','','user'),('two','b@example.test','','user')").execute(&store.0).await.unwrap();
        sqlx::query("INSERT INTO auth_sessions(sid,user_id,token_version,refresh_hash,refresh_expires,mfa_verified,refresh_enabled)
            SELECT 's',id,token_version,randomblob(32),unixepoch()+600,0,1 FROM users WHERE id='one'").execute(&store.0).await.unwrap();
        let version = sqlx::query_scalar("SELECT token_version FROM users WHERE id='one'")
            .fetch_one(&store.0)
            .await
            .unwrap();
        let now = jsonwebtoken::get_current_timestamp();
        let claims = Claims {
            user_id: "one".into(),
            sid: "s".into(),
            email: "a@example.test".into(),
            role: "user".into(),
            token_version: version,
            iat: now,
            nbf: now,
            exp: now + 600,
            bnd: None,
        };
        (dir, store, claims)
    }
    fn example(email: &str) -> VerifiedProfile {
        VerifiedProfile::from_userinfo(
            Provider::Google,
            "subject",
            email,
            &serde_json::json!({"picture":"unused","name":"Example"}),
        )
    }
    #[tokio::test]
    async fn single_use_link_matches_session_and_never_stores_picture() {
        let (_dir, store, claims) = setup().await;
        assert!(
            store
                .begin_google_link(&claims, "first", "browser")
                .await
                .is_ok()
        );
        assert!(
            store
                .begin_google_link(&claims, "next", "browser")
                .await
                .is_ok()
        );
        assert!(store.consume_google_link("first", "browser").await.is_err());
        assert!(
            store
                .consume_google_link("next", "different")
                .await
                .is_err()
        );
        let link = store
            .consume_google_link("next", "browser")
            .await
            .ok()
            .unwrap();
        assert!(store.consume_google_link("next", "browser").await.is_err());
        let profile = example("linked@example.test");
        assert!(
            store
                .attach_google(link, &profile, chrono_tz::UTC)
                .await
                .is_ok()
        );
        let (user, metadata): (String, String) = sqlx::query_as(
            "SELECT user_id,metadata FROM email_oauth_identities WHERE provider_type='google'",
        )
        .fetch_one(&store.0)
        .await
        .unwrap();
        assert_eq!(user, "one");
        assert!(!metadata.contains("unused"));
        assert!(
            store
                .begin_google_link(&claims, "again", "browser")
                .await
                .is_err()
        );
        let mut db = store.0.acquire().await.unwrap();
        let owner = Store::access_on(&mut db, &claims).await.ok().unwrap();
        let mut data = serde_json::json!({});
        assert!(
            binding::add_google_summary(&mut db, &owner, &mut data)
                .await
                .is_ok()
        );
        assert_eq!(data["auth_bindings"]["google"]["bound"], true);
        assert_eq!(data["auth_bindings"]["google"]["can_unbind"], false);
    }
    #[tokio::test]
    async fn other_owner_and_revoked_sessions_cannot_link() {
        let (_dir, store, claims) = setup().await;
        for email in ["b@example.test", "a@example.test"] {
            assert!(
                store
                    .begin_google_link(&claims, "flow", "browser")
                    .await
                    .is_ok()
            );
            let link = store
                .consume_google_link("flow", "browser")
                .await
                .ok()
                .unwrap();
            if email == "a@example.test" {
                sqlx::query("DELETE FROM auth_sessions")
                    .execute(&store.0)
                    .await
                    .unwrap();
            }
            assert!(
                store
                    .attach_google(link, &example(email), chrono_tz::UTC)
                    .await
                    .is_err()
            );
        }
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM email_oauth_identities")
                .fetch_one(&store.0)
                .await
                .unwrap(),
            0
        );
    }
    #[tokio::test]
    async fn matching_email_cannot_sign_into_unlinked_account() {
        let (_dir, store, _) = setup().await;
        let auth = Auth {
            store,
            mail: Default::default(),
            bcrypt_slots: std::sync::Arc::new(tokio::sync::Semaphore::new(1)),
        };
        let denied = super::super::bound_session(
            &auth,
            Provider::Google,
            &example("a@example.test"),
            chrono_tz::UTC,
        )
        .await
        .err()
        .unwrap();
        assert_eq!(denied.0, "GOOGLE_LINK_REQUIRED");
    }
}
