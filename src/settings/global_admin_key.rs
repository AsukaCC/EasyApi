//! Compatibility with the retired single global administrator key.
use super::{scoped_keys, smtp};
use crate::{
    Store,
    auth::{AdminProof, Error},
};
use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use chacha20poly1305::{
    XNonce,
    aead::{Aead, Payload},
};
use hmac::{Hmac, Mac};
use serde_json::json;
use sha2::Sha256;
use sqlx::SqliteConnection;
use subtle::ConstantTimeEq;

const MASK_AAD: &[u8] = b"EasyApi/global-admin-key/display/v1";
pub(super) fn routes() -> Router<Store> {
    Router::new()
        .route(
            "/api/v1/admin/settings/admin-api-key",
            get(status).delete(remove),
        )
        .route(
            "/api/v1/admin/settings/admin-api-key/regenerate",
            axum::routing::post(rotate),
        )
}
fn mask(raw: &str) -> String {
    let b = raw.as_bytes();
    if b.len() <= 14 {
        return raw.to_owned();
    }
    format!(
        "{}...{}",
        String::from_utf8_lossy(&b[..10]),
        String::from_utf8_lossy(&b[b.len() - 4..])
    )
}
impl Store {
    pub(crate) fn global_admin_digest(&self, raw: &[u8]) -> [u8; 32] {
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.1.key_index).expect("32-byte key");
        mac.update(b"EasyApi/global-admin-key/auth/v1\0");
        mac.update(raw);
        mac.finalize().into_bytes().into()
    }
    pub(crate) async fn global_admin_owner(
        db: &mut SqliteConnection,
        tag: &[u8; 32],
    ) -> Result<String, Error> {
        let record:Option<(Vec<u8>,Option<String>)>=sqlx::query_as(
            "SELECT digest,(SELECT id FROM users WHERE role='admin' AND status='active' AND deleted_at IS NULL ORDER BY id LIMIT 1)
             FROM global_admin_key WHERE singleton=1 AND digest IS NOT NULL")
            .fetch_optional(db).await?;
        let (digest, owner) = record.ok_or(Error::InvalidAdminKey)?;
        if !bool::from(tag.as_slice().ct_eq(&digest)) {
            return Err(Error::InvalidAdminKey);
        }
        owner.ok_or(Error::NoGlobalAdmin)
    }
    fn mask_envelope(&self, raw: &str) -> Result<Vec<u8>, Error> {
        smtp::seal_setting(self, MASK_AAD, &mask(raw)).map_err(|_| Error::Unavailable)
    }
    fn read_mask(&self, envelope: &[u8]) -> Result<String, Error> {
        let (nonce, ct) = envelope.split_at_checked(24).ok_or(Error::Unavailable)?;
        let raw = self
            .1
            .smtp
            .decrypt(
                XNonce::from_slice(nonce),
                Payload {
                    aad: MASK_AAD,
                    msg: ct,
                },
            )
            .map_err(|_| Error::Unavailable)?;
        String::from_utf8(raw).map_err(|_| Error::Unavailable)
    }
    #[cfg(feature = "legacy-postgres")]
    pub async fn import_legacy_global_admin_key(
        &self,
        db: &mut SqliteConnection,
        source: &str,
        raw: &str,
    ) -> anyhow::Result<()> {
        let digest = (!raw.is_empty()).then(|| self.global_admin_digest(raw.as_bytes()));
        let envelope = digest
            .map(|_| self.mask_envelope(raw))
            .transpose()
            .map_err(|_| anyhow::anyhow!("cannot protect global key display"))?;
        sqlx::query("INSERT INTO global_admin_key(singleton,source_id,digest,mask_envelope) VALUES(1,?,?,?) ON CONFLICT(singleton) DO NOTHING")
            .bind(source).bind(digest.as_ref().map(|t|t.as_slice())).bind(envelope).execute(&mut *db).await?;
        let (origin, saved, sealed): (String, Option<Vec<u8>>, Option<Vec<u8>>) = sqlx::query_as(
            "SELECT source_id,digest,mask_envelope FROM global_admin_key WHERE singleton=1",
        )
        .fetch_one(db)
        .await?;
        let display = sealed
            .as_deref()
            .map(|e| self.read_mask(e))
            .transpose()
            .map_err(|_| anyhow::anyhow!("cannot read global key display"))?;
        anyhow::ensure!(
            origin == source
                && saved.as_deref() == digest.as_ref().map(|d| d.as_slice())
                && display == digest.map(|_| mask(raw)),
            "global administrator key conflicts with candidate"
        );
        Ok(())
    }
}
async fn envelope(db: &mut SqliteConnection) -> Result<Option<Vec<u8>>, Error> {
    let (captured, native, display): (bool, bool, Option<Vec<u8>>) = sqlx::query_as(
        "SELECT EXISTS(SELECT 1 FROM global_admin_key),
        coalesce((SELECT native_dispatch FROM installation WHERE singleton=1),1),
        (SELECT mask_envelope FROM global_admin_key WHERE singleton=1)",
    )
    .fetch_one(db)
    .await?;
    if !native && !captured {
        return Err(Error::Unavailable);
    }
    Ok(display)
}
async fn status(State(store): State<Store>, h: HeaderMap) -> Result<Response, Error> {
    let proof = AdminProof::Session(store.jwt_admin_claims(&h)?);
    let mut tx = store.0.begin().await?;
    Store::admin_on(&mut tx, &proof).await?;
    let display = envelope(&mut tx)
        .await?
        .map(|e| store.read_mask(&e))
        .transpose()?;
    tx.commit().await?;
    Ok(crate::proxies::success(
        json!({"exists":display.is_some(),"masked_key":display.unwrap_or_default()}),
    ))
}
async fn rotate(State(store): State<Store>, h: HeaderMap) -> Result<Response, Error> {
    let proof = AdminProof::Session(store.jwt_admin_claims(&h)?);
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    if let Err(resp) = scoped_keys::check_write(&mut tx, &proof).await {
        return Ok(resp);
    }
    if envelope(&mut tx).await?.is_none() {
        return Ok((
            StatusCode::FORBIDDEN,
            Json(json!({"code":403,"message":"旧版密钥已停止新建，请创建权限管理密钥"})),
        )
            .into_response());
    }
    let mut random = zeroize::Zeroizing::new([0; 32]);
    getrandom::fill(random.as_mut()).map_err(|_| Error::Unavailable)?;
    let raw = zeroize::Zeroizing::new(format!("admin-{}", hex::encode(random.as_slice())));
    sqlx::query("UPDATE global_admin_key SET digest=?,mask_envelope=? WHERE singleton=1")
        .bind(store.global_admin_digest(raw.as_bytes()).as_slice())
        .bind(store.mask_envelope(&raw)?)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(crate::proxies::success(json!({"key":raw.as_str()})))
}
async fn remove(State(store): State<Store>, h: HeaderMap) -> Result<Response, Error> {
    let proof = AdminProof::Session(store.jwt_admin_claims(&h)?);
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    if let Err(resp) = scoped_keys::check_write(&mut tx, &proof).await {
        return Ok(resp);
    }
    envelope(&mut tx).await?;
    sqlx::query("UPDATE global_admin_key SET digest=NULL,mask_envelope=NULL WHERE singleton=1")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(crate::proxies::success(
        json!({"message":"Admin API key deleted"}),
    ))
}
