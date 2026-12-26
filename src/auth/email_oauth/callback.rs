use super::{Config, Provider, add_cookie, return_path};
use crate::auth::{self, Auth, Identity};
use axum::{
    Extension,
    extract::{RawQuery, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::Value;
use std::time::Duration;
use zeroize::Zeroizing;
mod link;
pub(in crate::auth) mod pending;

#[derive(Clone, Copy)]
struct Failure(&'static str, &'static str);
const STORAGE: Failure = Failure(
    "SERVICE_UNAVAILABLE",
    "authentication temporarily unavailable",
);
const EXCHANGE: Failure = Failure("token_exchange_failed", "failed to exchange oauth code");
const PROFILE: Failure = Failure("userinfo_failed", "failed to fetch verified email");

pub(in crate::auth) fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    let encoded = headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|line| line.split(';'))
        .filter_map(|p| p.trim().split_once('='))
        .find(|(key, _)| *key == name)?
        .1;
    String::from_utf8(URL_SAFE_NO_PAD.decode(encoded).ok()?).ok()
}

pub(in crate::auth) fn redirect(
    frontend: &str,
    fields: &[(&str, &str)],
) -> Result<Response, auth::Error> {
    let mut pairs = form_urlencoded::Serializer::new(String::new());
    for &(k, v) in fields {
        if !v.is_empty() {
            pairs.append_pair(k, v);
        }
    }
    let base = frontend.split('#').next().unwrap_or(frontend);
    let mut location = HeaderValue::from_str(&format!("{base}#{}", pairs.finish()))
        .map_err(|_| auth::Error::Unavailable)?;
    location.set_sensitive(true);
    Ok((
        StatusCode::FOUND,
        [
            (header::LOCATION, location),
            (header::PRAGMA, HeaderValue::from_static("no-cache")),
        ],
    )
        .into_response())
}

pub(crate) async fn json_body(request: reqwest::RequestBuilder) -> Option<Value> {
    serde_json::from_slice(&bounded_body(request).await?).ok()
}

pub(in crate::auth) async fn bounded_body(
    request: reqwest::RequestBuilder,
) -> Option<Zeroizing<Vec<u8>>> {
    let mut response = request.send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    let mut bytes = Zeroizing::new(Vec::new());
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > 1024 * 1024 {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    Some(bytes)
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct VerifiedProfile {
    subject: String,
    email: String,
    username: String,
    metadata: Value,
}

impl VerifiedProfile {
    fn from_userinfo(provider: Provider, subject: &str, email: &str, user: &Value) -> Self {
        let field = |key: &str| user[key].as_str().unwrap_or_default().trim();
        let subject = subject.trim().to_owned();
        let address = crate::user_directory::normalized(email);
        let name = field("name");
        let mut metadata = serde_json::json!({"email":address,"email_verified":true});
        let (username, display) = match provider {
            Provider::Github => {
                let login = field("login");
                metadata["login"] = login.into();
                let username = [login, name]
                    .into_iter()
                    .find(|s| !s.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("github_{subject}"));
                (username, if name.is_empty() { login } else { name })
            }
            Provider::Google => {
                let username = [field("given_name"), name, email.trim()]
                    .into_iter()
                    .find(|s| !s.is_empty())
                    .unwrap_or_default();
                (username.to_owned(), name)
            }
        };
        for (key, value) in [("username", username.as_str()), ("display_name", display)] {
            if !value.is_empty() {
                metadata[key] = value.into();
            }
        }
        Self {
            subject,
            email: address,
            username,
            metadata,
        }
    }
}

async fn verified_profile(
    auth: &Auth,
    provider: Provider,
    config: &Config,
    code: &str,
    verifier: Option<&str>,
) -> Result<VerifiedProfile, Failure> {
    let secret = auth
        .store
        .email_oauth_secret(provider.name())
        .await
        .map_err(|_| EXCHANGE)?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("EasyApi")
        .build()
        .map_err(|_| EXCHANGE)?;
    let body = {
        let mut form = form_urlencoded::Serializer::new(String::new());
        if let Some(verifier) = verifier {
            form.append_pair("code_verifier", verifier);
        }
        form.extend_pairs([
            ("grant_type", "authorization_code"),
            ("client_id", config.panel.client_id.as_str()),
            ("client_secret", secret.as_str()),
            ("code", code),
            ("redirect_uri", config.panel.redirect_url.as_str()),
        ])
        .finish()
    };
    let token = json_body(
        client
            .post(&config.token)
            .header("content-type", "application/x-www-form-urlencoded")
            .header("accept", "application/json")
            .body(body),
    )
    .await
    .ok_or(EXCHANGE)?;
    let bearer = token["access_token"]
        .as_str()
        .filter(|v| !v.trim().is_empty())
        .ok_or(EXCHANGE)?;
    let get = |url: &str| {
        client
            .get(url)
            .bearer_auth(bearer)
            .header("accept", "application/json")
    };
    let user = json_body(get(&config.userinfo)).await.ok_or(PROFILE)?;
    let (subject, email) = match provider {
        Provider::Google => {
            if user["email_verified"] != true && user["email_verified"] != "true" {
                return Err(PROFILE);
            }
            (
                user["sub"].as_str().unwrap_or_default().to_owned(),
                user["email"].as_str().unwrap_or_default().to_owned(),
            )
        }
        Provider::Github => {
            let subject = match &user["id"] {
                Value::Number(v) => v.to_string(),
                Value::String(v) => v.clone(),
                _ => return Err(PROFILE),
            };
            let emails = json_body(get(&config.emails)).await.ok_or(PROFILE)?;
            let mut verified = emails
                .as_array()
                .ok_or(PROFILE)?
                .iter()
                .filter(|v| v["verified"] == true)
                .filter_map(|v| Some((v["primary"] == true, v["email"].as_str()?.trim())))
                .filter(|(_, s)| !s.is_empty());
            let email = verified
                .clone()
                .find(|(primary, _)| *primary)
                .or_else(|| verified.next())
                .ok_or(PROFILE)?
                .1;
            (subject, email.to_owned())
        }
    };
    let address = crate::user_directory::normalized(&email);
    if subject.trim().is_empty()
        || address.len() > 255
        || !email_address::EmailAddress::is_valid(&address)
    {
        return Err(PROFILE);
    }
    if !crate::user_directory::bindable(&address) {
        return Err(Failure("EMAIL_RESERVED", "email is reserved"));
    }
    Ok(VerifiedProfile::from_userinfo(
        provider, &subject, &email, &user,
    ))
}

#[derive(serde::Serialize, serde::Deserialize)]
struct FactorContext {
    provider: String,
    profile: VerifiedProfile,
    zone: String,
    was_unbound: bool,
}

async fn bound_session(
    auth: &Auth,
    provider: Provider,
    profile: &VerifiedProfile,
    zone: chrono_tz::Tz,
) -> Result<Option<Value>, Failure> {
    let subject = profile.subject.as_str();
    let email = profile.email.as_str();
    let mut tx = auth
        .store
        .0
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|_| STORAGE)?;
    let Some((user, first_bind)) = resolve_owner(&mut tx, provider, subject, email).await? else {
        return Ok(None);
    };
    // A verified email is not proof that an existing EasyApi account belongs
    // to this Google subject. Only the authenticated link flow can attach it.
    if provider == Provider::Google && first_bind {
        return Err(Failure(
            "GOOGLE_LINK_REQUIRED",
            "sign in by email and link Google in your profile",
        ));
    }
    if provider != Provider::Google && crate::user_directory::normalized(&user.email) != email {
        return Err(Failure(
            "AUTH_IDENTITY_EMAIL_MISMATCH",
            "oauth identity belongs to a different email",
        ));
    }
    if user.status != "active" {
        return Err(Failure("USER_NOT_ACTIVE", "user is not active"));
    }
    if auth::repo::backend_restricts(&mut tx, &user.role)
        .await
        .map_err(|_| STORAGE)?
    {
        return Err(Failure("login_blocked", "backend mode is active"));
    }
    auth::signup_domain::check(&mut tx, &user.email)
        .await
        .map_err(|e| match e {
            auth::signup_email::SignupEmailError::DomainLimit => Failure(
                "EMAIL_DOMAIN_REGISTRATION_LIMIT",
                "email domain registration limit reached",
            ),
            auth::signup_email::SignupEmailError::Suffix(_) => {
                Failure("EMAIL_SUFFIX_NOT_ALLOWED", "email suffix is not allowed")
            }
            _ => STORAGE,
        })?;
    let payload = if user.totp_enabled {
        let token = auth::random_hex::<32>().map_err(|_| STORAGE)?;
        let context = serde_json::to_string(&FactorContext {
            provider: provider.name().into(),
            profile: profile.clone(),
            zone: zone.name().into(),
            was_unbound: first_bind,
        })
        .map_err(|_| STORAGE)?;
        crate::Store::insert_factor_challenge(&mut tx, &user, &token, Some(&context))
            .await
            .map_err(|_| STORAGE)?;
        auth::mfa::challenge_payload(&user, &token).map_err(|_| STORAGE)?
    } else {
        apply_profile(&mut tx, &user, provider, profile, zone, first_bind).await?;
        insert_session(auth, &mut tx, &user)
            .await
            .map_err(|_| STORAGE)?
    };
    tx.commit().await.map_err(|_| STORAGE)?;
    Ok(Some(payload))
}

pub(in crate::auth) async fn complete_factor(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    user: &Identity,
    context: &str,
) -> Result<(), auth::Error> {
    let FactorContext {
        provider,
        profile,
        zone,
        was_unbound,
    } = serde_json::from_str(context).map_err(|_| auth::Error::Unavailable)?;
    let provider = match provider.as_str() {
        "github" => Provider::Github,
        "google" => Provider::Google,
        _ => return Err(auth::Error::Unavailable),
    };
    let zone = zone.parse().map_err(|_| auth::Error::Unavailable)?;
    let Some((owner, first_bind)) = resolve_owner(tx, provider, &profile.subject, &profile.email)
        .await
        .map_err(|_| auth::Error::Unavailable)?
    else {
        return Err(auth::Error::AccessRevoked);
    };
    if owner.id != user.id
        || (!was_unbound && first_bind)
        || (provider == Provider::Google && first_bind)
        || (provider != Provider::Google
            && crate::user_directory::normalized(&owner.email) != profile.email)
    {
        return Err(auth::Error::AccessRevoked);
    }
    auth::signup_domain::check(tx, &user.email)
        .await
        .map_err(auth::Error::SignupEmail)?;
    apply_profile(tx, user, provider, &profile, zone, first_bind)
        .await
        .map_err(|_| auth::Error::Unavailable)
}

async fn apply_profile(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    user: &Identity,
    provider: Provider,
    profile: &VerifiedProfile,
    zone: chrono_tz::Tz,
    first_bind: bool,
) -> Result<(), Failure> {
    let subject = &profile.subject;
    if first_bind {
        sqlx::query("INSERT INTO email_oauth_identities(identity_id,user_id,provider_type,provider_key,provider_subject,metadata) VALUES(?1,?2,?3,?3,?4,?5)")
            .bind(uuid::Uuid::now_v7().to_string()).bind(&user.id).bind(provider.name()).bind(subject).bind(profile.metadata.to_string())
            .execute(&mut **tx).await.map_err(|_|STORAGE)?;
    } else {
        sqlx::query("UPDATE email_oauth_identities SET metadata=?1 WHERE user_id=?2 AND provider_type=?3 AND provider_key=?3 AND provider_subject=?4")
            .bind(profile.metadata.to_string()).bind(&user.id).bind(provider.name()).bind(subject)
            .execute(&mut **tx).await.map_err(|_|STORAGE)?;
    }
    // The upstream user column accepts at most 100 characters. A rejected
    // suggestion leaves the successful provider binding intact.
    if user.username.is_empty()
        && !profile.username.is_empty()
        && profile.username.chars().count() <= 100
    {
        let _ = sqlx::query("UPDATE users SET username=?,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=? AND username=''")
            .bind(&profile.username).bind(&user.id).execute(&mut **tx).await;
    }
    super::first_bind::attempt(tx, &user.id, provider.name(), zone)
        .await
        .map_err(|_| STORAGE)?;
    Ok(())
}

pub(in crate::auth) async fn insert_session(
    auth: &Auth,
    db: &mut sqlx::SqliteConnection,
    user: &Identity,
) -> Result<Value, auth::Error> {
    let sid = auth::random_hex::<16>()?;
    let refresh = auth::new_refresh()?;
    let digest = auth::refresh_digest(&refresh)?;
    let pair = auth.pair(user, sid.clone(), refresh)?;
    sqlx::query("INSERT INTO auth_sessions(sid,user_id,token_version,refresh_hash,refresh_expires,refresh_enabled,binding_hash) VALUES(?,?,?,?,unixepoch()+?,1,?)")
        .bind(sid).bind(&user.id).bind(user.token_version).bind(digest.as_slice()).bind(auth::REFRESH_TTL).bind(auth::session_network::current_hash()).execute(&mut *db).await?;
    user.successful_login_profile(db).await?;
    Ok(pair)
}

async fn resolve_owner(
    db: &mut sqlx::SqliteConnection,
    provider: Provider,
    subject: &str,
    email: &str,
) -> Result<Option<(Identity, bool)>, Failure> {
    let bound: Option<String> = sqlx::query_scalar("SELECT user_id FROM email_oauth_identities WHERE provider_type=?1 AND provider_key=?1 AND provider_subject=?2")
        .bind(provider.name()).bind(subject).fetch_optional(&mut *db).await.map_err(|_|STORAGE)?;
    if let Some(id) = bound {
        let user = sqlx::query_as("SELECT * FROM users WHERE id=? AND deleted_at IS NULL")
            .bind(id)
            .fetch_optional(db)
            .await
            .map_err(|_| STORAGE)?
            .ok_or(Failure(
                "AUTH_IDENTITY_OWNERSHIP_CONFLICT",
                "auth identity already belongs to another user",
            ))?;
        return Ok(Some((user, false)));
    }
    // An older candidate may have staged provider records without projecting them.
    let incomplete:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM installation WHERE native_dispatch=0) AND NOT EXISTS(SELECT 1 FROM legacy_email_identity_manifest WHERE oauth_source_rows IS NOT NULL)")
        .fetch_one(&mut *db).await.map_err(|_|STORAGE)?;
    if incomplete {
        return Err(STORAGE);
    }
    let mut hits:Vec<Identity>=sqlx::query_as("SELECT * FROM users WHERE deleted_at IS NULL AND (signup_email_probe=? OR signup_email_probe IS NULL) AND email=? COLLATE directory_email LIMIT 2")
        .bind(crate::user_directory::email_blacklist::local_probe(email)).bind(email)
        .fetch_all(db).await.map_err(|_|STORAGE)?;
    if hits.len() > 1 {
        return Err(Failure(
            "USER_EMAIL_CONFLICT",
            "normalized email matched multiple users",
        ));
    }
    Ok(hits.pop().map(|user| (user, true)))
}

pub(in crate::auth) async fn handle(
    State(auth): State<Auth>,
    Extension(provider): Extension<Provider>,
    Extension(zone): Extension<chrono_tz::Tz>,
    headers: HeaderMap,
    RawQuery(raw): RawQuery,
) -> Result<Response, auth::Error> {
    let config = provider.config(&auth.store).await?;
    let frontend = &config.panel.frontend_redirect_url;
    let params =
        form_urlencoded::parse(raw.as_deref().unwrap_or_default().as_bytes()).collect::<Vec<_>>();
    let param = |name| {
        params
            .iter()
            .find(|(k, _)| k == name)
            .map_or("", |(_, v)| v.trim())
    };
    if provider == Provider::Google && param("state").starts_with(auth::binding::PREFIX) {
        return link::finish(
            &auth,
            &config,
            zone,
            &headers,
            param("state"),
            param("code"),
            param("error"),
        )
        .await;
    }
    if !param("error").is_empty() {
        let short = |s: &str| s[..s.floor_char_boundary(512)].to_owned();
        return redirect(
            frontend,
            &[
                ("error", "provider_error"),
                ("error_message", &short(param("error"))),
                ("error_description", &short(param("error_description"))),
            ],
        );
    }
    let state = param("state");
    let code = param("code");
    if state.is_empty() || code.is_empty() {
        return redirect(
            frontend,
            &[
                ("error", "missing_params"),
                ("error_message", "missing code/state"),
            ],
        );
    }
    let result = async {
        if cookie(&headers, "email_oauth_state").as_deref() != Some(state) {
            return Err(Failure("invalid_state", "invalid oauth state"));
        }
        if !cookie(&headers, "email_oauth_provider")
            .is_some_and(|v| v.trim().eq_ignore_ascii_case(provider.name()))
        {
            return Err(Failure("invalid_state", "invalid oauth provider"));
        }
        let verifier = if provider == Provider::Google {
            Some(
                cookie(&headers, super::GOOGLE_VERIFIER)
                    .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                    .ok_or(Failure("invalid_state", "missing browser verification"))?,
            )
        } else {
            None
        };
        let profile = verified_profile(&auth, provider, &config, code, verifier.as_deref()).await?;
        let pair = bound_session(&auth, provider, &profile, zone).await?;
        Ok((pair, profile))
    }
    .await;
    let mut response = match result {
        Ok((None, profile)) => {
            match pending::create(&auth.store, provider, &profile, &headers, frontend).await {
                Ok(response) => response,
                Err(_) => redirect(
                    frontend,
                    &[
                        ("error", "PENDING_AUTH_SESSION_CREATE_FAILED"),
                        ("error_message", "failed to create pending auth session"),
                    ],
                )?,
            }
        }
        Ok((Some(challenge), _)) if challenge["requires_2fa"] == true => redirect(
            frontend,
            &[
                (
                    "temp_token",
                    challenge["temp_token"]
                        .as_str()
                        .ok_or(auth::Error::Unavailable)?,
                ),
                ("requires_2fa", "true"),
                (
                    "user_email_masked",
                    challenge["user_email_masked"]
                        .as_str()
                        .ok_or(auth::Error::Unavailable)?,
                ),
                (
                    "redirect",
                    return_path(&cookie(&headers, "email_oauth_redirect").unwrap_or_default()),
                ),
            ],
        )?,
        Ok((Some(pair), _)) => redirect(
            frontend,
            &[
                (
                    "access_token",
                    pair["access_token"]
                        .as_str()
                        .ok_or(auth::Error::Unavailable)?,
                ),
                (
                    "refresh_token",
                    pair["refresh_token"]
                        .as_str()
                        .ok_or(auth::Error::Unavailable)?,
                ),
                ("expires_in", &auth::ACCESS_TTL.to_string()),
                ("token_type", "Bearer"),
                (
                    "redirect",
                    return_path(&cookie(&headers, "email_oauth_redirect").unwrap_or_default()),
                ),
            ],
        )?,
        Err(Failure(reason, message)) => {
            redirect(frontend, &[("error", reason), ("error_message", message)])?
        }
    };
    let secure = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|s| s.trim().eq_ignore_ascii_case("https"));
    if provider == Provider::Google {
        add_cookie(response.headers_mut(), super::GOOGLE_VERIFIER, "", secure)?;
    }
    for name in [
        "email_oauth_state",
        "email_oauth_redirect",
        "email_oauth_provider",
        "email_oauth_affiliate",
        "oauth_promo_code",
    ] {
        add_cookie(response.headers_mut(), name, "", secure)?;
    }
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use tokio::sync::Semaphore;

    #[tokio::test]
    async fn first_bind_defers_ownership_and_login_until_factor_verification() {
        let dir = tempfile::tempdir().unwrap();
        let store = crate::Store::open(&dir.path().join("app.sqlite"))
            .await
            .unwrap();
        let auth = Auth {
            store,
            mail: Default::default(),
            bcrypt_slots: Arc::new(Semaphore::new(1)),
        };
        let db = &auth.store.0;
        sqlx::query("INSERT INTO users(id,email,password_hash,role,totp_enabled) VALUES('u','u@example.test','','user',1)").execute(db).await.unwrap();
        sqlx::query("INSERT INTO totp_factors(user_id,sealed,enabled_at,last_step) VALUES('u',randomblob(64),0,0)").execute(db).await.unwrap();
        let profile = VerifiedProfile::from_userinfo(
            Provider::Github,
            "fixture",
            "u@example.test",
            &serde_json::json!({"login":"fixture-user"}),
        );
        let challenge = bound_session(&auth, Provider::Github, &profile, chrono_tz::UTC)
            .await
            .ok()
            .unwrap()
            .unwrap();
        assert_eq!(challenge["requires_2fa"], true);
        assert!(challenge["temp_token"].is_string() && challenge.get("access_token").is_none());
        let counts:(i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM auth_sessions),(SELECT count(*) FROM email_oauth_identities),(SELECT count(*) FROM totp_logins WHERE oauth_context IS NOT NULL)").fetch_one(db).await.unwrap();
        assert_eq!(counts, (0, 0, 1));
    }

    #[tokio::test]
    async fn verified_email_first_bind_is_atomic_and_owner_specific() {
        let dir = tempfile::tempdir().unwrap();
        let store = crate::Store::open(&dir.path().join("app.sqlite"))
            .await
            .unwrap();
        let auth = Auth {
            store,
            mail: Default::default(),
            bcrypt_slots: Arc::new(Semaphore::new(1)),
        };
        let db = &auth.store.0;
        let data = VerifiedProfile::from_userinfo(
            Provider::Github,
            "new-subject",
            "example@example.test",
            &serde_json::json!({"login":"alice","name":"Old Name"}),
        );
        sqlx::query("INSERT INTO users(id,email,password_hash,role) VALUES('one','Example@example.test','','user'),('two','example@example.test','','user')").execute(db).await.unwrap();
        let login = || bound_session(&auth, Provider::Github, &data, chrono_tz::UTC);
        sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,0)")
            .execute(db)
            .await
            .unwrap();
        assert_eq!(login().await.unwrap_err().0, "SERVICE_UNAVAILABLE");
        sqlx::query("INSERT INTO legacy_email_identity_manifest(singleton,source_id,source_rows,oauth_source_rows) VALUES(1,'fixture',0,0)").execute(db).await.unwrap();
        assert_eq!(login().await.unwrap_err().0, "USER_EMAIL_CONFLICT");
        sqlx::query("UPDATE users SET deleted_at='2025-01-01' WHERE id='two'")
            .execute(db)
            .await
            .unwrap();
        sqlx::query("INSERT INTO email_oauth_identities(identity_id,user_id,provider_type,provider_key,provider_subject) VALUES('old','two','github','github','new-subject')").execute(db).await.unwrap();
        assert_eq!(
            login().await.unwrap_err().0,
            "AUTH_IDENTITY_OWNERSHIP_CONFLICT"
        );
        sqlx::query("DELETE FROM email_oauth_identities WHERE identity_id='old'")
            .execute(db)
            .await
            .unwrap();
        sqlx::query("CREATE TRIGGER reject_session BEFORE INSERT ON auth_sessions BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(db).await.unwrap();
        assert_eq!(login().await.unwrap_err().0, "SERVICE_UNAVAILABLE");
        let owners = || {
            sqlx::query_scalar::<_,String>("SELECT user_id FROM email_oauth_identities WHERE provider_type='github' AND provider_subject='new-subject'").fetch_all(db)
        };
        assert!(owners().await.unwrap().is_empty());
        sqlx::query("DROP TRIGGER reject_session")
            .execute(db)
            .await
            .unwrap();
        let (a, b) = tokio::join!(login(), login());
        assert!(a.is_ok() && b.is_ok());
        assert_eq!(owners().await.unwrap(), ["one"]);
        let username = || {
            sqlx::query_scalar::<_, String>("SELECT username FROM users WHERE id='one'")
                .fetch_one(db)
        };
        assert_eq!(username().await.unwrap(), "alice");
        sqlx::query("UPDATE users SET username='manual' WHERE id='one'")
            .execute(db)
            .await
            .unwrap();
        let updated = VerifiedProfile::from_userinfo(
            Provider::Github,
            "new-subject",
            "example@example.test",
            &serde_json::json!({"login":"alice2","name":"Updated Name"}),
        );
        assert!(
            bound_session(&auth, Provider::Github, &updated, chrono_tz::UTC)
                .await
                .is_ok()
        );
        let saved: String =
            sqlx::query_scalar("SELECT metadata FROM email_oauth_identities WHERE user_id='one'")
                .fetch_one(db)
                .await
                .unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&saved).unwrap(),
            serde_json::json!({"email":"example@example.test","email_verified":true,"username":"alice2","login":"alice2","display_name":"Updated Name"})
        );
        assert_eq!(username().await.unwrap(), "manual");
    }

    #[tokio::test]
    async fn bound_google_login_follows_subject_after_email_change() {
        let dir = tempfile::tempdir().unwrap();
        let store = crate::Store::open(&dir.path().join("app.sqlite"))
            .await
            .unwrap();
        sqlx::query("INSERT INTO users(id,email,password_hash,role) VALUES('owner','fixture@example.test','','user')")
            .execute(&store.0).await.unwrap();
        sqlx::query("INSERT INTO email_oauth_identities(identity_id,user_id,provider_type,provider_key,provider_subject) VALUES('identity','owner','google','google','subject')")
            .execute(&store.0).await.unwrap();
        let auth = Auth {
            store,
            mail: Default::default(),
            bcrypt_slots: Arc::new(Semaphore::new(1)),
        };
        let profile = |email| {
            VerifiedProfile::from_userinfo(
                Provider::Google,
                "subject",
                email,
                &serde_json::json!({"name":"Full Name","given_name":"First Name","picture":"https://example.test/image"}),
            )
        };
        let pair = bound_session(
            &auth,
            Provider::Google,
            &profile("updated@example.test"),
            chrono_tz::UTC,
        )
        .await
        .ok()
        .unwrap();
        let pair = pair.unwrap();
        assert!(pair["access_token"].is_string() && pair["refresh_token"].is_string());
        let records: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM auth_sessions WHERE user_id='owner' AND refresh_enabled=1",
        )
        .fetch_one(&auth.store.0)
        .await
        .unwrap();
        assert_eq!(records, 1);
    }
}
