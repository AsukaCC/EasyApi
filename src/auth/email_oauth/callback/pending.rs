use super::{Provider, VerifiedProfile, add_cookie, auth, cookie, return_path};
use crate::auth::pending_bind::PendingKey;
use crate::{
    Store,
    auth::pending_code::{Action, ExistingAccount},
};
use axum::{
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

const SESSION: &str = "oauth_pending_session";
const BROWSER: &str = "oauth_pending_browser_session";
pub(in crate::auth) mod complete;

fn secure(headers: &HeaderMap) -> bool {
    headers
        .get("x-forwarded-proto")
        .and_then(|h| h.to_str().ok())
        .is_some_and(|s| s.trim().eq_ignore_ascii_case("https"))
}

pub(super) async fn create(
    store: &Store,
    provider: Provider,
    profile: &VerifiedProfile,
    headers: &HeaderMap,
    frontend: &str,
) -> Result<Response, auth::Error> {
    let session = auth::random_hex::<32>()?;
    let browser = auth::random_hex::<32>()?;
    let destination = frontend.split('#').next().unwrap_or(frontend);
    let location =
        axum::http::HeaderValue::from_str(destination).map_err(|_| auth::Error::Unavailable)?;
    let mut response = (
        StatusCode::FOUND,
        [
            (header::LOCATION, location),
            (
                header::PRAGMA,
                axum::http::HeaderValue::from_static("no-cache"),
            ),
        ],
    )
        .into_response();
    add_cookie(response.headers_mut(), SESSION, &session, secure(headers))?;
    add_cookie(response.headers_mut(), BROWSER, &browser, secure(headers))?;

    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    sqlx::query("DELETE FROM pending_email_registrations WHERE session_digest IN (SELECT session_digest FROM pending_email_registrations WHERE expires_at<=unixepoch() ORDER BY expires_at LIMIT 128)")
        .execute(&mut *tx).await?;
    sqlx::query("INSERT INTO pending_email_registrations(session_digest,browser_digest,provider,subject,email,metadata,redirect,frontend_callback,affiliate,promo,expires_at) VALUES(?,?,?,?,?,?,?,?,?,?,unixepoch()+900)")
        .bind(Sha256::digest(session.as_bytes()).to_vec())
        .bind(Sha256::digest(browser.as_bytes()).to_vec())
        .bind(provider.name()).bind(&profile.subject).bind(&profile.email).bind(profile.metadata.to_string())
        .bind(return_path(&cookie(headers, "email_oauth_redirect").unwrap_or_default()))
        .bind(frontend).bind(cookie(headers,"email_oauth_affiliate").unwrap_or_default())
        .bind(cookie(headers,"oauth_promo_code").unwrap_or_default()).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(response)
}

#[derive(Deserialize)]
struct AdoptionDecision {
    #[serde(rename = "adopt_display_name")]
    _display_name: Option<bool>,
    #[serde(rename = "adopt_avatar")]
    _avatar: Option<bool>,
}

#[derive(sqlx::FromRow)]
struct Pending {
    browser_digest: Vec<u8>,
    provider: String,
    subject: String,
    affiliate: String,
    promo: String,
    email: String,
    metadata: String,
    redirect: String,
    frontend_callback: String,
    existing_account: Option<String>,
    expired: bool,
    consumed: bool,
}

impl Store {
    pub(in crate::auth) async fn consume_pending_on_logout(
        &self,
        headers: &HeaderMap,
    ) -> Result<(), auth::Error> {
        let (Some(session), Some(browser)) = (cookie(headers, SESSION), cookie(headers, BROWSER))
        else {
            return Ok(());
        };
        let sql = if crate::auth::wechat_oauth::pending::token_provider(&session).is_some() {
            "UPDATE wechat_oauth_pending SET consumed_at=unixepoch() WHERE session_digest=? AND browser_digest=? AND consumed_at IS NULL AND expires_at>unixepoch()"
        } else {
            "UPDATE pending_email_registrations SET consumed_at=unixepoch() WHERE session_digest=? AND browser_digest=? AND consumed_at IS NULL AND expires_at>unixepoch()"
        };
        sqlx::query(sql)
            .bind(Sha256::digest(session.as_bytes()).to_vec())
            .bind(Sha256::digest(browser.as_bytes()).to_vec())
            .execute(&self.0)
            .await?;
        Ok(())
    }

    async fn pending_registration(
        db: &mut sqlx::SqliteConnection,
        headers: &HeaderMap,
    ) -> Result<Pending, auth::Error> {
        let key = PendingKey::from_headers(headers)?;
        Self::pending_email_by_key(db, &key).await
    }

    async fn pending_email_by_key(
        db: &mut sqlx::SqliteConnection,
        key: &PendingKey,
    ) -> Result<Pending, auth::Error> {
        let pending:Pending = sqlx::query_as("SELECT browser_digest,provider,subject,affiliate,promo,email,metadata,redirect,frontend_callback,existing_account,expires_at<=unixepoch() AS expired,consumed_at IS NOT NULL AS consumed FROM pending_email_registrations WHERE session_digest=?")
            .bind(&key.session[..]).fetch_optional(db).await?.ok_or(auth::Error::PendingMissing)?;
        if pending.consumed {
            return Err(auth::Error::PendingConsumed);
        }
        if pending.expired {
            return Err(auth::Error::PendingExpired);
        }
        if !bool::from(pending.browser_digest.ct_eq(&key.browser)) {
            return Err(auth::Error::PendingBrowser);
        }
        Ok(pending)
    }
}

pub(in crate::auth) async fn exchange(
    State(store): State<Store>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, auth::Error> {
    if !body.iter().all(u8::is_ascii_whitespace) {
        serde_json::from_slice::<Option<AdoptionDecision>>(&body)
            .map_err(|_| auth::Error::BadInput)?;
    }
    let mut tx = store.0.begin().await?;
    let pending = match Store::pending_registration(&mut tx, &headers).await {
        Ok(row) => row,
        Err(err) => {
            let mut response = err.into_response();
            for name in [SESSION, BROWSER] {
                add_cookie(response.headers_mut(), name, "", secure(&headers))?;
            }
            return Ok(response);
        }
    };
    let policy = crate::settings::effective_registration_policy(&mut tx).await?;
    tx.commit().await?;
    Ok(auth::success(pending.payload(policy.invitation_code_enabled)?).into_response())
}

impl Pending {
    fn payload(&self, invitation_required: bool) -> Result<Value, auth::Error> {
        let pending = self;
        let mut data = json!({
            "step":"choose_account_action_required", "error":"registration_completion_required",
            "choice_reason":"registration_completion_required", "adoption_required":true,
            "create_account_allowed":true, "existing_account_bindable":false,
            "force_email_on_signup":true, "invitation_required":invitation_required,
            "email":pending.email, "resolved_email":pending.email, "provider":pending.provider,
            "redirect":pending.redirect, "frontend_callback":pending.frontend_callback
        });
        let metadata: Value =
            serde_json::from_str(&pending.metadata).map_err(|_| auth::Error::Unavailable)?;
        for (field, suggested) in [
            ("display_name", "suggested_display_name"),
            ("avatar_url", "suggested_avatar_url"),
        ] {
            if let Some(value) = metadata[field].as_str().filter(|s| !s.is_empty()) {
                data[suggested] = value.into();
            }
        }
        if let Some(existing) = &self.existing_account {
            serde_json::from_str::<ExistingAccount>(existing)
                .map_err(|_| auth::Error::Unavailable)?
                .apply(&mut data);
        }
        Ok(data)
    }
}

pub(in crate::auth) async fn registration_status(
    db: &mut sqlx::SqliteConnection,
    key: &PendingKey,
) -> Result<Value, auth::Error> {
    let pending = Store::pending_email_by_key(db, key).await?;
    if pending.existing_account.is_some() {
        return Err(auth::Error::PendingInvalid);
    }
    let policy = crate::settings::effective_registration_policy(db).await?;
    let mut data = pending.payload(policy.invitation_code_enabled)?;
    data["auth_result"] = "pending_session".into();
    data["intent"] = "login".into();
    Ok(data)
}

pub(in crate::auth) async fn select_existing(
    db: &mut sqlx::SqliteConnection,
    h: &HeaderMap,
    token: &str,
    address: &str,
    wechat_only: bool,
) -> Result<Action, auth::Error> {
    let mut p = Store::pending_registration(db, h).await?;
    if p.existing_account.is_some() {
        return Err(auth::Error::PendingInvalid);
    }
    if wechat_only {
        return Err(auth::Error::PendingProviderMismatch);
    }
    let Some(existing) = ExistingAccount::find(db, address).await? else {
        return Ok(Action::Create {
            provider: p.provider,
            member_bypass: false,
        });
    };
    p.existing_account =
        Some(serde_json::to_string(&existing).map_err(|_| auth::Error::Unavailable)?);
    sqlx::query("UPDATE pending_email_registrations SET existing_account=? WHERE session_digest=?")
        .bind(&p.existing_account)
        .bind(Sha256::digest(token).to_vec())
        .execute(&mut *db)
        .await?;
    let policy = crate::settings::effective_registration_policy(db).await?;
    let mut data = p.payload(policy.invitation_code_enabled)?;
    data["auth_result"] = "pending_session".into();
    data["intent"] = "login".into();
    Ok(Action::Choose(data))
}

pub(in crate::auth) async fn bind_signup(
    db: &mut sqlx::SqliteConnection,
    h: &HeaderMap,
    token: &str,
    id: &str,
    decision: &auth::pending_signup::Adoption,
    invitation: &str,
) -> Result<String, auth::Error> {
    let p = Store::pending_registration(db, h).await?;
    if p.existing_account.is_some() {
        return Err(auth::Error::PendingInvalid);
    }
    p.attach_and_consume(db, &Sha256::digest(token), id, decision, invitation)
        .await?;
    Ok(p.promo)
}

pub(in crate::auth) async fn bind_target(
    db: &mut sqlx::SqliteConnection,
    key: &PendingKey,
    wechat_only: bool,
) -> Result<Option<String>, auth::Error> {
    let p = Store::pending_email_by_key(db, key).await?;
    if wechat_only {
        return Err(auth::Error::PendingProviderMismatch);
    }
    p.target()
}

pub(in crate::auth) async fn bind_existing(
    db: &mut sqlx::SqliteConnection,
    key: &PendingKey,
    id: &str,
    decision: &auth::pending_signup::Adoption,
) -> Result<String, auth::Error> {
    let p = Store::pending_email_by_key(db, key).await?;
    if p.target()?.is_some_and(|target| target != id) {
        return Err(auth::Error::PendingTargetMismatch);
    }
    p.attach_and_consume(db, &key.session, id, decision, "")
        .await?;
    Ok(p.provider)
}

impl Pending {
    fn target(&self) -> Result<Option<String>, auth::Error> {
        self.existing_account
            .as_deref()
            .map(serde_json::from_str::<ExistingAccount>)
            .transpose()
            .map(|e| e.map(|a| a.user_id))
            .map_err(|_| auth::Error::Unavailable)
    }

    async fn attach_and_consume(
        &self,
        db: &mut sqlx::SqliteConnection,
        digest: &[u8],
        id: &str,
        decision: &auth::pending_signup::Adoption,
        invitation: &str,
    ) -> Result<(), auth::Error> {
        let incomplete:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM installation WHERE native_dispatch=0) AND NOT EXISTS(SELECT 1 FROM legacy_email_identity_manifest WHERE oauth_source_rows IS NOT NULL)").fetch_one(&mut *db).await?;
        if incomplete {
            return Err(auth::Error::Unavailable);
        }
        let mut meta = self.claims(invitation)?;
        let (name, avatar) = decision
            .apply(
                db,
                id,
                meta["suggested_display_name"].as_str().unwrap_or_default(),
                meta["suggested_avatar_url"].as_str().unwrap_or_default(),
            )
            .await?;
        if let Some(name) = name {
            meta["display_name"] = name.into();
        }
        if let Some(url) = avatar {
            meta["avatar_url"] = url.into();
        }
        let inserted=sqlx::query("INSERT INTO email_oauth_identities(identity_id,user_id,provider_type,provider_key,provider_subject,metadata) VALUES(?1,?2,?3,?3,?4,?5) ON CONFLICT(provider_type,provider_key,provider_subject) DO UPDATE SET metadata=json_patch(email_oauth_identities.metadata,excluded.metadata) WHERE email_oauth_identities.user_id=excluded.user_id")
        .bind(uuid::Uuid::now_v7().to_string()).bind(id).bind(&self.provider).bind(&self.subject).bind(meta.to_string()).execute(&mut *db).await?;
        if inserted.rows_affected() != 1 {
            return Err(auth::Error::IdentityOwnerConflict);
        }
        let consumed=sqlx::query("UPDATE pending_email_registrations SET consumed_at=unixepoch() WHERE session_digest=? AND consumed_at IS NULL AND expires_at>unixepoch()").bind(digest).execute(db).await?;
        if consumed.rows_affected() != 1 {
            return Err(auth::Error::PendingExpired);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn callback_cookies_open_registration_for_verified_profile() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("app.sqlite")).await.unwrap();
        let profile = VerifiedProfile::from_userinfo(
            Provider::Google,
            "fixture",
            "New@example.test",
            &json!({"name":"New"}),
        );
        let response = create(
            &store,
            Provider::Google,
            &profile,
            &HeaderMap::new(),
            "/auth/oauth/callback#old",
        )
        .await
        .ok()
        .expect("create pending registration");
        assert_eq!(response.status(), 302);
        assert_eq!(response.headers()[header::LOCATION], "/auth/oauth/callback");
        let cookies = response
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .map(|h| h.to_str().unwrap().split(';').next().unwrap())
            .collect::<Vec<_>>();
        let mut headers = HeaderMap::new();
        headers.insert(header::COOKIE, cookies.join("; ").parse().unwrap());
        let response = exchange(State(store), headers, Bytes::new())
            .await
            .ok()
            .expect("exchange pending registration");
        let body = axum::body::to_bytes(response.into_body(), 8192)
            .await
            .unwrap();
        let data: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(data["data"]["email"], "new@example.test");
        assert_eq!(data["data"]["provider"], "google");
        assert_eq!(data["data"]["adoption_required"], true);
        assert_eq!(data["data"]["redirect"], "/dashboard");
    }
}
