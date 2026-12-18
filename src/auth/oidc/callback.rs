use super::{
    PATH,
    provider::{self, Failure, Profile},
};
use crate::settings::oidc::Config;
use crate::{
    Store,
    auth::{
        self, Auth, Error, Identity,
        email_oauth::{
            add_cookie, add_path_cookie,
            callback::{cookie, insert_session, redirect},
            return_path,
        },
        pending_code::ExistingAccount,
        register,
        wechat_oauth::pending,
    },
};
use axum::{
    Extension,
    extract::{RawQuery, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::Value;
use sqlx::{Acquire, SqliteConnection};

pub(in crate::auth) async fn handle(
    State(auth): State<Auth>,
    Extension(zone): Extension<chrono_tz::Tz>,
    h: HeaderMap,
    RawQuery(raw): RawQuery,
) -> Result<Response, Error> {
    let cfg = auth.store.oidc_configuration().await?;
    let front = cfg.text("oidc_connect_frontend_redirect_url");
    let params: Vec<_> =
        form_urlencoded::parse(raw.as_deref().unwrap_or_default().as_bytes()).collect();
    let query = |key: &str| {
        params
            .iter()
            .find(|(k, _)| k == key)
            .map_or("", |(_, v)| v.trim())
    };
    let tls = h
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|s| s.trim().eq_ignore_ascii_case("https"));
    let mut response = if !query("error").is_empty() {
        let cap = |s: &str| s[..s.floor_char_boundary(512)].to_owned();
        redirect(
            front,
            &[
                ("error", "provider_error"),
                ("error_message", &cap(query("error"))),
                ("error_description", &cap(query("error_description"))),
            ],
        )?
    } else if query("code").is_empty() || query("state").is_empty() {
        redirect(
            front,
            &[
                ("error", "missing_params"),
                ("error_message", "missing code/state"),
            ],
        )?
    } else {
        let result = finish(&auth, &cfg, &h, query("state"), query("code"), zone).await;
        let mut response = match result {
            Ok(Outcome::Pending(token)) => {
                let mut response = (
                    StatusCode::FOUND,
                    [
                        (header::LOCATION, front.split('#').next().unwrap_or(front)),
                        (header::PRAGMA, "no-cache"),
                    ],
                )
                    .into_response();
                add_cookie(response.headers_mut(), "oauth_pending_session", &token, tls)?;
                response
            }
            Ok(Outcome::Login(pair, path)) => {
                let mut response = redirect(
                    front,
                    &[
                        (
                            "access_token",
                            pair["access_token"].as_str().ok_or(Error::Unavailable)?,
                        ),
                        (
                            "refresh_token",
                            pair["refresh_token"].as_str().ok_or(Error::Unavailable)?,
                        ),
                        ("token_type", "Bearer"),
                        ("expires_in", &auth::ACCESS_TTL.to_string()),
                        ("redirect", &path),
                    ],
                )?;
                clear_browser(&mut response, tls)?;
                response
            }
            Err((reason, msg)) => {
                let description = if reason == "login_blocked" {
                    "Backend mode is active. Only admin login is allowed."
                } else {
                    ""
                };
                let mut response = redirect(
                    front,
                    &[
                        ("error", reason),
                        ("error_message", msg),
                        ("error_description", description),
                    ],
                )?;
                if reason == "login_blocked" {
                    clear_browser(&mut response, tls)?;
                }
                response
            }
        };
        for name in [
            "oidc_oauth_state",
            "oidc_oauth_verifier",
            "oidc_oauth_redirect",
            "oidc_oauth_nonce",
            "oidc_oauth_intent",
            "oidc_oauth_bind_user",
        ] {
            add_path_cookie(response.headers_mut(), PATH, name, "", tls)?;
        }
        add_cookie(response.headers_mut(), "oauth_promo_code", "", tls)?;
        response
    };
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    Ok(response)
}
fn clear_browser(res: &mut Response, tls: bool) -> Result<(), Error> {
    for key in ["oauth_pending_session", "oauth_pending_browser_session"] {
        add_cookie(res.headers_mut(), key, "", tls)?;
    }
    Ok(())
}
enum Outcome {
    Pending(String),
    Login(Value, String),
}
async fn finish(
    auth: &Auth,
    cfg: &Config,
    h: &HeaderMap,
    state: &str,
    code: &str,
    zone: chrono_tz::Tz,
) -> Result<Outcome, Failure> {
    if cookie(h, "oidc_oauth_state").as_deref() != Some(state) {
        return Err(("invalid_state", "invalid oauth state"));
    }
    let browser = cookie(h, "oauth_pending_browser_session")
        .filter(|s| !s.trim().is_empty())
        .ok_or(("missing_browser_session", "missing oauth browser session"))?;
    let required = |flag: &str, key: &str, err: Failure| {
        if !cfg.flag(flag) {
            return Ok(String::new());
        }
        cookie(h, key).filter(|s| !s.is_empty()).ok_or(err)
    };
    let verifier = required(
        "oidc_connect_use_pkce",
        "oidc_oauth_verifier",
        ("missing_verifier", "missing pkce verifier"),
    )?;
    let nonce = required(
        "oidc_connect_validate_id_token",
        "oidc_oauth_nonce",
        ("missing_nonce", "missing oauth nonce"),
    )?;
    let profile = provider::authenticate(cfg, code, &verifier, &nonce).await?;
    let path = return_path(&cookie(h, "oidc_oauth_redirect").unwrap_or_default()).to_owned();
    let intent = cookie(h, "oidc_oauth_intent").unwrap_or_default();
    if intent != "bind_current_user" && profile.email_verified {
        match verified_signup(
            auth,
            &profile,
            cookie(h, "oauth_promo_code").as_deref(),
            zone,
        )
        .await
        {
            Ok(Some(pair)) => return Ok(Outcome::Login(pair, path)),
            Err(Error::BackendLogin) => {
                return Err(("login_blocked", "BACKEND_MODE_ADMIN_ONLY"));
            }
            Ok(None) => {}
            Err(_) => return Err(("session_error", "failed to continue oauth login")),
        }
    }
    pending::create_oidc(
        &auth.store,
        pending::Authorization {
            h,
            state,
            browser: &browser,
            intent: &intent,
            redirect: path,
        },
        profile,
        cfg.flag("oidc_connect_require_email_verified"),
    )
    .await
    .map(Outcome::Pending)
    .map_err(|e| match e {
        Error::BindAuthRequired => ("invalid_state", "invalid oauth bind target"),
        Error::OidcEmailUnverified => ("email_not_verified", "email is not verified"),
        Error::Inactive => ("session_error", "USER_NOT_ACTIVE"),
        Error::IdentityOwnerConflict => ("session_error", "AUTH_IDENTITY_OWNERSHIP_CONFLICT"),
        _ => ("session_error", "failed to continue oauth login"),
    })
}

async fn can_register(
    store: &Store,
    db: &mut SqliteConnection,
    p: &Profile,
    address: &str,
) -> Result<bool, Error> {
    if store.oidc_identity(db, p).await?.is_some()
        || ExistingAccount::find(db, address).await?.is_some()
    {
        return Ok(false);
    }
    let force:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM auth_source_default_settings WHERE name='force_email_on_third_party_signup' AND value='true')").fetch_one(&mut *db).await?;
    if force {
        return Ok(false);
    }
    if auth::repo::backend_restricts(db, "user").await? {
        return Err(Error::BackendLogin);
    }
    let policy = crate::settings::effective_registration_policy(db).await?;
    Ok(policy.registration_enabled && !policy.invitation_code_enabled)
}

async fn verified_signup(
    auth: &Auth,
    p: &Profile,
    promo: Option<&str>,
    zone: chrono_tz::Tz,
) -> Result<Option<Value>, Error> {
    let Ok(address) = auth::pending_code::address(&p.compat_email) else {
        return Ok(None);
    };
    if !crate::user_directory::bindable(&address) {
        return Ok(None);
    }
    let store = &auth.store;
    {
        let mut tx = store.0.begin().await?;
        if !can_register(store, &mut tx, p, &address).await? {
            return Ok(None);
        }
    }
    let hash = register::hash_password(auth, auth::random_hex::<32>()?).await?;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    if !can_register(store, &mut tx, p, &address).await? {
        return Ok(None);
    }
    let (id, defaults) =
        match Store::insert_signup_user(&mut tx, &address, &hash, true, "oidc").await {
            Ok(v) => v,
            Err(crate::SignupCreationError::Email(_)) => return Ok(None),
            Err(e) => return Err(e.into()),
        };
    if Store::commit_signup_invitation(tx.begin().await?, &id, "", "")
        .await
        .is_err()
    {
        return Ok(None);
    }
    sqlx::query("UPDATE users SET username=? WHERE id=?")
        .bind(p.username.chars().take(100).collect::<String>())
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    let mut identity = p.clone();
    identity.synthetic_email = std::mem::replace(&mut identity.email, address);
    store
        .save_oidc_identity(
            &mut tx,
            &identity,
            None,
            &id,
            Some(&p.suggested_display_name),
            Some(&p.suggested_avatar_url),
        )
        .await?;
    let user: Identity = sqlx::query_as("SELECT * FROM users WHERE id=?")
        .bind(&id)
        .fetch_one(&mut *tx)
        .await?;
    let pair = insert_session(auth, &mut tx, &user).await?;
    tx.commit().await?;
    register::finish_grants(store, &id, &defaults, promo, zone).await;
    Ok(Some(pair))
}
