use super::{Error, Result, admin, crypto, dto::Proxy, repo};
use crate::{Store, auth::Subject};
use axum::http::StatusCode;
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use sqlx::SqliteConnection;

#[derive(Default, Deserialize)]
pub(super) struct Edit {
    name: Option<String>,
    protocol: Option<String>,
    host: Option<String>,
    port: Option<i64>,
    username: Option<String>,
    password: Option<String>,
    status: Option<String>,
    fallback_mode: Option<String>,
    expiry_warn_days: Option<i64>,
    #[serde(default, deserialize_with = "present")]
    expires_at: Option<Option<i64>>,
    #[serde(default, deserialize_with = "present")]
    backup_proxy_id: Option<Option<String>>,
}

fn present<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}

// The legacy repository maps invalid stored field lengths and FK failures to its generic 500.
fn invalid_record() -> Error {
    Error::ProxyFailure(StatusCode::INTERNAL_SERVER_ERROR, "", "internal error")
}

impl Edit {
    pub(super) fn validate(&self, id: &str) -> Result<()> {
        if !matches!(
            self.protocol.as_deref(),
            None | Some("" | "http" | "https" | "socks5" | "socks5h")
        ) || !matches!(
            self.status.as_deref(),
            None | Some("" | "active" | "inactive")
        ) || !matches!(
            self.fallback_mode.as_deref(),
            None | Some("" | "proxy" | "direct" | "none")
        ) || self.port.is_some_and(|p| !(0..=65535).contains(&p))
            || self.expiry_warn_days.is_some_and(|n| n < 0)
        {
            return Err(Error::Bad("Invalid request"));
        }
        if self.expires_at.flatten().is_some_and(|t| t > 253402300799) {
            return Err(Error::ProxyFailure(
                StatusCode::BAD_REQUEST,
                "PROXY_EXPIRY_INVALID",
                "proxy expiry year must be between 0 and 9999",
            ));
        }
        if self
            .backup_proxy_id
            .as_ref()
            .and_then(Option::as_deref)
            .and_then(|b| uuid::Uuid::parse_str(b).ok())
            .is_some_and(|b| b.to_string() == id)
        {
            return Err(Error::ProxyFailure(
                StatusCode::BAD_REQUEST,
                "PROXY_BACKUP_SELF",
                "backup proxy cannot be itself",
            ));
        }
        Ok(())
    }

    fn apply(self, row: &mut Proxy, backup: &mut Option<String>) -> Result<()> {
        for (target, supplied) in [
            (&mut row.name, self.name),
            (&mut row.protocol, self.protocol),
            (&mut row.host, self.host),
            (&mut row.username, self.username),
            (&mut row.password, self.password),
            (&mut row.status, self.status),
            (&mut row.fallback_mode, self.fallback_mode),
        ] {
            if let Some(v) = supplied.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
                *target = v.to_owned();
            }
        }
        if let Some(p) = self.port.filter(|&p| p != 0) {
            row.port = p;
        }
        if let Some(n) = self.expiry_warn_days {
            row.expiry_warn_days = n;
        }
        if let Some(t) = self.expires_at {
            row.expires_at = t.filter(|&t| t > 0);
        }
        if let Some(id) = self.backup_proxy_id {
            *backup = id
                .map(|v| {
                    uuid::Uuid::parse_str(&v)
                        .map(|id| id.to_string())
                        .map_err(|_| invalid_record())
                })
                .transpose()?;
        }
        if row.fallback_mode == "proxy" && backup.is_none() {
            return Err(Error::ProxyFailure(
                StatusCode::BAD_REQUEST,
                "PROXY_BACKUP_REQUIRED",
                "backup proxy required when fallback_mode=proxy",
            ));
        }
        if row.fits_storage() {
            Ok(())
        } else {
            Err(invalid_record())
        }
    }
}

fn network(row: &Proxy) -> (&str, &str, i64, &str, &str) {
    (
        &row.protocol,
        &row.host,
        row.port,
        &row.username,
        &row.password,
    )
}

async fn rotate_reference(
    db: &mut SqliteConnection,
    id: &str,
    previous: &[u8],
    next: &[u8],
) -> Result<()> {
    sqlx::query("DELETE FROM upstream_proxy_refs WHERE proxy_id=? AND tag=?")
        .bind(id)
        .bind(previous)
        .execute(&mut *db)
        .await?;
    sqlx::query(
        "INSERT INTO upstream_proxy_refs(tag,proxy_id) VALUES(?,?) ON CONFLICT(tag,proxy_id) DO NOTHING",
    )
    .bind(next)
    .bind(id)
    .execute(db)
    .await?;
    Ok(())
}
pub(super) async fn save(store: &Store, who: &Subject, id: &str, patch: Edit) -> Result<Value> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    admin(&mut tx, who).await?;
    let (old, mut backup, mut sealed) =
        repo::load(&mut tx, id).await?.into_edit_fields(&store.1)?;
    let mut row = old.clone();
    patch.apply(&mut row, &mut backup)?;
    let (identity, wire) = crypto::identity(&store.1, &row);
    let network_changed = network(&old) != network(&row);
    if network_changed {
        let (_, previous) = crypto::identity(&store.1, &old);
        // Import identities trim credentials. An edit can change the actual dialed
        // endpoint without changing its identity tag or firing the SQLite trigger.
        if previous == wire {
            sqlx::query("DELETE FROM proxy_latency WHERE proxy_id=?")
                .bind(id)
                .execute(&mut *tx)
                .await?;
        } else {
            rotate_reference(&mut tx, id, &previous, &wire).await?;
        }
        if (row.username.as_str(), row.password.as_str())
            != (old.username.as_str(), old.password.as_str())
        {
            sealed = crypto::seal(&store.1, id, &row)?;
        }
    }
    sqlx::query("UPDATE upstream_proxies SET name=?,protocol=?,host=?,port=?,auth_sealed=?,auth_match_tag=?,identity_tag=?,status=?,expires_at=?,fallback_mode=?,backup_proxy_id=?,expiry_warn_days=?,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?")
        .bind(&row.name).bind(&row.protocol).bind(&row.host).bind(row.port).bind(sealed).bind(crypto::auth_match(&store.1,&row.username,&row.password)).bind(identity)
        .bind(&row.status).bind(row.expires_at).bind(&row.fallback_mode).bind(backup).bind(row.expiry_warn_days).bind(id)
        .execute(&mut *tx).await.map_err(|e| match e.as_database_error() {
            Some(e) if e.is_foreign_key_violation()=>invalid_record(),
            _=>Error::Storage
        })?;
    if network_changed || row.status != old.status {
        crate::accounts::invalidate_proxy_probes(&mut tx, &store.1, id).await?;
    }
    let result = repo::load(&mut tx, id).await?.view(&store.1)?;
    tx.commit().await?;
    Ok(result)
}
