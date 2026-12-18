use super::{BROWSER, Pending, Provider, SESSION, Store, add_cookie, auth, cookie, secure};
use axum::{
    Extension, Json,
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::Acquire;

#[derive(Deserialize)]
struct Input {
    password: String,
    invitation_code: Option<String>,
    aff_code: Option<String>,
}

fn clear(mut response: Response, headers: &HeaderMap) -> Result<Response, auth::Error> {
    for name in [SESSION, BROWSER] {
        add_cookie(response.headers_mut(), name, "", secure(headers))?;
    }
    Ok(response)
}

impl auth::Auth {
    async fn register_pending(
        &self,
        headers: &HeaderMap,
        provider: Provider,
        hash: &str,
        invitation: &str,
        affiliate: &str,
    ) -> Result<(Value, String, crate::EmailSignupDefaults, String), auth::Error> {
        let mut tx = self.store.0.begin_with("BEGIN IMMEDIATE").await?;
        let pending = Store::pending_registration(&mut tx, headers).await?;
        if pending.existing_account.is_some() {
            return Err(auth::Error::PendingInvalid);
        }
        if pending.provider != provider.name() {
            return Err(auth::Error::BadInput);
        }
        if auth::repo::backend_restricts(&mut tx, "user").await? {
            return Err(auth::Error::BackendRegistration);
        }
        let policy = crate::settings::effective_registration_policy(&mut tx).await?;
        if !policy.registration_enabled {
            return Err(auth::Error::RegistrationDisabled);
        }
        if policy.invitation_code_enabled && invitation.is_empty() {
            return Err(auth::Error::Registration(
                auth::register::Failure::InvitationRequired,
            ));
        }
        let owner =
            super::super::resolve_owner(&mut tx, provider, &pending.subject, &pending.email)
                .await
                .map_err(|_| auth::Error::Unavailable)?;
        if owner.is_some() {
            return Err(auth::Error::SignupEmail(crate::SignupEmailError::Exists));
        }
        let (id, defaults) =
            Store::insert_signup_user(&mut tx, &pending.email, hash, true, provider.name()).await?;
        let affiliate = if affiliate.is_empty() {
            &pending.affiliate
        } else {
            affiliate
        };
        Store::commit_signup_invitation(tx.begin().await?, &id, affiliate, invitation)
            .await
            .map_err(crate::SignupCreationError::Invitation)?;
        let metadata = pending.claims(invitation)?;
        sqlx::query("INSERT INTO email_oauth_identities(identity_id,user_id,provider_type,provider_key,provider_subject,metadata) VALUES(?1,?2,?3,?3,?4,?5)")
            .bind(uuid::Uuid::now_v7().to_string()).bind(&id).bind(provider.name()).bind(&pending.subject).bind(metadata.to_string()).execute(&mut *tx).await?;
        let user = sqlx::query_as("SELECT * FROM users WHERE id=?")
            .bind(&id)
            .fetch_one(&mut *tx)
            .await?;
        let pair = super::super::insert_session(self, &mut tx, &user).await?;
        let session = cookie(headers, SESSION).ok_or(auth::Error::PendingMissing)?;
        sqlx::query_scalar::<_,i64>("UPDATE pending_email_registrations SET consumed_at=unixepoch() WHERE session_digest=? AND consumed_at IS NULL AND expires_at>unixepoch() RETURNING consumed_at")
            .bind(Sha256::digest(session.as_bytes()).to_vec()).fetch_optional(&mut *tx).await?.ok_or(auth::Error::PendingExpired)?;
        tx.commit().await?;
        Ok((pair, id, defaults, pending.promo))
    }
}

impl Pending {
    pub(super) fn claims(&self, invitation: &str) -> Result<Value, auth::Error> {
        let mut metadata: Value =
            serde_json::from_str(&self.metadata).map_err(|_| auth::Error::Unavailable)?;
        for (key, value) in [
            ("provider", self.provider.as_str()),
            ("provider_key", &self.provider),
            ("provider_subject", &self.subject),
            ("aff_code", &self.affiliate),
            ("invitation_code", invitation),
        ] {
            if !value.is_empty() {
                metadata[key] = value.into();
            }
        }
        for (source, target) in [
            ("display_name", "suggested_display_name"),
            ("avatar_url", "suggested_avatar_url"),
        ] {
            if metadata[source].is_string() {
                metadata[target] = metadata[source].clone();
            }
        }
        Ok(metadata)
    }
}

pub(in crate::auth) async fn handle(
    State(auth): State<auth::Auth>,
    Extension(provider): Extension<Provider>,
    Extension(zone): Extension<chrono_tz::Tz>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, auth::Error> {
    let input: Input = serde_json::from_slice(&body).map_err(|_| auth::Error::BadInput)?;
    if input.password.chars().count() < 6 {
        return Err(auth::Error::BadInput);
    }
    let pending = Store::pending_registration(&mut *auth.store.0.acquire().await?, &headers).await;
    match pending {
        Err(e) => return clear(e.into_response(), &headers),
        Ok(row) if row.existing_account.is_some() => return Err(auth::Error::PendingInvalid),
        Ok(row) if row.provider != provider.name() => {
            return Ok((
                StatusCode::BAD_REQUEST,
                Json(json!({"code":400,"message":"Pending oauth session provider mismatch"})),
            )
                .into_response());
        }
        Ok(row) if row.email.len() > 255 || !email_address::EmailAddress::is_valid(&row.email) => {
            return Err(auth::Error::Registration(
                auth::register::Failure::CodeRequired,
            ));
        }
        _ => {}
    }
    auth.store.backend_registration_guard().await?;
    if input.password.trim().is_empty() {
        return Ok((
            StatusCode::BAD_REQUEST,
            Json(json!({"code":400,"reason":"PASSWORD_REQUIRED","message":"password is required"})),
        )
            .into_response());
    }
    let hash = auth::register::hash_password(&auth, input.password).await?;
    let result = auth
        .register_pending(
            &headers,
            provider,
            &hash,
            input.invitation_code.as_deref().unwrap_or_default().trim(),
            input.aff_code.as_deref().unwrap_or_default().trim(),
        )
        .await;
    let (pair, id, defaults, promo) = match result {
        Err(
            e @ (auth::Error::PendingConsumed
            | auth::Error::PendingExpired
            | auth::Error::PendingMissing
            | auth::Error::PendingBrowser),
        ) => return clear(e.into_response(), &headers),
        other => other?,
    };
    auth::register::finish_grants(&auth.store, &id, &defaults, Some(&promo), zone).await;
    clear(Json(pair).into_response(), &headers)
}
