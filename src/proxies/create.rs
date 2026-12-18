mod receipt;
use super::{Error, Result, crypto, dto::Proxy, latency, repo};
use crate::{
    Store,
    auth::{Subject, keys::Keys},
};
use axum::http::{HeaderMap, StatusCode};
pub(crate) use receipt::Receipt;
use serde::Serialize;
use serde::de::{IgnoredAny, MapAccess, Visitor};
use serde_json::Value;
use sqlx::{Connection, SqliteConnection};

const RECEIPT_FAILURE: Error = Error::ProxyFailure(
    StatusCode::SERVICE_UNAVAILABLE,
    "IDEMPOTENCY_STORE_UNAVAILABLE",
    "idempotency store unavailable",
);
const BAD: Error = Error::Bad("Invalid request");
const INVALID_RECORD: Error =
    Error::ProxyFailure(StatusCode::INTERNAL_SERVER_ERROR, "", "internal error");

#[derive(Default, Serialize)]
pub(super) struct Request {
    name: String,
    protocol: String,
    host: String,
    port: i64,
    username: String,
    password: String,
    expires_at: Option<i64>,
    fallback_mode: String,
    backup_proxy_id: Option<String>,
    expiry_warn_days: i64,
}

pub(super) fn assign<'de, M: MapAccess<'de>, T: serde::Deserialize<'de>>(
    map: &mut M,
    destination: &mut T,
) -> std::result::Result<(), M::Error> {
    if let Some(value) = map.next_value()? {
        *destination = value;
    }
    Ok(())
}

// Go's decoder ignores field case, skips unknown fields, and accepts null for a scalar.
impl Request {
    pub(super) fn parse(bytes: &[u8]) -> Result<Self> {
        use serde::Deserializer;
        struct Fields;
        impl<'de> Visitor<'de> for Fields {
            type Value = Request;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("proxy fields")
            }
            fn visit_map<M: MapAccess<'de>>(
                self,
                mut map: M,
            ) -> std::result::Result<Request, M::Error> {
                let mut row = Request::default();
                while let Some(field) = map.next_key::<String>()? {
                    match field.to_ascii_lowercase().as_str() {
                        "name" => assign(&mut map, &mut row.name)?,
                        "protocol" => assign(&mut map, &mut row.protocol)?,
                        "host" => assign(&mut map, &mut row.host)?,
                        "port" => assign(&mut map, &mut row.port)?,
                        "username" => assign(&mut map, &mut row.username)?,
                        "password" => assign(&mut map, &mut row.password)?,
                        "expires_at" => row.expires_at = map.next_value()?,
                        "fallback_mode" => assign(&mut map, &mut row.fallback_mode)?,
                        "backup_proxy_id" => row.backup_proxy_id = map.next_value()?,
                        "expiry_warn_days" => assign(&mut map, &mut row.expiry_warn_days)?,
                        _ => {
                            map.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                Ok(row)
            }
        }
        let req = serde_json::Deserializer::from_slice(bytes)
            .deserialize_map(Fields)
            .map_err(|_| BAD)?;
        if req.name.is_empty()
            || req.host.is_empty()
            || !(1..=65535).contains(&req.port)
            || !matches!(
                req.protocol.as_str(),
                "http" | "https" | "socks5" | "socks5h"
            )
            || !matches!(req.fallback_mode.as_str(), "" | "none" | "direct" | "proxy")
            || req.expiry_warn_days < 0
        {
            return Err(BAD);
        }
        Ok(req)
    }

    async fn insert(
        self,
        db: &mut SqliteConnection,
        keys: &Keys,
        id: &str,
    ) -> Result<(Value, Proxy)> {
        if self.expires_at.is_some_and(|v| v > 253402300799) {
            return Err(Error::ProxyFailure(
                StatusCode::BAD_REQUEST,
                "PROXY_EXPIRY_INVALID",
                "proxy expiry year must be between 0 and 9999",
            ));
        }
        if self.fallback_mode == "proxy" && self.backup_proxy_id.is_none() {
            return Err(Error::ProxyFailure(
                StatusCode::BAD_REQUEST,
                "PROXY_BACKUP_REQUIRED",
                "backup proxy required when fallback_mode=proxy",
            ));
        }
        let backup = self
            .backup_proxy_id
            .as_deref()
            .map(|v| crate::store::storage_uuid(v).ok_or(INVALID_RECORD))
            .transpose()?;
        let row = Proxy {
            name: self.name.trim().to_owned(),
            protocol: self.protocol,
            host: self.host.trim().to_owned(),
            port: self.port,
            username: self.username.trim().to_owned(),
            password: self.password.trim().to_owned(),
            expires_at: self.expires_at.filter(|&v| v > 0),
            fallback_mode: if self.fallback_mode.is_empty() {
                "none".into()
            } else {
                self.fallback_mode
            },
            expiry_warn_days: self.expiry_warn_days,
            status: "active".into(),
            ..Default::default()
        };
        insert_endpoint(db, keys, id, &row, backup.as_deref()).await?;
        let mut reply = repo::load(db, id).await?.view(keys)?;
        reply["backup_proxy_id"] = self.backup_proxy_id.into();
        Ok((reply, row))
    }
}

pub(super) async fn insert_endpoint(
    db: &mut SqliteConnection,
    keys: &Keys,
    id: &str,
    row: &Proxy,
    backup: Option<&str>,
) -> Result<()> {
    if !row.fits_storage() {
        return Err(INVALID_RECORD);
    }
    let (tag, reference) = crypto::identity(keys, row);
    sqlx::query("INSERT INTO upstream_proxies(id,identity_tag,name,protocol,host,port,auth_sealed,auth_match_tag,status,expires_at,fallback_mode,backup_proxy_id,expiry_warn_days) VALUES(?,?,?,?,?,?,?,?,'active',?,?,?,?)")
            .bind(id).bind(tag).bind(&row.name).bind(&row.protocol).bind(&row.host).bind(row.port).bind(crypto::seal(keys,id,row)?)
            .bind(crypto::auth_match(keys,&row.username,&row.password)).bind(row.expires_at).bind(&row.fallback_mode).bind(backup).bind(row.expiry_warn_days).execute(&mut *db).await.map_err(|e| {
                if e.as_database_error().is_some_and(|e|e.is_foreign_key_violation()){INVALID_RECORD}else{Error::Storage}
            })?;
    sqlx::query("INSERT INTO upstream_proxy_refs(tag,proxy_id) VALUES(?,?)")
        .bind(reference)
        .bind(id)
        .execute(&mut *db)
        .await?;
    Ok(())
}

pub(crate) fn key(headers: &HeaderMap) -> Result<&str> {
    const INVALID: Error = Error::ProxyFailure(
        StatusCode::BAD_REQUEST,
        "IDEMPOTENCY_KEY_INVALID",
        "idempotency key is invalid",
    );
    let value = headers
        .get("idempotency-key")
        .map(|v| v.to_str().map(str::trim).map_err(|_| INVALID))
        .transpose()?
        .unwrap_or("");
    if value.len() > 128 || !value.bytes().all(|b| (33..=126).contains(&b)) {
        return Err(INVALID);
    }
    Ok(value)
}

pub(super) async fn save(
    store: &Store,
    who: &Subject,
    req: Request,
    key: &str,
) -> Result<(Value, bool)> {
    let id = uuid::Uuid::now_v7().to_string();
    let input = serde_json::to_string(&req).map_err(|_| Error::Storage)?;
    let (data, endpoint) = create_once(store, who, key, Creation::Proxy, &input, async |db| {
        req.insert(db, &store.1, &id).await
    })
    .await?;
    let replay = endpoint.is_none();
    if let Some(endpoint) = endpoint {
        latency::schedule(store.clone(), id, endpoint);
    }
    Ok((data, replay))
}

pub(crate) enum Creation {
    Proxy,
    Account { scoped: bool },
    AccountDuplicate { scoped: bool },
    AccountBatch { scoped: bool },
    CodexImport,
    ScopedCodexImport,
    RedeemGeneration { scoped: bool },
    RedeemTarget { scoped: bool },
    UsageCleanup { scoped: bool },
}

async fn create_once<T>(
    store: &Store,
    who: &Subject,
    key: &str,
    resource: Creation,
    input: &str,
    insert: impl AsyncFnOnce(&mut SqliteConnection) -> Result<(Value, T)>,
) -> Result<(Value, Option<T>)> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    repo::authorize_write(&mut tx, who).await?;
    create_once_on(store, tx, &who.id, key, resource, input, insert).await
}

pub(crate) async fn create_once_on<T>(
    store: &Store,
    mut tx: sqlx::Transaction<'_, sqlx::Sqlite>,
    owner: &str,
    key: &str,
    resource: Creation,
    input: &str,
    insert: impl AsyncFnOnce(&mut SqliteConnection) -> Result<(Value, T)>,
) -> Result<(Value, Option<T>)> {
    let (data, endpoint) = if key.is_empty() {
        if !store.8.idempotency.observe_only
            && matches!(
                resource,
                Creation::Account { .. }
                    | Creation::AccountBatch { .. }
                    | Creation::AccountDuplicate { .. }
            )
        {
            return Err(Error::ProxyFailure(
                StatusCode::BAD_REQUEST,
                "IDEMPOTENCY_KEY_REQUIRED",
                "idempotency key is required",
            ));
        }
        insert(&mut tx).await?
    } else {
        let (receipt, replayed) =
            Receipt::prepare(store, &mut tx, owner, key, resource, input).await?;
        if let Some(data) = replayed {
            tx.commit().await.map_err(|_| RECEIPT_FAILURE)?;
            return Ok((data, None));
        }
        let mut attempt = tx.begin().await?;
        let result = insert(&mut attempt).await;
        if result.is_ok() {
            attempt.commit().await?;
        } else {
            attempt.rollback().await?;
        }
        receipt
            .finish(store, &mut tx, result.as_ref().ok().map(|(data, _)| data))
            .await?;
        match result {
            Ok(data) => data,
            Err(e) => {
                tx.commit().await.map_err(|_| RECEIPT_FAILURE)?;
                return Err(e);
            }
        }
    };
    tx.commit().await.map_err(|_| {
        if key.is_empty() {
            Error::Storage
        } else {
            RECEIPT_FAILURE
        }
    })?;
    Ok((data, Some(endpoint)))
}

/// Resolve only active endpoints. Never import backup policy or a remote reference tag.
impl Proxy {
    pub(crate) async fn resolve_crs(
        self,
        db: &mut SqliteConnection,
        keys: &Keys,
        source: &str,
    ) -> Result<Option<String>> {
        let protocol = self.protocol.trim().to_ascii_lowercase();
        let protocol = match protocol.as_str() {
            "socks" | "socks5h" => "socks5",
            "http" | "https" | "socks5" => &protocol,
            _ => return Ok(None),
        };
        let host = self.host.trim();
        if host.is_empty() || self.port <= 0 {
            return Ok(None);
        }
        let source = source.trim_end();
        let row = Proxy {
            name: format!("crs-{source} ({protocol}://{host}:{})", self.port),
            protocol: protocol.into(),
            host: host.into(),
            port: self.port,
            username: self.username.trim().into(),
            password: self.password.trim().into(),
            fallback_mode: "none".into(),
            status: "active".into(),
            ..Default::default()
        };
        let (tag, _) = crypto::identity(keys, &row);
        let mut existing: Vec<String> = sqlx::query_scalar(
            "SELECT id FROM current_upstream_proxies WHERE status='active' AND identity_tag=? LIMIT 2"
        ).bind(tag).fetch_all(&mut *db).await?;
        if existing.len() > 1 {
            return Err(Error::Bad("ambiguous proxy identity"));
        }
        if let Some(id) = existing.pop() {
            return Ok(Some(id));
        }
        let id = uuid::Uuid::now_v7().to_string();
        insert_endpoint(db, keys, &id, &row, None).await?;
        Ok(Some(id))
    }
}
