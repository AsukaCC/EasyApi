use super::{Auth, Error, Password, Reply, success, verify_password};
use crate::{
    Store,
    auth::{Claims, Identity, repo::backend_restricts},
};
use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
    http::HeaderMap,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;
use webauthn_rs_core::proto::{
    Credential, RegisterPublicKeyCredential, RegistrationState, RequestRegistrationExtensions,
    UserVerificationPolicy,
};
use zeroize::Zeroizing;

impl Store {
    async fn registration_user(
        &self,
        db: &mut SqliteConnection,
        claims: &Claims,
    ) -> Result<Identity, Error> {
        let user = Self::access_on(db, claims).await?;
        if backend_restricts(db, &user.role).await? {
            return Err(Error::BackendSelfService);
        }
        if self.5.is_none()
            || !sqlx::query_scalar::<_, bool>(
                "SELECT coalesce(passkey_enabled,1) FROM panel_settings WHERE singleton=1",
            )
            .fetch_one(db)
            .await?
        {
            return Err(Error::PasskeyDisabled);
        }
        Ok(user)
    }

    async fn start_registration(&self, claims: &Claims, hash: &str) -> Result<Value, Error> {
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let user = self.registration_user(&mut tx, claims).await?;
        if user.password_hash != hash {
            return Err(Error::PasswordIncorrect);
        }
        let handle = self.registration_handle(&mut tx, &user.id).await?;
        let exclusions = self.registration_exclusions(&mut tx, &user.id).await?;
        let display = user.username.trim();
        let core = &self.5.as_ref().ok_or(Error::PasskeyDisabled)?.core;
        let builder = core
            .new_challenge_register_builder(
                &handle,
                &user.email,
                if display.is_empty() {
                    &user.email
                } else {
                    display
                },
            )
            .map_err(|_| Error::Unavailable)?
            .require_resident_key(true)
            .user_verification_policy(UserVerificationPolicy::Required)
            .exclude_credentials((!exclusions.is_empty()).then_some(exclusions))
            .extensions(Some(RequestRegistrationExtensions {
                cred_props: Some(true),
                ..Default::default()
            }));
        let (options, state) = core
            .generate_challenge_register(builder)
            .map_err(|_| Error::Unavailable)?;
        let mut random = [0; 32];
        getrandom::fill(&mut random).map_err(|_| Error::Unavailable)?;
        let token = URL_SAFE_NO_PAD.encode(random);
        let digest = Sha256::digest(token.as_bytes());
        let aad = format!("registration:{}:{}", user.id, hex::encode(digest));
        let raw = Zeroizing::new(serde_json::to_vec(&state).map_err(|_| Error::Unavailable)?);
        sqlx::query("DELETE FROM passkey_registrations WHERE expires<=unixepoch()")
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT INTO passkey_registrations(digest,user_id,envelope) VALUES(?,?,?)")
            .bind(digest.as_slice())
            .bind(user.id)
            .bind(self.archive_seal(&aad, &raw)?)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(json!({"options":options,"session_token":token}))
    }

    async fn consume_registration(
        &self,
        claims: &Claims,
        token: &str,
    ) -> Result<RegistrationState, Error> {
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let user = self.registration_user(&mut tx, claims).await?;
        let token = token.trim();
        if token.is_empty() || token.len() > 128 {
            return Err(Error::PasskeySession);
        }
        let digest = Sha256::digest(token.as_bytes());
        let stored:Option<(String,Vec<u8>,bool)>=sqlx::query_as("DELETE FROM passkey_registrations WHERE digest=? RETURNING user_id,envelope,expires>unixepoch()")
            .bind(digest.as_slice()).fetch_optional(&mut *tx).await?;
        tx.commit().await?;
        let (owner, blob, _) = stored
            .filter(|(id, _, live)| *live && *id == user.id)
            .ok_or(Error::PasskeySession)?;
        let raw = self.archive_open(
            &format!("registration:{owner}:{}", hex::encode(digest)),
            &blob,
        )?;
        serde_json::from_slice(&raw).map_err(|_| Error::PasskeySession)
    }

    async fn save_registration(
        &self,
        claims: &Claims,
        name: &str,
        key: &Credential,
    ) -> Result<Value, Error> {
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let user = self.registration_user(&mut tx, claims).await?;
        let lookup = self.passkey_lookup("credential", &key.cred_id);
        let duplicate:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM legacy_passkey_archive c LEFT JOIN passkey_management p ON p.id=c.id WHERE c.kind='credential' AND c.lookup=? AND coalesce(p.revoked,0)=0)")
            .bind(&lookup).fetch_one(&mut *tx).await?;
        if duplicate {
            return Err(Error::PasskeyExists);
        }
        let id = uuid::Uuid::now_v7().to_string();
        let raw = Zeroizing::new(serde_json::to_vec(key).map_err(|_| Error::Unavailable)?);
        let blob = self.archive_seal(&format!("native:credential:{}:{id}", user.id), &raw)?;
        let name: String = name.trim().chars().take(100).collect();
        let name = if name.is_empty() { "Passkey" } else { &name };
        let created:String=sqlx::query_scalar("INSERT INTO passkey_credentials(id,user_id,lookup,name,envelope,backup) VALUES(?,?,?,?,?,?) ON CONFLICT(lookup) DO NOTHING RETURNING created_at")
            .bind(&id).bind(user.id).bind(lookup).bind(name).bind(blob).bind(key.backup_state).fetch_optional(&mut *tx).await?.ok_or(Error::PasskeyExists)?;
        tx.commit().await?;
        Ok(json!({"id":id,"name":name,"backup":key.backup_state,"created_at":created}))
    }
}

pub(in crate::auth) async fn begin(
    State(auth): State<Auth>,
    headers: HeaderMap,
    body: Result<Json<Password>, JsonRejection>,
) -> Reply {
    let claims = auth.store.claims(&headers)?;
    let user = auth
        .store
        .registration_user(&mut *auth.store.0.acquire().await?, &claims)
        .await?;
    verify_password(
        &auth,
        body.ok().map(|p| p.0.password).unwrap_or_default(),
        &user.password_hash,
    )
    .await?;
    Ok(success(
        auth.store
            .start_registration(&claims, &user.password_hash)
            .await?,
    ))
}

#[derive(Deserialize)]
pub(in crate::auth) struct Finish {
    session_token: String,
    name: Option<String>,
    credential: Value,
}

pub(in crate::auth) async fn finish(
    State(auth): State<Auth>,
    headers: HeaderMap,
    body: Result<Json<Finish>, JsonRejection>,
) -> Reply {
    let claims = auth.store.claims(&headers)?;
    auth.store
        .registration_user(&mut *auth.store.0.acquire().await?, &claims)
        .await?;
    let req = body
        .map_err(|_| Error::PasskeyInput("Invalid passkey response"))?
        .0;
    if req.session_token.is_empty() {
        return Err(Error::PasskeyInput("Invalid passkey response"));
    }
    let state = auth
        .store
        .consume_registration(&claims, &req.session_token)
        .await?;
    let response: RegisterPublicKeyCredential =
        serde_json::from_value(req.credential).map_err(|_| Error::PasskeyVerification)?;
    if response.type_ != "public-key"
        || response.id.is_empty()
        || URL_SAFE_NO_PAD.decode(&response.id).is_err()
    {
        return Err(Error::PasskeyVerification);
    }
    let deployment = auth.store.5.clone().ok_or(Error::PasskeyDisabled)?;
    let key = tokio::task::spawn_blocking(move || {
        deployment.core.register_credential(&response, &state, None)
    })
    .await
    .map_err(|_| Error::Unavailable)?
    .map_err(|_| Error::PasskeyVerification)?;
    Ok(success(
        auth.store
            .save_registration(&claims, req.name.as_deref().unwrap_or_default(), &key)
            .await?,
    ))
}
