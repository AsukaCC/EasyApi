pub(in crate::auth) mod complete;
mod provider;
use super::{add_cookie, callback::Profile, secure};
use crate::auth::pending_bind::PendingKey;
use crate::auth::pending_code::{Action, ExistingAccount};
use crate::{
    Store,
    auth::{
        self, Auth, Error, Identity,
        email_oauth::{
            callback::{self as email, cookie},
            first_bind,
        },
    },
};
use axum::{
    Extension,
    body::Bytes,
    extract::State,
    http::HeaderMap,
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use provider::{Owners, ProviderProfile};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Sqlite, SqliteConnection, Transaction};

#[derive(Serialize, Deserialize)]
struct BindProof {
    user_id: String,
    sid: String,
    token_version: i64,
    expires_at: u64,
}
impl BindProof {
    async fn verify(&self, db: &mut SqliteConnection) -> Result<String, Error> {
        if self.expires_at <= jsonwebtoken::get_current_timestamp() {
            return Err(Error::BindAuthRequired);
        }
        sqlx::query_scalar("SELECT u.id FROM users u JOIN auth_sessions s ON s.user_id=u.id AND s.token_version=u.token_version
            WHERE u.id=? AND u.token_version=? AND s.sid=? AND s.refresh_expires>unixepoch() AND u.status='active'
            AND u.deleted_at IS NULL AND s.mfa_verified=u.totp_enabled")
            .bind(&self.user_id).bind(self.token_version).bind(&self.sid).fetch_optional(db).await?.ok_or(Error::BindAuthRequired)
    }
}

#[derive(Serialize, Deserialize)]
struct Pending {
    intent: String,
    profile: ProviderProfile,
    #[serde(default)]
    compat_target: Option<String>,
    target: Option<String>,
    bind: Option<BindProof>,
    redirect: String,
    promo: String,
    force_email: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    existing_account: Option<ExistingAccount>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    completion_response: Option<serde_json::Map<String, Value>>,
}
use crate::auth::pending_signup::Adoption as Decision;

pub(super) async fn create(
    store: &Store,
    h: &HeaderMap,
    state: &str,
    browser: &str,
    intent: &str,
    redirect: String,
    profile: Profile,
) -> Result<String, Error> {
    let request = Authorization {
        h,
        state,
        browser,
        intent,
        redirect,
    };
    create_profile(store, request, ProviderProfile::Wechat(profile), false).await
}

pub(in crate::auth) struct Authorization<'a> {
    pub h: &'a HeaderMap,
    pub state: &'a str,
    pub browser: &'a str,
    pub intent: &'a str,
    pub redirect: String,
}
pub(in crate::auth) async fn create_oidc(
    store: &Store,
    request: Authorization<'_>,
    profile: crate::auth::oidc::provider::Profile,
    require_verified: bool,
) -> Result<String, Error> {
    create_profile(
        store,
        request,
        ProviderProfile::Oidc(profile),
        require_verified,
    )
    .await
}

pub(in crate::auth) async fn create_dingtalk(
    store: &Store,
    request: Authorization<'_>,
    profile: crate::auth::dingtalk::Profile,
) -> Result<String, Error> {
    create_profile(store, request, ProviderProfile::Dingtalk(profile), false).await
}

pub(in crate::auth) fn token_provider(token: &str) -> Option<&'static str> {
    match token.split_once('.')?.0 {
        "wx" => Some("wechat"),
        "oidc" => Some("oidc"),
        "dt" => Some("dingtalk"),
        _ => None,
    }
}
async fn create_profile(
    store: &Store,
    request: Authorization<'_>,
    profile: ProviderProfile,
    require_verified: bool,
) -> Result<String, Error> {
    let Authorization {
        h,
        state,
        browser,
        intent,
        redirect,
    } = request;
    let provider = profile.provider();
    let prefix = match &profile {
        ProviderProfile::Wechat(_) => "wx",
        ProviderProfile::Oidc(_) => "oidc",
        ProviderProfile::Dingtalk(_) => "dt",
    };
    let token = format!("{prefix}.{}", auth::random_hex::<32>()?);
    let bind = if intent == "bind_current_user" {
        let raw =
            cookie(h, &format!("{provider}_oauth_bind_user")).ok_or(Error::BindAuthRequired)?;
        let blob = URL_SAFE_NO_PAD
            .decode(raw)
            .map_err(|_| Error::BindAuthRequired)?;
        let data = store
            .archive_open(&format!("{provider}/oauth/bind/{state}/{browser}"), &blob)
            .map_err(|_| Error::BindAuthRequired)?;
        Some(serde_json::from_slice::<BindProof>(&data).map_err(|_| Error::BindAuthRequired)?)
    } else {
        None
    };
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let matches = profile.matches(store, &mut tx).await?;
    let owned = matches.owner()?;
    let target = if let Some(b) = &bind {
        let id = b.verify(&mut tx).await?;
        matches.check_target(&id)?;
        Some(id)
    } else if let Some(owner) = owned {
        if provider == "wechat" {
            profile
                .write(store, &mut tx, &matches, owner, None, None)
                .await?;
        }
        if let ProviderProfile::Dingtalk(p) = &profile {
            store.enqueue_dingtalk_sync(&mut tx, owner, p, false).await;
        }
        Some(owner.into())
    } else {
        None
    };
    let intent = if target.is_none()
        || !matches!(intent, "adopt_existing_user_by_email" | "bind_current_user")
    {
        "login"
    } else {
        intent
    };
    let force_email:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM auth_source_default_settings WHERE name='force_email_on_third_party_signup' AND value='true')").fetch_one(&mut *tx).await?;
    let mut compat_target = None;
    let mut completion_response = None;
    if let ProviderProfile::Oidc(p) = &profile
        && target.is_none()
    {
        if require_verified && !p.email_verified {
            return Err(Error::OidcEmailUnverified);
        }
        let compat = crate::user_directory::normalized(&p.compat_email);
        let candidate = if crate::user_directory::bindable(&compat) {
            ExistingAccount::find(&mut tx, &compat).await?
        } else {
            None
        };
        let mut choice = json!({"step":"choose_account_action_required","email":p.email,"resolved_email":p.email,"adoption_required":true,
            "existing_account_email":"","existing_account_bindable":false,"create_account_allowed":true,"force_email_on_signup":force_email,
            "choice_reason":if force_email {"force_email_on_signup"} else {"third_party_signup"}});
        if !p.compat_email.is_empty() {
            choice["compat_email"] = p.compat_email.clone().into();
        }
        if let Some(c) = candidate {
            choice["email"] = c.email.clone().into();
            choice["existing_account_email"] = c.email.into();
            choice["existing_account_bindable"] = true.into();
            choice["choice_reason"] = "compat_email_match".into();
            compat_target = Some(c.user_id);
        }
        completion_response = choice.as_object().cloned();
    }
    if let ProviderProfile::Dingtalk(p) = &profile
        && target.is_none()
    {
        let policy = crate::settings::effective_registration_policy(&mut tx).await?;
        let blocked = !policy.registration_enabled
            && !store
                .dingtalk_member_signup_allowed(&mut tx, &p.member_app, &p.corp_user_id)
                .await?;
        let mut choice = if !p.require_email {
            json!({"synthetic_email":p.resolved_email})
        } else if p.email.is_empty() {
            json!({"step":"email_completion","requires_email_completion":true})
        } else {
            let addr = crate::user_directory::normalized(&p.email);
            let mut data = json!({"step":"choose_account_action_required","adoption_required":true,"email":p.email,
                "resolved_email":p.email,"compat_email":p.email,"existing_account_email":"","existing_account_bindable":false,
                "create_account_allowed":!blocked,"force_email_on_signup":force_email,"choice_reason":if force_email{"force_email_on_signup"}else{"third_party_signup"}});
            if crate::user_directory::bindable(&addr)
                && let Some(existing) = ExistingAccount::find(&mut tx, &addr).await?
            {
                data["email"] = existing.email.clone().into();
                data["existing_account_email"] = existing.email.into();
                data["existing_account_bindable"] = true.into();
                data["choice_reason"] = "compat_email_match".into();
                compat_target = Some(existing.user_id);
            }
            data
        };
        if blocked {
            if !p.require_email || p.email.is_empty() {
                choice = json!({})
            } else {
                choice["choice_reason"] = "signup_blocked_redirect_to_bind".into()
            }
            choice["step"] = "bind_login_required".into();
            choice["create_account_allowed"] = false.into();
            choice["existing_account_bindable"] = true.into();
        }
        completion_response = choice.as_object().cloned();
    }
    let pending = Pending {
        intent: intent.into(),
        profile,
        target,
        bind,
        redirect,
        force_email,
        existing_account: None,
        completion_response,
        compat_target,
        promo: cookie(h, "oauth_promo_code").unwrap_or_default(),
    };
    let digest = Sha256::digest(&token);
    let envelope = store.archive_seal(
        &format!("wechat/pending/{}", hex::encode(digest)),
        &serde_json::to_vec(&pending).map_err(|_| Error::Unavailable)?,
    )?;
    sqlx::query("DELETE FROM wechat_oauth_pending WHERE session_digest IN (SELECT session_digest FROM wechat_oauth_pending WHERE expires_at<=unixepoch() ORDER BY expires_at LIMIT 128)").execute(&mut *tx).await?;
    sqlx::query("INSERT INTO wechat_oauth_pending(session_digest,browser_digest,envelope,expires_at) VALUES(?,?,?,unixepoch()+900)")
        .bind(digest.to_vec()).bind(Sha256::digest(browser).to_vec()).bind(envelope).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(token)
}

fn opened(store: &Store, digest: &str, blob: &[u8]) -> Result<Pending, Error> {
    serde_json::from_slice(&store.archive_open(&format!("wechat/pending/{digest}"), blob)?)
        .map_err(|_| Error::Unavailable)
}

pub(in crate::auth) async fn exchange(
    State(auth): State<Auth>,
    Extension(zone): Extension<chrono_tz::Tz>,
    h: HeaderMap,
    body: Bytes,
) -> Result<Response, Error> {
    let token = cookie(&h, "oauth_pending_session").unwrap_or_default();
    if token_provider(&token).is_none() {
        return email::pending::exchange(State(auth.store), h, body).await;
    }
    let decision = if body.iter().all(u8::is_ascii_whitespace) {
        Decision::default()
    } else {
        serde_json::from_slice::<Option<Decision>>(&body)
            .map_err(|_| Error::BadInput)?
            .unwrap_or_default()
    };
    let browser = cookie(&h, "oauth_pending_browser_session").unwrap_or_default();
    let result = redeem(&auth, &token, &browser, &decision, zone).await;
    let (mut response, clear) = match result {
        Ok((data, clear)) => (auth::success(data).into_response(), clear),
        Err(e) => (e.into_response(), true),
    };
    if clear {
        for name in ["oauth_pending_session", "oauth_pending_browser_session"] {
            add_cookie(response.headers_mut(), name, "", secure(&h))?
        }
    }
    Ok(response)
}

async fn load(
    store: &Store,
    db: &mut SqliteConnection,
    digest: &[u8],
    browser_digest: &[u8],
) -> Result<Pending, Error> {
    let (valid_browser,expired,consumed,blob):(bool,bool,bool,Vec<u8>)=sqlx::query_as(
        "SELECT browser_digest=?,expires_at<=unixepoch(),consumed_at IS NOT NULL,envelope FROM wechat_oauth_pending WHERE session_digest=?")
        .bind(browser_digest).bind(digest.to_vec()).fetch_optional(db).await?.ok_or(Error::PendingMissing)?;
    if !valid_browser {
        return Err(Error::PendingBrowser);
    }
    if consumed {
        return Err(Error::PendingConsumed);
    }
    if expired {
        return Err(Error::PendingExpired);
    }
    opened(store, &hex::encode(digest), &blob)
}

impl Pending {
    fn payload(&self) -> Value {
        let p = self;
        let mut data = self
            .completion_response
            .clone()
            .map(Value::Object)
            .unwrap_or_else(|| json!({}));
        for field in ["access_token", "refresh_token", "expires_in", "token_type"] {
            data.as_object_mut()
                .expect("completion object")
                .remove(field);
        }
        data["redirect"] = json!(p.redirect);
        let profile = &p.profile;
        for (field, value) in [
            ("suggested_display_name", profile.display()),
            ("suggested_avatar_url", profile.avatar()),
        ] {
            if !value.is_empty() {
                data[field] = value.into();
                data["adoption_required"] = true.into();
            }
        }
        if self.target.is_none() && self.completion_response.is_none() {
            let choice = json!({"step":"choose_account_action_required","adoption_required":true,"email":profile.email(),"resolved_email":profile.email(),
            "existing_account_email":"","existing_account_bindable":false,"create_account_allowed":true,"force_email_on_signup":p.force_email,
            "choice_reason":if p.force_email{"force_email_on_signup"}else{"third_party_signup"}});
            data.as_object_mut()
                .unwrap()
                .extend(choice.as_object().unwrap().clone());
        }
        if matches!(
            data["step"].as_str(),
            Some(
                "choice"
                    | "choose_account_action"
                    | "choose_account"
                    | "choose"
                    | "email_required"
                    | "choose_account_action_required"
            )
        ) {
            data["step"] = "choose_account_action_required".into();
            data["adoption_required"] = true.into();
        }
        if let Some(existing) = &self.existing_account {
            existing.apply(&mut data);
        }
        data
    }
}

pub(in crate::auth) async fn select_existing(
    store: &Store,
    db: &mut SqliteConnection,
    h: &HeaderMap,
    token: &str,
    address: &str,
) -> Result<Action, Error> {
    let digest = Sha256::digest(token);
    let browser = cookie(h, "oauth_pending_browser_session").unwrap_or_default();
    let mut p = load(store, db, &digest, &Sha256::digest(browser)).await?;
    p.ensure_can_register()?;
    let Some(existing) = ExistingAccount::find(db, address).await? else {
        return Ok(Action::Create {
            provider: p.profile.provider().into(),
            member_bypass: p.member_bypass(store, db).await?,
        });
    };
    p.existing_account = Some(existing);
    p.save(store, db, &digest).await?;
    Ok(Action::Choose(p.status()))
}

impl Pending {
    async fn member_bypass(&self, store: &Store, db: &mut SqliteConnection) -> Result<bool, Error> {
        if let ProviderProfile::Dingtalk(p) = &self.profile {
            store
                .dingtalk_member_signup_allowed(db, &p.member_app, &p.corp_user_id)
                .await
        } else {
            Ok(false)
        }
    }
    fn ensure_can_register(&self) -> Result<(), Error> {
        let bind_required = self
            .completion_response
            .as_ref()
            .and_then(|p| p.get("step"))
            .and_then(Value::as_str)
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("bind_login_required"));
        if self.intent != "login"
            || self.target.is_some()
            || self.existing_account.is_some()
            || self.compat_target.is_some()
            || bind_required
        {
            return Err(Error::PendingInvalid);
        }
        Ok(())
    }

    fn status(&self) -> Value {
        let mut data = self.payload();
        if self.existing_account.is_none() {
            data["email"] = self.profile.email().into();
        }
        data["auth_result"] = "pending_session".into();
        data["provider"] = self.profile.provider().into();
        data["intent"] = self.intent.clone().into();
        data
    }

    async fn save(
        &self,
        store: &Store,
        db: &mut SqliteConnection,
        digest: &[u8],
    ) -> Result<(), Error> {
        let blob = store.archive_seal(
            &format!("wechat/pending/{}", hex::encode(digest)),
            &serde_json::to_vec(self).map_err(|_| Error::Unavailable)?,
        )?;
        sqlx::query("UPDATE wechat_oauth_pending SET envelope=? WHERE session_digest=?")
            .bind(blob)
            .bind(digest.to_vec())
            .execute(db)
            .await?;
        Ok(())
    }
}

async fn redeem(
    auth: &Auth,
    token: &str,
    browser: &str,
    decision: &Decision,
    zone: chrono_tz::Tz,
) -> Result<(Value, bool), Error> {
    let store = &auth.store;
    let digest = Sha256::digest(token);
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let p = load(store, &mut tx, &digest, &Sha256::digest(browser)).await?;
    redeem_loaded(auth, tx, &digest, p, decision, zone).await
}

async fn redeem_loaded(
    auth: &Auth,
    mut tx: Transaction<'_, Sqlite>,
    digest: &[u8],
    p: Pending,
    decision: &Decision,
    zone: chrono_tz::Tz,
) -> Result<(Value, bool), Error> {
    let store = &auth.store;
    let profile = &p.profile;
    let mut data = p.payload();
    if p.intent == "login"
        && (p.existing_account.is_some()
            || data["step"]
                .as_str()
                .is_some_and(|step| !step.trim().is_empty())
            || data["error"] == "invitation_required")
    {
        tx.commit().await?;
        return Ok((data, false));
    }
    let Some(id) = &p.target else {
        tx.commit().await?;
        return Ok((data, false));
    };
    let user: Identity = sqlx::query_as("SELECT * FROM users WHERE id=? AND deleted_at IS NULL")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Error::Inactive)?;
    user.eligible()?;
    let matches = profile.matches(store, &mut tx).await?;
    let owner = matches.owner()?;
    let login = p.intent == "login";
    if login {
        if owner != Some(id.as_str()) {
            return Err(Error::IdentityOwnerConflict);
        }
        if auth::repo::backend_restricts(&mut tx, &user.role).await? {
            return Err(Error::BackendLogin);
        }
        data.as_object_mut().unwrap().remove("adoption_required");
    } else if let Some(proof) = &p.bind {
        if proof.verify(&mut tx).await? != *id {
            return Err(Error::IdentityOwnerConflict);
        }
        matches.check_target(id)?;
        if data["adoption_required"] == true
            && decision.adopt_display_name.is_none()
            && decision.adopt_avatar.is_none()
        {
            tx.commit().await?;
            return Ok((data, false));
        }
    } else {
        tx.commit().await?;
        return Ok((data, false));
    }
    if login && user.totp_enabled {
        let temp = auth::random_hex::<32>()?;
        let context =
            json!({"kind":format!("{}_login",profile.provider()), "session":hex::encode(digest), "adoption":decision})
                .to_string();
        Store::insert_factor_challenge(&mut tx, &user, &temp, Some(&context)).await?;
        let challenge = auth::mfa::challenge_payload(&user, &temp)?;
        data.as_object_mut()
            .unwrap()
            .extend(challenge.as_object().ok_or(Error::Unavailable)?.clone());
    } else {
        adopt(store, &mut tx, id, profile, &matches, decision).await?;
        if !login && let ProviderProfile::Dingtalk(d) = profile {
            store.enqueue_dingtalk_sync(&mut tx, id, d, false).await;
        }
        if p.intent == "bind_current_user" {
            first_bind::apply(&mut tx, id, profile.provider(), zone).await?;
        }
        if login {
            let pair = email::insert_session(auth, &mut tx, &user).await?;
            data.as_object_mut()
                .unwrap()
                .extend(pair.as_object().ok_or(Error::Unavailable)?.clone());
        }
    }
    sqlx::query("UPDATE wechat_oauth_pending SET consumed_at=unixepoch() WHERE session_digest=?")
        .bind(digest.to_vec())
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok((data, true))
}

pub(in crate::auth) async fn finish_factor(
    store: &Store,
    tx: &mut Transaction<'_, Sqlite>,
    user: &Identity,
    digest: &str,
    decision: &Decision,
) -> Result<(), Error> {
    let blob:Vec<u8>=sqlx::query_scalar("SELECT envelope FROM wechat_oauth_pending WHERE session_digest=? AND consumed_at IS NOT NULL AND expires_at>unixepoch()")
        .bind(hex::decode(digest).map_err(|_|Error::Unavailable)?).fetch_optional(&mut **tx).await?.ok_or(Error::PendingExpired)?;
    let p = opened(store, digest, &blob)?;
    if p.intent != "login" || p.target.as_ref() != Some(&user.id) {
        return Err(Error::IdentityOwnerConflict);
    }
    let rows = p.profile.matches(store, tx).await?;
    if rows.owner()? != Some(user.id.as_str()) {
        return Err(Error::IdentityOwnerConflict);
    }
    adopt(store, tx, &user.id, &p.profile, &rows, decision).await
}

async fn adopt(
    store: &Store,
    tx: &mut Transaction<'_, Sqlite>,
    id: &str,
    p: &ProviderProfile,
    rows: &Owners,
    decision: &Decision,
) -> Result<(), Error> {
    let (name, avatar) = decision.apply(tx, id, p.display(), p.avatar()).await?;
    p.write(store, tx, rows, id, name.as_deref(), avatar.as_deref())
        .await
}

pub(in crate::auth) async fn bind_signup(
    store: &Store,
    tx: &mut Transaction<'_, Sqlite>,
    h: &HeaderMap,
    token: &str,
    id: &str,
    decision: &Decision,
) -> Result<String, Error> {
    let digest = Sha256::digest(token);
    let browser = cookie(h, "oauth_pending_browser_session").unwrap_or_default();
    let p = load(store, tx, &digest, &Sha256::digest(browser)).await?;
    p.ensure_can_register()?;
    attach_and_consume(store, tx, &digest, &p, id, decision).await?;
    if let ProviderProfile::Dingtalk(d) = &p.profile {
        store.enqueue_dingtalk_sync(tx, id, d, true).await;
    }
    Ok(p.promo)
}

pub(in crate::auth) async fn bind_target(
    store: &Store,
    db: &mut SqliteConnection,
    key: &PendingKey,
) -> Result<Option<String>, Error> {
    let p = load(store, db, &key.session, &key.browser).await?;
    if p.intent != "login" {
        return Err(Error::PendingInvalid);
    }
    Ok(p.target
        .or_else(|| p.existing_account.map(|e| e.user_id))
        .or(p.compat_target))
}

pub(in crate::auth) async fn bind_existing(
    store: &Store,
    tx: &mut Transaction<'_, Sqlite>,
    key: &PendingKey,
    id: &str,
    decision: &Decision,
) -> Result<(), Error> {
    let p = load(store, tx, &key.session, &key.browser).await?;
    if p.intent != "login" {
        return Err(Error::PendingInvalid);
    }
    if p.target
        .as_deref()
        .or_else(|| p.existing_account.as_ref().map(|e| e.user_id.as_str()))
        .or(p.compat_target.as_deref())
        .is_some_and(|target| target != id)
    {
        return Err(Error::PendingTargetMismatch);
    }
    attach_and_consume(store, tx, &key.session, &p, id, decision).await?;
    if let ProviderProfile::Dingtalk(d) = &p.profile {
        store.enqueue_dingtalk_sync(tx, id, d, false).await;
    }
    Ok(())
}

async fn attach_and_consume(
    store: &Store,
    tx: &mut Transaction<'_, Sqlite>,
    digest: &[u8],
    p: &Pending,
    id: &str,
    decision: &Decision,
) -> Result<(), Error> {
    let rows = p.profile.matches(store, tx).await?;
    adopt(store, tx, id, &p.profile, &rows, decision).await?;
    let consumed=sqlx::query("UPDATE wechat_oauth_pending SET consumed_at=unixepoch() WHERE session_digest=? AND consumed_at IS NULL AND expires_at>unixepoch()").bind(digest.to_vec()).execute(&mut **tx).await?;
    if consumed.rows_affected() != 1 {
        return Err(Error::PendingExpired);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use tokio::sync::Semaphore;

    fn profile(subject: &str) -> Profile {
        Profile {
            subject: subject.into(),
            openid: "fixture-open".into(),
            unionid: subject.into(),
            channel: "mp".into(),
            mode: "mp".into(),
            channel_app_id: "fixture-app".into(),
            channel_subject: "fixture-open".into(),
            email: format!("wechat-{subject}@wechat-connect.invalid"),
            username: "fixture".into(),
            suggested_display_name: "fixture".into(),
            suggested_avatar_url: String::new(),
        }
    }

    #[tokio::test]
    async fn invitation_submission_continues_choice_or_completes_pre_choice_registration() {
        use axum::{
            body::{Body, to_bytes},
            http::Request,
        };
        use tower::ServiceExt;
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("app.sqlite")).await.unwrap();
        sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
            .execute(&store.0)
            .await
            .unwrap();
        let app = crate::router(store.clone());
        let headers = HeaderMap::new();
        let issue = |name: &str| {
            create(
                &store,
                &headers,
                "state",
                "browser",
                "login",
                "/dashboard".into(),
                profile(name),
            )
        };
        let submit = |token: &str, browser: &str, body: Value| {
            let req = Request::builder()
                .method("POST")
                .uri("/api/v1/auth/oauth/wechat/complete-registration")
                .header(
                    "cookie",
                    format!(
                        "oauth_pending_session={}; oauth_pending_browser_session={}",
                        URL_SAFE_NO_PAD.encode(token),
                        URL_SAFE_NO_PAD.encode(browser)
                    ),
                )
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap();
            let app = app.clone();
            async move {
                let res = app.oneshot(req).await.unwrap();
                let status = res.status().as_u16();
                let body: Value =
                    serde_json::from_slice(&to_bytes(res.into_body(), 8192).await.unwrap())
                        .unwrap();
                (status, body)
            }
        };
        let input = json!({"invitation_code":"fixture"});
        let choice = issue("choice").await.ok().unwrap();
        assert_eq!(
            submit(&choice, "browser", json!({})).await.1["error"],
            "INVALID_REQUEST"
        );
        assert_eq!(submit(&choice, "other", input.clone()).await.0, 401);
        assert_eq!(
            submit(&choice, "browser", input.clone()).await.1["step"],
            "choose_account_action_required"
        );
        async fn pre_choice(store: &Store, token: &str) {
            let digest = Sha256::digest(token);
            let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await.unwrap();
            let mut p = load(store, &mut tx, &digest, &Sha256::digest("browser"))
                .await
                .ok()
                .unwrap();
            p.completion_response = Some(serde_json::Map::new());
            p.save(store, &mut tx, &digest).await.ok().unwrap();
            tx.commit().await.unwrap();
        }
        let legacy = issue("legacy").await.ok().unwrap();
        pre_choice(&store, &legacy).await;
        sqlx::query(
            "INSERT OR REPLACE INTO registration_settings VALUES('email_verify_enabled','true')",
        )
        .execute(&store.0)
        .await
        .unwrap();
        let status = submit(&legacy, "browser", input.clone()).await.1;
        assert_eq!(status["choice_reason"], "email_verification_required");
        sqlx::query(
            "UPDATE registration_settings SET value='false' WHERE name='email_verify_enabled'",
        )
        .execute(&store.0)
        .await
        .unwrap();
        assert_eq!(
            submit(&legacy, "browser", input.clone()).await.1["auth_result"],
            "pending_session"
        );
        let direct = issue("direct").await.ok().unwrap();
        pre_choice(&store, &direct).await;
        let (status, reply) = submit(&direct, "browser", input.clone()).await;
        assert_eq!(status, 200);
        assert!(reply["refresh_token"].is_string());
        assert_eq!(
            submit(&direct, "browser", input).await.1["reason"],
            "PENDING_AUTH_SESSION_CONSUMED"
        );
        let counts:(i64,i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM users),(SELECT count(*) FROM wechat_oauth_identities),(SELECT count(*) FROM wechat_oauth_channels),(SELECT count(*) FROM email_login_identities)").fetch_one(&store.0).await.unwrap();
        assert_eq!(counts, (1, 1, 1, 0));
    }

    #[tokio::test]
    async fn choice_is_repeatable_and_bound_login_requires_original_owner_and_browser() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("app.sqlite")).await.unwrap();
        let auth = Auth {
            store: store.clone(),
            mail: Default::default(),
            bcrypt_slots: Arc::new(Semaphore::new(1)),
            avatar_slots: Arc::new(Semaphore::new(1)),
        };
        sqlx::query("INSERT INTO users(id,email,password_hash,role) VALUES('u','fixture@example.test','','user')").execute(&store.0).await.unwrap();
        let decision = Decision {
            adopt_display_name: Some(true),
            adopt_avatar: None,
        };
        let issue = || {
            let store = &store;
            async move {
                create(
                    store,
                    &HeaderMap::new(),
                    "state",
                    "browser",
                    "login",
                    "/dashboard".into(),
                    profile("fixture-union"),
                )
                .await
            }
        };
        let first = issue().await.ok().unwrap();
        for _ in 0..2 {
            let (data, clear) = redeem(&auth, &first, "browser", &decision, chrono_tz::UTC)
                .await
                .ok()
                .unwrap();
            assert!(!clear);
            assert_eq!(data["step"], "choose_account_action_required");
            assert!(data.get("access_token").is_none());
        }
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM wechat_oauth_identities")
                .fetch_one(&store.0)
                .await
                .unwrap(),
            0
        );
        // Simulate a user originally known only by the channel OpenID.
        let old = profile("fixture-open");
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await.unwrap();
        let rows = store.wechat_matches(&mut tx, &old).await.ok().unwrap();
        store
            .repair_wechat_identity(&mut tx, &old, &rows, "u", None, None)
            .await
            .ok()
            .unwrap();
        tx.commit().await.unwrap();
        let second = issue().await.ok().unwrap();
        assert!(matches!(
            redeem(&auth, &second, "other", &decision, chrono_tz::UTC).await,
            Err(Error::PendingBrowser)
        ));
        let (data, clear) = redeem(
            &auth,
            &second,
            "browser",
            &Decision::default(),
            chrono_tz::UTC,
        )
        .await
        .ok()
        .unwrap();
        assert!(clear && data["access_token"].is_string());
        assert!(matches!(
            redeem(&auth, &second, "browser", &decision, chrono_tz::UTC).await,
            Err(Error::PendingConsumed)
        ));
        let counts:(i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM wechat_oauth_identities),(SELECT count(*) FROM wechat_oauth_channels),(SELECT count(*) FROM auth_sessions WHERE user_id='u')").fetch_one(&store.0).await.unwrap();
        assert_eq!(counts, (1, 1, 1));
        sqlx::query("UPDATE users SET totp_enabled=1 WHERE id='u'")
            .execute(&store.0)
            .await
            .unwrap();
        sqlx::query("INSERT INTO totp_factors(user_id,sealed,enabled_at,last_step) VALUES('u',randomblob(64),0,0)").execute(&store.0).await.unwrap();
        let third = issue().await.ok().unwrap();
        let (challenge, clear) = redeem(&auth, &third, "browser", &decision, chrono_tz::UTC)
            .await
            .ok()
            .unwrap();
        assert!(clear && challenge["requires_2fa"] == true && challenge["temp_token"].is_string());
        assert!(challenge.get("access_token").is_none());
        let sessions: i64 = sqlx::query_scalar("SELECT count(*) FROM auth_sessions")
            .fetch_one(&store.0)
            .await
            .unwrap();
        // 0002 revokes the old session on TOTP activation. The pending challenge cannot replace it.
        assert_eq!(sessions, 0);
    }
}
