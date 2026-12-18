use super::{Auth, Claims, Error, repo::backend_restricts, success};
use crate::{DeliveryCode, Store};
use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::{Duration, SystemTime};
use subtle::ConstantTimeEq;

#[derive(Clone, Copy)]
pub(crate) enum Failure {
    Invalid,
    Attempts,
    Cooldown,
    UserRate,
    Full,
    Unconfigured,
}
impl Failure {
    pub(super) fn parts(self) -> (StatusCode, &'static str, &'static str) {
        match self {
            Self::Invalid => (
                StatusCode::BAD_REQUEST,
                "INVALID_VERIFY_CODE",
                "invalid or expired verification code",
            ),
            Self::Attempts => (
                StatusCode::TOO_MANY_REQUESTS,
                "VERIFY_CODE_MAX_ATTEMPTS",
                "too many failed attempts, please request a new code",
            ),
            Self::Cooldown => (
                StatusCode::TOO_MANY_REQUESTS,
                "VERIFY_CODE_TOO_FREQUENT",
                "please wait before requesting a new code",
            ),
            Self::UserRate => (
                StatusCode::TOO_MANY_REQUESTS,
                "NOTIFY_CODE_USER_RATE_LIMIT",
                "too many verification codes requested, please try again later",
            ),
            Self::Full => (
                StatusCode::BAD_REQUEST,
                "TOO_MANY_NOTIFY_EMAILS",
                "maximum 3 notification emails allowed",
            ),
            Self::Unconfigured => (
                StatusCode::SERVICE_UNAVAILABLE,
                "EMAIL_NOT_CONFIGURED",
                "email service not configured",
            ),
        }
    }
}
const MINUTE: i64 = 60_000_000;
fn now_us() -> i64 {
    chrono::DateTime::<chrono::Utc>::from(SystemTime::now()).timestamp_micros()
}

#[derive(Deserialize)]
pub(super) struct Address {
    email: String,
}
#[derive(Deserialize)]
pub(super) struct Verify {
    email: String,
    code: String,
}

struct Reservation {
    address: [u8; 32],
    token: String,
}

impl Store {
    fn notice_address(&self, email: &str) -> [u8; 32] {
        self.verification_address(&format!("notify\0{email}"))
    }
    async fn reserve_notice_code(&self, owner: &str, email: &str) -> Result<Reservation, Error> {
        let address = self.notice_address(email);
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let now = now_us();
        sqlx::query("DELETE FROM notify_email_sends WHERE until_us<=?")
            .bind(now)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM notify_email_user_rates WHERE until_us<=?")
            .bind(now)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM notify_email_codes WHERE issued_us<=?")
            .bind(now - 15 * MINUTE)
            .execute(&mut *tx)
            .await?;
        let cooling:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM notify_email_sends WHERE address_key=?1) OR EXISTS(SELECT 1 FROM notify_email_codes WHERE address_key=?1 AND issued_us>?2)")
            .bind(address.as_slice()).bind(now-MINUTE).fetch_one(&mut *tx).await?;
        if cooling {
            return Err(Error::NoticeCode(Failure::Cooldown));
        }
        let count:i64=sqlx::query_scalar("SELECT coalesce((SELECT sends FROM notify_email_user_rates WHERE owner=?1),0)+(SELECT count(*) FROM notify_email_sends WHERE owner=?1)")
            .bind(owner).fetch_one(&mut *tx).await?;
        if count >= 5 {
            return Err(Error::NoticeCode(Failure::UserRate));
        }
        let token = uuid::Uuid::now_v7().to_string();
        sqlx::query("INSERT INTO notify_email_sends VALUES(?,?,?,?)")
            .bind(address.as_slice())
            .bind(owner)
            .bind(&token)
            .bind(now + 2 * MINUTE)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(Reservation { address, token })
    }

    async fn finish_notice_code(
        &self,
        send: &Reservation,
        code: Option<&DeliveryCode>,
    ) -> Result<(), Error> {
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let now = now_us();
        let owner: String = sqlx::query_scalar(
            "DELETE FROM notify_email_sends WHERE address_key=? AND token=? RETURNING owner",
        )
        .bind(send.address.as_slice())
        .bind(&send.token)
        .fetch_one(&mut *tx)
        .await?;
        if let Some(code) = code {
            let mac = self.verification_tag(&send.address, now, code.for_delivery());
            sqlx::query("INSERT INTO notify_email_codes VALUES(?,?,?,0) ON CONFLICT(address_key) DO UPDATE SET code_mac=excluded.code_mac,issued_us=excluded.issued_us,attempts=0")
                .bind(send.address.as_slice()).bind(mac.as_slice()).bind(now).execute(&mut *tx).await?;
            sqlx::query("INSERT INTO notify_email_user_rates VALUES(?,1,?) ON CONFLICT(owner) DO UPDATE SET sends=CASE WHEN until_us<=? THEN 1 ELSE sends+1 END,until_us=excluded.until_us")
                .bind(owner).bind(now+10*MINUTE).bind(now).execute(&mut *tx).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    async fn confirm_notice_code(&self, claims: &Claims, input: Verify) -> Result<Value, Error> {
        let address = self.notice_address(&input.email);
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let mut user = Self::access_on(&mut tx, claims).await?;
        if backend_restricts(&mut tx, &user.role).await? {
            return Err(Error::BackendSelfService);
        }
        let row:Option<(Vec<u8>,i64,i64)>=sqlx::query_as("SELECT code_mac,issued_us,attempts FROM notify_email_codes WHERE address_key=? AND issued_us>?")
            .bind(address.as_slice()).bind(now_us()-15*MINUTE).fetch_optional(&mut *tx).await?;
        let (mac, issued, attempts) = row.ok_or(Error::NoticeCode(Failure::Invalid))?;
        if attempts >= 5 {
            return Err(Error::NoticeCode(Failure::Attempts));
        }
        if !bool::from(
            mac.as_slice()
                .ct_eq(&self.verification_tag(&address, issued, &input.code)),
        ) {
            sqlx::query("UPDATE notify_email_codes SET attempts=attempts+1 WHERE address_key=?")
                .bind(address.as_slice())
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            return Err(Error::NoticeCode(if attempts == 4 {
                Failure::Attempts
            } else {
                Failure::Invalid
            }));
        }
        sqlx::query("DELETE FROM notify_email_codes WHERE address_key=?")
            .bind(address.as_slice())
            .execute(&mut *tx)
            .await?;
        let mut entries = crate::user_directory::NoticePreferences::for_owner(&mut tx, &user.id)
            .await
            .map_err(|_| Error::Unavailable)?
            .ok_or(Error::Unavailable)?
            .emails()
            .map_err(|_| Error::Unavailable)?;
        let pattern = regex::Regex::new(&format!(r"(?i)\A{}\z", regex::escape(&input.email)))
            .map_err(|_| Error::BadInput)?;
        let changed = if let Some(entry) = entries
            .iter_mut()
            .find(|v| v["email"].as_str().is_some_and(|s| pattern.is_match(s)))
        {
            let changed = entry["verified"] != true;
            entry["verified"] = true.into();
            changed
        } else {
            if entries.len() >= 3 {
                tx.commit().await?;
                return Err(Error::NoticeCode(Failure::Full));
            }
            entries.push(json!({"email":input.email,"verified":true,"disabled":false}));
            true
        };
        if changed {
            sqlx::query("UPDATE user_directory_profiles SET notice_emails=? WHERE user_id=?")
                .bind(Value::Array(entries).to_string())
                .bind(&user.id)
                .execute(&mut *tx)
                .await?;
            user.updated_at=sqlx::query_scalar("UPDATE users SET updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=? RETURNING updated_at").bind(&user.id).fetch_one(&mut *tx).await?;
        }
        let profile = self.owner_profile(&mut tx, &user).await?;
        tx.commit().await?;
        Ok(profile)
    }
}

pub(super) async fn send(
    State(auth): State<Auth>,
    headers: HeaderMap,
    body: Result<Json<Address>, JsonRejection>,
) -> Result<Json<Value>, Error> {
    let claims = auth.store.claims(&headers)?;
    auth.store.session_identity(&claims).await?;
    let email = body.map_err(|_| Error::BadInput)?.0.email;
    if !crate::user_directory::valid_email(&email) {
        return Err(Error::BadInput);
    }
    let code = DeliveryCode::generate().map_err(|_| Error::Unavailable)?;
    let send = auth
        .store
        .reserve_notice_code(&claims.user_id, &email)
        .await?;
    let deliver = async {
        let chinese = match headers
            .get("accept-language")
            .and_then(|v| v.to_str().ok())
            .filter(|v| !v.trim().is_empty())
        {
            Some(v) => super::chinese_locale(v),
            None => auth.store.user_mail_chinese(&claims.user_id, &email).await,
        };
        let (subject, html) =
            crate::settings::notice_verification(&auth.store, &email, code.for_delivery(), chinese)
                .await?;
        crate::settings::deliver_prepared(&auth.store, email, subject, html)
            .await
            .map_err(|e| {
                if e == "SMTP host is required" {
                    Error::NoticeCode(Failure::Unconfigured)
                } else {
                    Error::Unavailable
                }
            })
    };
    let result = tokio::time::timeout(Duration::from_secs(90), deliver)
        .await
        .unwrap_or(Err(Error::Unavailable));
    auth.store
        .finish_notice_code(&send, result.is_ok().then_some(&code))
        .await?;
    result?;
    Ok(success(
        json!({"message":"Verification code sent successfully"}),
    ))
}

pub(super) async fn verify(
    State(auth): State<Auth>,
    headers: HeaderMap,
    body: Result<Json<Verify>, JsonRejection>,
) -> Result<Json<Value>, Error> {
    let claims = auth.store.claims(&headers)?;
    auth.store.session_identity(&claims).await?;
    let input = body.map_err(|_| Error::BadInput)?.0;
    if !crate::user_directory::valid_email(&input.email) || input.code.chars().count() != 6 {
        return Err(Error::BadInput);
    }
    Ok(success(
        auth.store.confirm_notice_code(&claims, input).await?,
    ))
}
