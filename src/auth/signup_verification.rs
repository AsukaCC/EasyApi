use crate::Store;
use chrono::{DateTime, Utc};
use hmac::{Hmac, Mac};
use sha2::Sha256;
use std::time::SystemTime;
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

const COOLDOWN_US: i64 = 60_000_000;
const TTL_US: i64 = 15 * COOLDOWN_US;
const MAX_ATTEMPTS: i64 = 5;

#[derive(Debug, PartialEq, Eq)]
pub enum VerificationCodeError {
    Invalid,
    Cooldown,
    Attempts,
    Unavailable,
}
impl From<sqlx::Error> for VerificationCodeError {
    fn from(_: sqlx::Error) -> Self {
        Self::Unavailable
    }
}

pub struct DeliveryCode(Zeroizing<String>);
impl DeliveryCode {
    pub fn for_delivery(&self) -> &str {
        &self.0
    }
    pub(super) fn generate() -> Result<Self, VerificationCodeError> {
        let mut code = Zeroizing::new(String::with_capacity(6));
        while code.len() < 6 {
            let mut bytes = [0; 8];
            getrandom::fill(&mut bytes).map_err(|_| VerificationCodeError::Unavailable)?;
            for byte in bytes {
                if byte < 250 {
                    code.push(char::from(b'0' + byte % 10));
                }
                if code.len() == 6 {
                    break;
                }
            }
        }
        Ok(Self(code))
    }
}

fn tag(key: &[u8; 32], parts: &[&[u8]]) -> [u8; 32] {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("fixed-size key");
    for part in parts {
        mac.update(part);
    }
    mac.finalize().into_bytes().into()
}

impl Store {
    pub(super) fn verification_address(&self, email: &str) -> [u8; 32] {
        // Go lowercases the literal address; aliases are distinct delivery targets.
        let email: String = email
            .chars()
            .filter_map(|c| c.to_lowercase().next())
            .collect();
        tag(&self.1.email_verification, &[b"address", email.as_bytes()])
    }
    pub(super) fn verification_tag(&self, address: &[u8; 32], issued: i64, code: &str) -> [u8; 32] {
        tag(
            &self.1.email_verification,
            &[b"code", address, &issued.to_be_bytes(), code.as_bytes()],
        )
    }
    pub async fn issue_signup_code(
        &self,
        email: &str,
    ) -> Result<DeliveryCode, VerificationCodeError> {
        let address = self.verification_address(email);
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let now = DateTime::<Utc>::from(SystemTime::now()).timestamp_micros();
        let code = DeliveryCode::generate()?;
        let mac = self.verification_tag(&address, now, code.for_delivery());
        let result=sqlx::query("INSERT INTO signup_verification_codes(address_key,code_mac,issued_us) VALUES(?,?,?) ON CONFLICT(address_key) DO UPDATE SET code_mac=excluded.code_mac,issued_us=excluded.issued_us,attempts=0 WHERE signup_verification_codes.issued_us<=?")
            .bind(&address[..]).bind(&mac[..]).bind(now).bind(now-COOLDOWN_US).execute(&mut *tx).await?;
        if result.rows_affected() == 0 {
            return Err(VerificationCodeError::Cooldown);
        }
        sqlx::query("DELETE FROM signup_verification_codes WHERE address_key IN (SELECT address_key FROM signup_verification_codes WHERE issued_us<=? ORDER BY issued_us LIMIT 128)")
            .bind(now-TTL_US).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(code)
    }
    pub async fn consume_signup_code(
        &self,
        email: &str,
        code: &str,
    ) -> Result<(), VerificationCodeError> {
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let outcome = self.consume_signup_code_on(&mut tx, email, code).await;
        if !matches!(outcome, Err(VerificationCodeError::Unavailable)) {
            tx.commit().await?;
        }
        outcome
    }
    pub(super) async fn consume_signup_code_on(
        &self,
        db: &mut sqlx::SqliteConnection,
        email: &str,
        code: &str,
    ) -> Result<(), VerificationCodeError> {
        let address = self.verification_address(email);
        let now = DateTime::<Utc>::from(SystemTime::now()).timestamp_micros();
        let row:Option<(Vec<u8>,i64,i64)>=sqlx::query_as("SELECT code_mac,issued_us,attempts FROM signup_verification_codes WHERE address_key=? AND issued_us>?")
            .bind(&address[..]).bind(now-TTL_US).fetch_optional(&mut *db).await?;
        let Some((expected, issued, attempts)) = row else {
            return Err(VerificationCodeError::Invalid);
        };
        if attempts >= MAX_ATTEMPTS {
            return Err(VerificationCodeError::Attempts);
        }
        let supplied = self.verification_tag(&address, issued, code);
        if bool::from(expected.as_slice().ct_eq(&supplied)) {
            sqlx::query("DELETE FROM signup_verification_codes WHERE address_key=?")
                .bind(&address[..])
                .execute(&mut *db)
                .await?;
            Ok(())
        } else {
            sqlx::query(
                "UPDATE signup_verification_codes SET attempts=attempts+1 WHERE address_key=?",
            )
            .bind(&address[..])
            .execute(&mut *db)
            .await?;
            Err(if attempts + 1 == MAX_ATTEMPTS {
                VerificationCodeError::Attempts
            } else {
                VerificationCodeError::Invalid
            })
        }
    }
}
