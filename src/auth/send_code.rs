use super::{Auth, Error, rate::ClientIp, signup_email::SignupEmailError, success};
use crate::{Store, VerificationCodeError, settings::captcha::action::Proof};
use axum::{
    Extension, Json,
    extract::{State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::hash::{BuildHasher, RandomState};
use std::sync::Arc;
use tokio::sync::{Mutex, mpsc};

pub(super) struct Job {
    email: String,
    chinese: Option<bool>,
    reset: Option<ResetMail>,
}

struct ResetMail {
    owner: String,
    frontend: reqwest::Url,
}

impl ResetMail {
    async fn deliver(self, store: &Store, email: String, chinese: bool) -> anyhow::Result<()> {
        let cooling: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM password_reset_deliveries WHERE user_id=? AND sent_at>unixepoch()-30)")
            .bind(&self.owner).fetch_one(&store.0).await?;
        if cooling {
            return Ok(());
        }
        let token = store
            .issue_password_reset_token(&self.owner, &email)
            .await?;
        let mut url = self.frontend;
        url.path_segments_mut()
            .map_err(|_| anyhow::anyhow!("invalid frontend URL"))?
            .pop_if_empty()
            .push("reset-password");
        url.set_query(None);
        url.set_fragment(None);
        url.query_pairs_mut()
            .append_pair("email", &email)
            .append_pair("token", token.as_str());
        crate::settings::deliver_reset(store, email, chinese, url.into())
            .await
            .map_err(anyhow::Error::msg)?;
        sqlx::query("INSERT INTO password_reset_deliveries VALUES (?,unixepoch()) ON CONFLICT(user_id) DO UPDATE SET sent_at=excluded.sent_at")
            .bind(self.owner).execute(&store.0).await?;
        Ok(())
    }
}

// The first recognized tag wins regardless of the q parameter, as in the Go service.
pub(crate) fn chinese_locale(header: &str) -> bool {
    header
        .split(',')
        .find_map(|part| {
            let tag = part.split(';').next()?.trim().to_ascii_lowercase();
            if tag == "cn" || tag.starts_with("zh") {
                Some(true)
            } else if tag.starts_with("en") {
                Some(false)
            } else {
                None
            }
        })
        .unwrap_or(false)
}

fn email_locale_key(email: &str) -> Option<String> {
    use sha2::{Digest, Sha256};
    let email = crate::user_directory::normalized(email);
    (!email.is_empty()).then(|| {
        format!(
            "notification_email_locale:email:{}",
            hex::encode(Sha256::digest(email.as_bytes()))
        )
    })
}

impl Store {
    pub(crate) async fn remember_mail_locale(
        db: &mut sqlx::SqliteConnection,
        user: &str,
        language: &str,
    ) -> Result<bool, sqlx::Error> {
        if language.trim().is_empty() {
            return Ok(false);
        }
        let email: String =
            sqlx::query_scalar("SELECT email FROM users WHERE id=? AND deleted_at IS NULL")
                .bind(user)
                .fetch_one(&mut *db)
                .await?;
        let locale = if chinese_locale(language) { "zh" } else { "en" };
        let changed = sqlx::query(
            "INSERT INTO notification_email_locales(name,value)
             SELECT name,? FROM (SELECT ? AS name UNION ALL SELECT ?) WHERE name IS NOT NULL
             ON CONFLICT(name) DO UPDATE SET value=excluded.value WHERE value<>excluded.value",
        )
        .bind(locale)
        .bind(format!("notification_email_locale:user:{user}"))
        .bind(email_locale_key(&email))
        .execute(db)
        .await?;
        Ok(changed.rows_affected() > 0)
    }

    pub(crate) async fn user_mail_chinese(&self, user: &str, email: &str) -> bool {
        let locale = sqlx::query_scalar::<_, String>(
            "SELECT value FROM notification_email_locales WHERE name=?",
        )
        .bind(format!("notification_email_locale:user:{user}"))
        .fetch_optional(&self.0)
        .await
        .ok()
        .flatten();
        match locale.filter(|s| !s.trim().is_empty()) {
            Some(s) => chinese_locale(&s),
            None => self.mail_chinese(email).await,
        }
    }
    pub(crate) async fn mail_chinese(&self, email: &str) -> bool {
        let Some(key) = email_locale_key(email) else {
            return false;
        };
        sqlx::query_scalar::<_, String>("SELECT value FROM notification_email_locales WHERE name=?")
            .bind(key)
            .fetch_optional(&self.0)
            .await
            .ok()
            .flatten()
            .is_some_and(|v| chinese_locale(&v))
    }
}

async fn workers(store: &Store) -> mpsc::Sender<Job> {
    let (sender, receiver) = mpsc::channel::<Job>(100);
    let receiver = Arc::new(Mutex::new(receiver));
    // Bound the lock count while serializing issuance and delivery for each owner.
    let locks: Arc<[Mutex<()>; 64]> = Arc::new(std::array::from_fn(|_| Mutex::new(())));
    let hash = RandomState::new();
    for _ in 0..3 {
        let locks = locks.clone();
        let hash = hash.clone();
        let receiver = receiver.clone();
        let store = store.clone();
        tokio::spawn(async move {
            loop {
                let job = receiver.lock().await.recv().await;
                let Some(job) = job else { break };
                let chinese = match job.chinese {
                    Some(value) => value,
                    None => store.mail_chinese(&job.email).await,
                };
                if let Some(reset) = job.reset {
                    let index = hash.hash_one(&reset.owner) as usize % locks.len();
                    let _guard = locks[index].lock().await;
                    if reset.deliver(&store, job.email, chinese).await.is_err() {
                        eprintln!("password reset delivery failed");
                    }
                    continue;
                }
                match store.issue_signup_code(&job.email).await {
                    Ok(code) => {
                        if let Err(reason) =
                            crate::settings::deliver_code(&store, job.email, chinese, code).await
                        {
                            eprintln!("verification email delivery failed: {reason}");
                        }
                    }
                    Err(VerificationCodeError::Cooldown) => {}
                    Err(_) => eprintln!("verification code issuance failed"),
                }
            }
        });
    }
    sender
}

impl IntoResponse for SignupEmailError {
    fn into_response(self) -> Response {
        use StatusCode as S;
        let (status, reason, message) = match self {
            Self::Reserved => (S::BAD_REQUEST, "EMAIL_RESERVED", "email is reserved"),
            Self::Exists => (S::CONFLICT, "EMAIL_EXISTS", "email already exists"),
            Self::Blocked => (S::BAD_REQUEST, "EMAIL_BLOCKED", "this email address is not allowed"),
            Self::DomainLimit => (S::BAD_REQUEST, "EMAIL_DOMAIN_REGISTRATION_LIMIT", "this email domain cannot register another account; use a mainstream email or contact support to add the enterprise domain"),
            Self::Suffix(list) => return (S::BAD_REQUEST, Json(json!({"code":400,"reason":"EMAIL_SUFFIX_NOT_ALLOWED","message":format!("email suffix is not allowed, allowed suffixes: {}",list.join(", ")),"metadata":{"allowed_suffixes":list.join(","),"allowed_suffix_count":list.len().to_string()}}))).into_response(),
            Self::Unavailable => return Error::Unavailable.into_response(),
        };
        (
            status,
            Json(json!({"code":status.as_u16(),"reason":reason,"message":message})),
        )
            .into_response()
    }
}

#[derive(Deserialize)]
pub(super) struct Input {
    email: String,
    #[serde(flatten)]
    proof: Proof,
}

impl Store {
    async fn check_code_recipient(&self, email: &str) -> Result<(), Error> {
        let mut tx = self.0.begin().await?;
        let enabled: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM registration_settings WHERE name='registration_enabled' AND value='true')").fetch_one(&mut *tx).await?;
        if !enabled {
            return Err(Error::RegistrationDisabled);
        }
        Store::check_signup_inbox(&mut tx, email)
            .await
            .map_err(Error::SignupEmail)?;
        tx.commit().await?;
        Ok(())
    }
    pub(super) async fn backend_registration_guard(&self) -> Result<(), Error> {
        let backend: bool =
            sqlx::query_scalar("SELECT backend_mode_enabled FROM panel_settings WHERE singleton=1")
                .fetch_one(&self.0)
                .await?;
        if backend {
            Err(Error::BackendRegistration)
        } else {
            Ok(())
        }
    }
}

async fn recipient(
    auth: &Auth,
    ip: std::net::IpAddr,
    headers: &HeaderMap,
    body: Result<Json<Input>, JsonRejection>,
) -> Result<(String, Option<bool>), Error> {
    auth.store.backend_registration_guard().await?;
    let Input { email, proof } = body.map_err(|_| Error::BadInput)?.0;
    if email.len() > 254
        || email.contains(['\r', '\n'])
        || !email_address::EmailAddress::is_valid(&email)
    {
        return Err(Error::BadInput);
    }
    auth.store.verify_auth_captcha(proof, ip).await?;
    let chinese = headers
        .get(header::ACCEPT_LANGUAGE)
        .and_then(|v| v.to_str().ok())
        .filter(|v| !v.trim().is_empty())
        .map(chinese_locale);
    Ok((email, chinese))
}

pub(super) async fn queue_verify_code(
    auth: &Auth,
    email: String,
    chinese: Option<bool>,
) -> Result<(), Error> {
    auth.mail
        .get_or_init(|| workers(&auth.store))
        .await
        .try_send(Job {
            email,
            chinese,
            reset: None,
        })
        .map_err(|_| Error::MailQueue)
}

pub(super) async fn handle(
    State(auth): State<Auth>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    headers: HeaderMap,
    body: Result<Json<Input>, JsonRejection>,
) -> Result<Json<Value>, Error> {
    let (email, chinese) = recipient(&auth, ip, &headers, body).await?;
    auth.store.check_code_recipient(&email).await?;
    queue_verify_code(&auth, email, chinese).await?;
    Ok(success(
        json!({"message":"Verification code sent successfully","countdown":60}),
    ))
}

pub(super) async fn forgot(
    State(auth): State<Auth>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    deployed: Option<Extension<crate::FrontendUrl>>,
    headers: HeaderMap,
    body: Result<Json<Input>, JsonRejection>,
) -> Result<Json<Value>, Error> {
    let (email, chinese) = recipient(&auth, ip, &headers, body).await?;
    let stored = auth.store.stored_frontend_url().await.unwrap_or_default();
    let base = if stored.trim().is_empty() {
        deployed
            .as_ref()
            .map(|v| v.0.as_str())
            .ok_or(Error::ResetUnconfigured)?
    } else {
        stored.trim()
    };
    let frontend = reqwest::Url::parse(base)
        .ok()
        .filter(|u| matches!(u.scheme(), "http" | "https") && u.host().is_some())
        .ok_or(Error::ResetUnconfigured)?;
    auth.store.check_password_reset_enabled().await?;
    if let Ok(Some(user)) = auth.store.login_identity(&email).await
        && user.status == "active"
    {
        let _ = auth
            .mail
            .get_or_init(|| workers(&auth.store))
            .await
            .try_send(Job {
                email,
                chinese,
                reset: Some(ResetMail {
                    owner: user.id,
                    frontend,
                }),
            });
    }
    Ok(success(
        json!({"message":"If your email is registered, you will receive a password reset link shortly."}),
    ))
}
