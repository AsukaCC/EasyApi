use super::{
    Auth, Error,
    email_oauth::callback::{cookie, pending as email},
    notify_code,
    rate::ClientIp,
    send_code::chinese_locale,
    success,
    wechat_oauth::pending as wechat,
};
use crate::{
    Store, VerificationCodeError,
    settings::captcha::action::Proof,
    user_directory::{bindable, email_blacklist::local_probe, normalized},
};
use axum::{
    Extension, Json,
    extract::{State, rejection::JsonRejection},
    http::{HeaderMap, header},
    response::{IntoResponse, Response},
};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::SqliteConnection;

#[derive(Serialize, Deserialize)]
pub(super) struct ExistingAccount {
    pub user_id: String,
    pub email: String,
}

impl ExistingAccount {
    pub(super) async fn find(
        db: &mut SqliteConnection,
        email: &str,
    ) -> Result<Option<Self>, Error> {
        let mut rows: Vec<(String,String)> = sqlx::query_as("SELECT id,email FROM users WHERE deleted_at IS NULL AND (signup_email_probe=? OR signup_email_probe IS NULL) AND email=? COLLATE directory_email LIMIT 2")
            .bind(local_probe(email)).bind(email).fetch_all(db).await?;
        if rows.len() > 1 {
            return Err(Error::PendingEmailConflict);
        }
        let result = rows.pop().map(|(user_id, email)| Self { user_id, email });
        Ok(result)
    }

    pub(super) fn apply(&self, data: &mut Value) {
        data["step"] = "choose_account_action_required".into();
        data["adoption_required"] = true.into();
        data["force_email_on_signup"] = true.into();
        data["email_binding_required"] = true.into();
        data["existing_account_bindable"] = true.into();
        data["email"] = self.email.clone().into();
        data["resolved_email"] = self.email.clone().into();
    }
}

#[derive(Deserialize)]
pub(super) struct Input {
    email: String,
    #[serde(flatten)]
    proof: Proof,
}

pub(super) enum Action {
    Create {
        provider: String,
        member_bypass: bool,
    },
    Choose(Value),
}

pub(super) async fn next_action(
    store: &Store,
    db: &mut SqliteConnection,
    h: &HeaderMap,
    address: &str,
    only: Option<&str>,
) -> Result<Action, Error> {
    let token = cookie(h, "oauth_pending_session").unwrap_or_default();
    if let Some(provider) = wechat::token_provider(&token) {
        if only.is_some_and(|p| p != provider) {
            return Err(Error::PendingProviderMismatch);
        }
        wechat::select_existing(store, db, h, &token, address).await
    } else {
        email::select_existing(db, h, &token, address, only.is_some()).await
    }
}

pub(super) fn clear(h: &HeaderMap, mut response: Response) -> Result<Response, Error> {
    let tls = h
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|s| s.trim().eq_ignore_ascii_case("https"));
    for name in ["oauth_pending_session", "oauth_pending_browser_session"] {
        super::email_oauth::add_cookie(response.headers_mut(), name, "", tls)?;
    }
    Ok(response)
}
pub(super) fn failure(h: &HeaderMap, e: Error) -> Result<Response, Error> {
    match e {
        Error::PendingMissing
        | Error::PendingExpired
        | Error::PendingBrowser
        | Error::PendingConsumed => clear(h, e.into_response()),
        other => Err(other),
    }
}

pub(super) fn address(raw: &str) -> Result<String, Error> {
    if raw.len() > 254 || raw.contains(['\r', '\n']) || !email_address::EmailAddress::is_valid(raw)
    {
        return Err(Error::BadInput);
    }
    Ok(normalized(raw))
}

pub(super) async fn handle(
    State(auth): State<Auth>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    h: HeaderMap,
    body: Result<Json<Input>, JsonRejection>,
) -> Result<Response, Error> {
    let input = body.map_err(|_| Error::BadInput)?.0;
    let address = address(&input.email)?;
    let store = &auth.store;
    store.verify_auth_captcha(input.proof, ip).await?;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    match next_action(store, &mut tx, &h, &address, None).await {
        Ok(Action::Choose(status)) => {
            tx.commit().await?;
            return Ok(Json(status).into_response());
        }
        Err(e) => return failure(&h, e),
        Ok(Action::Create { .. }) => {}
    }
    if !bindable(&address) {
        return Err(Error::SignupEmail(crate::SignupEmailError::Reserved));
    }
    Store::check_signup_email_policy(&mut tx, &address)
        .await
        .map_err(Error::SignupEmail)?;
    tx.commit().await?;
    let chinese = match h
        .get(header::ACCEPT_LANGUAGE)
        .and_then(|v| v.to_str().ok())
        .filter(|s| !s.trim().is_empty())
    {
        Some(s) => chinese_locale(s),
        None => store.mail_chinese(&address).await,
    };
    let code = store
        .issue_signup_code(&address)
        .await
        .map_err(|e| match e {
            VerificationCodeError::Cooldown => Error::NoticeCode(notify_code::Failure::Cooldown),
            _ => Error::Unavailable,
        })?;
    crate::settings::deliver_code(store, address, chinese, code)
        .await
        .map_err(|_| Error::Unavailable)?;
    Ok(
        success(json!({"message":"Verification code sent successfully","countdown":60}))
            .into_response(),
    )
}
