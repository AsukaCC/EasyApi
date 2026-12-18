use super::{Decision, Pending, attach_and_consume, load};
use crate::{
    Store,
    auth::{
        self, Auth, Error, Identity, email_oauth::callback as email, pending_bind::PendingKey,
        pending_code, register,
    },
};
use axum::{
    Extension, Json,
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Acquire, Sqlite, Transaction};

#[derive(Deserialize)]
struct Invitation {
    invitation_code: String,
    aff_code: Option<String>,
    #[serde(flatten)]
    decision: Decision,
}

enum Next {
    Status(Value),
    Register(Pending),
    Login(Pending),
}

async fn next(
    store: &Store,
    tx: &mut Transaction<'_, Sqlite>,
    key: &PendingKey,
) -> Result<Next, Error> {
    let mut p = load(store, tx, &key.session, &key.browser).await?;
    let mut data = p.payload();
    p.ensure_can_register()?;
    if data["step"].as_str().is_some_and(|s| !s.trim().is_empty()) {
        return Ok(Next::Status(p.status()));
    }
    let force:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM auth_source_default_settings WHERE name='force_email_on_third_party_signup' AND value='true')").fetch_one(&mut **tx).await?;
    let policy = crate::settings::effective_registration_policy(tx).await?;
    if force || policy.email_verify_enabled {
        let payload = data.as_object_mut().ok_or(Error::PendingInvalid)?;
        payload.insert("step".into(), "choose_account_action_required".into());
        payload.insert("adoption_required".into(), true.into());
        payload.insert("create_account_allowed".into(), true.into());
        payload.insert("force_email_on_signup".into(), force.into());
        payload.entry("choice_reason").or_insert_with(|| {
            if force {
                "force_email_on_signup".into()
            } else {
                "email_verification_required".into()
            }
        });
        for name in ["email", "resolved_email"] {
            payload
                .entry(name)
                .or_insert_with(|| p.profile.email().into());
        }
        p.completion_response = Some(std::mem::take(payload));
        p.save(store, tx, &key.session).await?;
        return Ok(Next::Status(p.status()));
    }
    if auth::repo::backend_restricts(tx, "user").await? {
        return Err(Error::BackendRegistration);
    }
    let address = p.profile.email();
    if p.profile.username().trim().is_empty()
        || p.profile.subject().trim().is_empty()
        || !address.ends_with(&format!("@{}-connect.invalid", p.profile.provider()))
        || address.len() > 255
        || !email_address::EmailAddress::is_valid(address)
    {
        return Err(Error::PendingInvalid);
    }
    let existing = pending_code::ExistingAccount::find(tx, address).await?;
    let matches = p.profile.matches(store, tx).await?;
    if let Some(owner) = matches.owner()? {
        matches.check_target(owner)?;
        if existing.is_some_and(|e| e.user_id != owner) {
            return Err(Error::IdentityOwnerConflict);
        }
        p.target = Some(owner.into());
        p.completion_response = None;
        p.save(store, tx, &key.session).await?;
        return Ok(Next::Login(p));
    }
    if existing.is_some() {
        return Err(Error::IdentityOwnerConflict);
    }
    if !policy.registration_enabled && !p.member_bypass(store, tx).await? {
        return Err(Error::RegistrationDisabled);
    }
    Ok(Next::Register(p))
}

pub(in crate::auth) async fn handle(
    State(auth): State<Auth>,
    Extension(zone): Extension<chrono_tz::Tz>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, Error> {
    let Ok(input) = serde_json::from_slice::<Invitation>(&body) else {
        return Ok(invalid_request());
    };
    if input.invitation_code.is_empty() {
        return Ok(invalid_request());
    }
    let key = match PendingKey::from_headers(&headers) {
        Ok(k) => k,
        Err(e) => return pending_code::failure(&headers, e),
    };
    let store = &auth.store;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    if key.connect_provider().is_none() {
        let status = email::pending::registration_status(&mut tx, &key).await;
        return match status {
            Ok(data) => Ok(Json(data).into_response()),
            Err(e) => pending_code::failure(&headers, e),
        };
    }
    // The current callback opens the chooser. A pre-choice session can still need an actual signup.
    // Hash outside the write transaction and re-read the pending session and policy afterwards.
    let mut password_hash = None;
    let (p, hash) = loop {
        match next(store, &mut tx, &key).await {
            Ok(Next::Status(data)) => {
                tx.commit().await?;
                return Ok(Json(data).into_response());
            }
            Ok(Next::Login(p)) => {
                let (data, _) =
                    super::redeem_loaded(&auth, tx, &key.session, p, &input.decision, zone).await?;
                if data["requires_2fa"] == true {
                    return pending_code::clear(&headers, auth::success(data).into_response());
                }
                let mut pair = json!({});
                for field in ["access_token", "refresh_token", "expires_in", "token_type"] {
                    pair[field] = data.get(field).ok_or(Error::Unavailable)?.clone();
                }
                return pending_code::clear(&headers, Json(pair).into_response());
            }
            Ok(Next::Register(p)) => {
                if let Some(hash) = password_hash {
                    break (p, hash);
                }
                tx.commit().await?;
                password_hash =
                    Some(register::hash_password(&auth, auth::random_hex::<32>()?).await?);
                tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
            }
            Err(e) => return pending_code::failure(&headers, e),
        }
    };
    let (id, defaults) =
        Store::insert_synthetic_signup(&mut tx, p.profile.email(), &hash, p.profile.provider())
            .await?;
    let username: String = p.profile.username().trim().chars().take(100).collect();
    sqlx::query("UPDATE users SET username=? WHERE id=?")
        .bind(username)
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    Store::commit_signup_invitation(
        tx.begin().await?,
        &id,
        input.aff_code.as_deref().unwrap_or_default(),
        &input.invitation_code,
    )
    .await
    .map_err(crate::SignupCreationError::Invitation)?;
    attach_and_consume(store, &mut tx, &key.session, &p, &id, &input.decision).await?;
    if let super::ProviderProfile::Dingtalk(d) = &p.profile {
        store.enqueue_dingtalk_sync(&mut tx, &id, d, true).await;
    }
    let user: Identity = sqlx::query_as("SELECT * FROM users WHERE id=?")
        .bind(&id)
        .fetch_one(&mut *tx)
        .await?;
    let pair = email::insert_session(&auth, &mut tx, &user).await?;
    tx.commit().await?;
    register::finish_grants(store, &id, &defaults, Some(&p.promo), zone).await;
    pending_code::clear(&headers, Json(pair).into_response())
}

fn invalid_request() -> Response {
    let body =
        json!({"error":"INVALID_REQUEST","message":"a non-empty invitation_code is required"});
    (StatusCode::BAD_REQUEST, Json(body)).into_response()
}
