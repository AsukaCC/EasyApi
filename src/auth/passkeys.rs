pub(super) mod assertion;
pub(super) mod login;
pub(super) mod registration;
mod repo;
mod storage;

use super::{Auth, Error, mfa, success};
use anyhow::{Context, ensure};
use axum::{
    Json,
    extract::{Path, State, rejection::JsonRejection},
    http::HeaderMap,
};
use serde::Deserialize;
use serde_json::{Value, json};

pub(crate) struct Deployment {
    core: webauthn_rs_core::WebauthnCore,
    pub(crate) rp_id: String,
    pub(crate) origins: Vec<String>,
}

impl Deployment {
    pub(crate) fn from_env() -> anyhow::Result<Option<Self>> {
        let read = |name| std::env::var(name).unwrap_or_default();
        match read("WEBAUTHN_ENABLED").to_ascii_lowercase().as_str() {
            "" | "0" | "f" | "false" => return Ok(None),
            "1" | "t" | "true" => (),
            _ => anyhow::bail!("invalid WEBAUTHN_ENABLED"),
        }
        let rp_id = read("WEBAUTHN_RP_ID").trim().to_ascii_lowercase();
        let display =
            std::env::var("WEBAUTHN_RP_DISPLAY_NAME").unwrap_or_else(|_| "EasySub2api".into());
        ensure!(!display.trim().is_empty(), "missing WebAuthn display name");
        ensure!(
            !rp_id.is_empty() && !rp_id.contains(['/', ':']),
            "invalid WebAuthn RP ID"
        );
        let mut origins = Vec::new();
        for origin in read("WEBAUTHN_RP_ORIGINS")
            .split(',')
            .map(str::trim)
            .filter(|o| !o.is_empty())
        {
            let (scheme, authority) = origin
                .split_once("://")
                .context("invalid WebAuthn origin")?;
            ensure!(
                !authority.contains(['/', '@', '?', '#']),
                "invalid WebAuthn origin"
            );
            let authority = authority
                .parse::<axum::http::uri::Authority>()
                .context("invalid WebAuthn authority")?;
            let host = authority.host().to_ascii_lowercase();
            let scheme = scheme.to_ascii_lowercase();
            ensure!(
                scheme == "https"
                    || (scheme == "http"
                        && matches!(host.as_str(), "localhost" | "127.0.0.1" | "[::1]")),
                "insecure WebAuthn origin"
            );
            ensure!(
                host == rp_id || host.ends_with(&format!(".{rp_id}")),
                "WebAuthn origin outside RP ID"
            );
            origins.push(format!(
                "{scheme}://{}",
                authority.as_str().to_ascii_lowercase()
            ));
        }
        ensure!(!origins.is_empty(), "missing WebAuthn origins");
        let urls = origins
            .iter()
            .map(|s| reqwest::Url::parse(s))
            .collect::<Result<Vec<_>, _>>()?;
        let core = webauthn_rs_core::WebauthnCore::new_unsafe_experts_only(
            display.trim(),
            &rp_id,
            urls,
            std::time::Duration::from_secs(300),
            Some(false),
            Some(false),
        );
        Ok(Some(Self {
            core,
            rp_id,
            origins,
        }))
    }
}

type Reply = Result<Json<Value>, Error>;

pub(super) async fn list(State(auth): State<Auth>, headers: HeaderMap) -> Reply {
    let mut tx = auth.store.0.begin().await?;
    let owner = auth.store.panel_owner_on(&mut tx, &headers).await?;
    auth.require_deployment()?;
    let records = auth.store.passkey_list(&mut tx, &owner).await?;
    tx.commit().await?;
    Ok(success(json!(records)))
}

impl Auth {
    fn require_deployment(&self) -> Result<(), Error> {
        self.store
            .5
            .as_ref()
            .map(|_| ())
            .ok_or(Error::PasskeyDisabled)
    }
}

fn credential_id(raw: &str) -> Result<String, Error> {
    uuid::Uuid::parse_str(raw.trim())
        .map(|id| id.to_string())
        .map_err(|_| Error::PasskeyInput("Invalid passkey ID"))
}

#[derive(Deserialize)]
pub(super) struct Rename {
    name: String,
}
#[derive(Deserialize)]
pub(super) struct Password {
    password: String,
}

pub(super) async fn rename(
    State(auth): State<Auth>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Result<Json<Rename>, JsonRejection>,
) -> Reply {
    let claims = auth.store.claims(&headers)?;
    auth.store.session_identity(&claims).await?;
    let id = credential_id(&id)?;
    let name = body.ok().map(|b| b.0.name).unwrap_or_default();
    let name: String = name.trim().chars().take(100).collect();
    if name.is_empty() {
        return Err(Error::PasskeyInput("Passkey name is required"));
    }
    auth.require_deployment()?;
    auth.store
        .change_passkey(&claims, &id, Some(&name), None)
        .await?;
    Ok(success(json!({"success":true})))
}

pub(super) async fn remove(
    State(auth): State<Auth>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Result<Json<Password>, JsonRejection>,
) -> Reply {
    let claims = auth.store.claims(&headers)?;
    let owner = auth.store.session_identity(&claims).await?;
    let id = credential_id(&id)?;
    auth.require_deployment()?;
    let password = body.ok().map(|b| b.0.password).unwrap_or_default();
    verify_password(&auth, password, &owner.password_hash).await?;
    auth.store
        .change_passkey(&claims, &id, None, Some(&owner.password_hash))
        .await?;
    Ok(success(json!({"success":true})))
}

pub(super) async fn verify_password(
    auth: &Auth,
    password: String,
    hash: &str,
) -> Result<(), Error> {
    if password.is_empty() {
        return Err(mfa::Failure::PasswordRequired.into());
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
