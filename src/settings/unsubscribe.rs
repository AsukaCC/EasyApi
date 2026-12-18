use super::Error;
use crate::Store;
use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
    response::{Html, IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chacha20poly1305::{
    XNonce,
    aead::{Aead, Payload},
};
use hmac::{Hmac, Mac};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;
use zeroize::Zeroizing;

#[cfg(test)]
mod tests;

impl Store {
    pub(crate) async fn unsubscribe_url(
        &self,
        email: &str,
        event: &str,
    ) -> anyhow::Result<Zeroizing<String>> {
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let secret = match self
            .unsubscribe_secret(&mut tx)
            .await
            .map_err(|_| anyhow::anyhow!("cannot read unsubscribe setting"))?
        {
            Some(secret) => secret,
            None => {
                let mut raw = Zeroizing::new([0u8; 32]);
                getrandom::fill(raw.as_mut_slice())?;
                let key = Zeroizing::new(URL_SAFE_NO_PAD.encode(raw.as_slice()));
                let sealed = super::smtp::seal_setting(
                    self,
                    Self::UNSUBSCRIBE_SECRET_SETTING.as_bytes(),
                    &key,
                )
                .map_err(|_| anyhow::anyhow!("cannot seal unsubscribe setting"))?;
                sqlx::query("INSERT INTO email_unsubscribe_secret VALUES(1,?)")
                    .bind(sealed)
                    .execute(&mut *tx)
                    .await?;
                Zeroizing::new(key.as_bytes().to_vec())
            }
        };
        let (api, frontend): (String, String) = sqlx::query_as(
            "SELECT api_base_url,frontend_url FROM panel_settings WHERE singleton=1",
        )
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        let base = [api.trim(), frontend.trim()]
            .into_iter()
            .find(|s| !s.is_empty())
            .unwrap_or("")
            .trim_end_matches('/');
        let expiry = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now())
            .timestamp()
            + 365 * 86400;
        let claims = serde_json::json!({"event":event,"email":email.trim(),"exp":expiry});
        let payload = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&claims)?);
        let mut mac = Hmac::<Sha256>::new_from_slice(&secret)?;
        mac.update(payload.as_bytes());
        let signature = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
        let url = format!("{base}/api/v1/settings/email-unsubscribe?token={payload}.{signature}");
        anyhow::ensure!(
            url.starts_with('/')
                || reqwest::Url::parse(&url)
                    .is_ok_and(|u| matches!(u.scheme(), "http" | "https" | "mailto")),
            "invalid unsubscribe URL"
        );
        Ok(Zeroizing::new(url))
    }
    pub const UNSUBSCRIBE_SECRET_SETTING: &'static str = "notification_email_unsubscribe_secret";

    async fn save_unsubscribe(
        db: &mut SqliteConnection,
        event: &str,
        email: &str,
    ) -> Result<(), Error> {
        sqlx::query("INSERT INTO notification_email_history(name,value) VALUES(?,'unsubscribed') ON CONFLICT(name) DO UPDATE SET value=excluded.value")
            .bind(preference_key(event,email)).execute(db).await?;
        Ok(())
    }

    async fn unsubscribe_secret(
        &self,
        db: &mut SqliteConnection,
    ) -> Result<Option<Zeroizing<Vec<u8>>>, Error> {
        let blob: Option<Vec<u8>> =
            sqlx::query_scalar("SELECT envelope FROM email_unsubscribe_secret WHERE singleton=1")
                .fetch_optional(db)
                .await?;
        blob.map(|blob| {
            let (nonce, msg) = blob.split_at_checked(24).ok_or(Error::Unavailable)?;
            self.1
                .smtp
                .decrypt(
                    XNonce::from_slice(nonce),
                    Payload {
                        aad: Self::UNSUBSCRIBE_SECRET_SETTING.as_bytes(),
                        msg,
                    },
                )
                .map(Zeroizing::new)
                .map_err(|_| Error::Unavailable)
        })
        .transpose()
    }

    #[cfg(any(feature = "legacy-postgres", test))]
    pub async fn import_unsubscribe_secret(
        &self,
        db: &mut SqliteConnection,
        raw: &str,
    ) -> anyhow::Result<()> {
        let value = raw.trim();
        if !value.is_empty() {
            let blob =
                super::smtp::seal_setting(self, Self::UNSUBSCRIBE_SECRET_SETTING.as_bytes(), value)
                    .map_err(|_| anyhow::anyhow!("cannot seal unsubscribe setting"))?;
            sqlx::query("INSERT INTO email_unsubscribe_secret VALUES(1,?) ON CONFLICT(singleton) DO NOTHING")
                .bind(blob).execute(&mut *db).await?;
        }
        let saved = self
            .unsubscribe_secret(db)
            .await
            .map_err(|_| anyhow::anyhow!("cannot read unsubscribe setting"))?;
        anyhow::ensure!(
            saved.as_ref().map_or(&[][..], |s| s.as_slice()) == value.as_bytes(),
            "candidate unsubscribe setting conflicts with source"
        );
        Ok(())
    }
}

pub(crate) fn preference_key(event: &str, email: &str) -> String {
    let email = crate::user_directory::normalized(email);
    let hash = Sha256::digest(format!("{event}\0{email}").as_bytes());
    format!("notification_email_preference:v2:{}", hex::encode(hash))
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Claims {
    email: String,
    event: String,
    exp: i64,
}

#[derive(Deserialize, Default)]
pub(super) struct Input {
    #[serde(default)]
    token: String,
}

fn bad(message: &str) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(serde_json::json!({"code":400,"message":message})),
    )
        .into_response()
}

pub(super) async fn handle(
    State(store): State<Store>,
    Query(input): Query<Input>,
) -> Result<Response, Error> {
    let token = input.token.trim();
    if token.is_empty() {
        return Ok(bad("token is required"));
    }
    let Some((payload, signature)) = token
        .split_once('.')
        .filter(|(p, s)| !p.is_empty() && !s.is_empty() && !s.contains('.'))
    else {
        return Ok(bad("invalid unsubscribe token"));
    };
    let mut db = store.0.acquire().await?;
    let Some(secret) = store.unsubscribe_secret(&mut db).await? else {
        return Ok(bad("invalid unsubscribe token signature"));
    };
    let mut mac = Hmac::<Sha256>::new_from_slice(&secret).map_err(|_| Error::Unavailable)?;
    mac.update(payload.as_bytes());
    if !URL_SAFE_NO_PAD
        .decode(signature)
        .is_ok_and(|s| mac.verify_slice(&s).is_ok())
    {
        return Ok(bad("invalid unsubscribe token signature"));
    }
    let Some(claims) = URL_SAFE_NO_PAD
        .decode(payload)
        .ok()
        .and_then(|s| serde_json::from_slice::<Claims>(&s).ok())
    else {
        return Ok(bad("invalid unsubscribe token payload"));
    };
    let event = claims.event.trim().to_ascii_lowercase();
    if event.is_empty() || claims.email.trim().is_empty() {
        return Ok(bad("invalid unsubscribe token claims"));
    }
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp();
    if claims.exp <= now {
        return Ok(bad("unsubscribe token expired"));
    }
    if !matches!(
        event.as_str(),
        "balance.low" | "subscription.expiry_reminder"
    ) {
        let key = format!("notification_email_template:{event}:en");
        let known = Store::notification_template_keys().any(|k| k == key);
        return Ok(bad(&if known {
            format!("{event} is transactional and cannot be unsubscribed")
        } else {
            format!("unsupported email template event: {}", claims.event)
        }));
    }
    Store::save_unsubscribe(&mut db, &event, &claims.email).await?;
    let email = super::smtp::escape(&claims.email);
    Ok(Html(format!("<!doctype html><html><head><meta charset=\"utf-8\"><title>Unsubscribed</title></head><body style=\"font-family:-apple-system,BlinkMacSystemFont,Segoe UI,sans-serif;padding:32px;\"><h1>Unsubscribed</h1><p>You have unsubscribed <strong>{email}</strong> from <strong>{event}</strong> emails.</p></body></html>")).into_response())
}
