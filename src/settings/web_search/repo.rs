use super::{Config, Provider};
use crate::{Store, auth::Error};
use sqlx::SqliteConnection;

pub(crate) async fn active(db: &mut SqliteConnection) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM web_search_settings WHERE enabled=1) AND EXISTS(SELECT 1 FROM web_search_providers)").fetch_one(db).await
}
#[derive(sqlx::FromRow)]
struct Row {
    kind: String,
    key_envelope: Option<Vec<u8>>,
    quota_limit: Option<i64>,
    subscribed_at: Option<i64>,
    expires_at: Option<i64>,
    proxy_id: Option<String>,
    local_proxy: Option<String>,
    imported_proxy: bool,
    proxy_identity: Option<Vec<u8>>,
    proxy_endpoint: Option<Vec<u8>>,
    used: Option<i64>,
}
impl Row {
    fn displayed_proxy(&self) -> Option<&str> {
        self.local_proxy.as_deref().or(self.proxy_id.as_deref())
    }
    fn key(&self, store: &Store) -> Result<String, Error> {
        let Some(blob) = &self.key_envelope else {
            return Ok(String::new());
        };
        let plain = store.archive_open(&format!("web-search/{}", self.kind), blob)?;
        String::from_utf8(plain.to_vec()).map_err(|_| Error::Unavailable)
    }
}
async fn rows(store: &Store, db: &mut SqliteConnection) -> Result<Vec<Row>, Error> {
    let mut rows:Vec<Row>=sqlx::query_as("SELECT p.*,CASE WHEN imported_proxy THEN (SELECT min(a.id) FROM current_upstream_proxies a WHERE a.identity_tag=p.proxy_identity HAVING count(*)=1) ELSE p.proxy_id END local_proxy,q.used + (SELECT count(*) FROM web_search_reservations r WHERE r.kind=q.kind AND r.deadline_ms>unixepoch('subsec')*1000) used
        FROM web_search_providers p
        LEFT JOIN web_search_quota q ON q.kind=p.kind AND (q.expires_ms IS NULL OR q.expires_ms>unixepoch('subsec')*1000)
        ORDER BY position").fetch_all(&mut *db).await?;
    for row in &mut rows {
        if let (Some(tag), Some(id)) = (&row.proxy_endpoint, &row.local_proxy) {
            let current = crate::proxies::migration_proxy_tag(db, &store.1, id)
                .await
                .map_err(|_| Error::Unavailable)?;
            if &current != tag {
                row.local_proxy = None;
            }
        }
    }
    Ok(rows)
}
pub(super) async fn config(store: &Store, db: &mut SqliteConnection) -> Result<Config, Error> {
    stored_config(store, db, true).await
}
pub(super) async fn stored_config(
    store: &Store,
    db: &mut SqliteConnection,
    resolve: bool,
) -> Result<Config, Error> {
    let enabled =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM web_search_settings WHERE enabled)")
            .fetch_one(&mut *db)
            .await?;
    let mut providers = Vec::new();
    for row in rows(store, db).await? {
        let api_key = row.key(store)?;
        providers.push(Provider {
            api_key_configured: !api_key.is_empty(),
            api_key,
            proxy_id: if resolve {
                row.displayed_proxy().map(str::to_owned)
            } else {
                row.proxy_id.clone()
            },
            kind: row.kind,
            quota_limit: row.quota_limit,
            subscribed_at: row.subscribed_at,
            expires_at: row.expires_at,
            quota_used: row.used.filter(|n| enabled && *n != 0),
        });
    }
    Ok(Config { enabled, providers })
}

// The caller rolls back the edit if an enabled provider has no available key.
pub(super) async fn replace(
    store: &Store,
    db: &mut SqliteConnection,
    cfg: &Config,
    require_keys: bool,
) -> Result<Option<String>, Error> {
    let old = rows(store, db).await?;
    sqlx::query("DELETE FROM web_search_providers")
        .execute(&mut *db)
        .await?;
    for (i, p) in cfg.providers.iter().enumerate() {
        let previous = old.iter().find(|r| r.kind == p.kind);
        let envelope = if p.api_key.is_empty() {
            previous.and_then(|r| r.key_envelope.clone())
        } else {
            Some(store.archive_seal(&format!("web-search/{}", p.kind), p.api_key.as_bytes())?)
        };
        if require_keys && cfg.enabled && envelope.is_none() {
            return Ok(Some(p.kind.clone()));
        }
        let binding =
            previous.filter(|r| r.imported_proxy && p.proxy_id.as_deref() == r.displayed_proxy());
        let proxy = binding.map_or(p.proxy_id.as_deref(), |r| r.proxy_id.as_deref());
        sqlx::query("INSERT INTO web_search_providers(kind,position,key_envelope,quota_limit,subscribed_at,expires_at,proxy_id,imported_proxy,proxy_identity,proxy_endpoint)
            VALUES(?,?,?,?,?,?,?,?,?,?)").bind(&p.kind).bind(i as i64).bind(envelope).bind(p.quota_limit).bind(p.subscribed_at).bind(p.expires_at)
            .bind(proxy).bind(binding.is_some()).bind(binding.and_then(|r|r.proxy_identity.as_deref())).bind(binding.and_then(|r|r.proxy_endpoint.as_deref())).execute(&mut *db).await?;
    }
    sqlx::query("INSERT INTO web_search_settings VALUES(1,?) ON CONFLICT(singleton) DO UPDATE SET enabled=excluded.enabled")
        .bind(cfg.enabled).execute(db).await?;
    Ok(None)
}
pub(super) async fn reset(db: &mut SqliteConnection, kind: &str) -> Result<bool, Error> {
    if !active(db).await? {
        return Ok(false);
    }
    sqlx::query("DELETE FROM web_search_quota WHERE kind=?")
        .bind(kind)
        .execute(db)
        .await?;
    Ok(true)
}
pub(super) struct Candidate {
    pub kind: String,
    pub api_key: String,
    pub proxy: Option<reqwest::Proxy>,
    pub proxy_id: Option<String>,
    pub limit: i64,
    pub remaining: i64,
    pub subscribed_at: Option<i64>,
}
pub(super) async fn candidates(
    store: &Store,
    db: &mut SqliteConnection,
    account_proxy: Option<&crate::proxies::ForwardProxy>,
) -> Result<Vec<Candidate>, Error> {
    if !active(db).await? {
        return Ok(Vec::new());
    }
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp();
    let mut out = Vec::new();
    for row in rows(store, db).await? {
        if row.key_envelope.is_none()
            || row.expires_at.is_some_and(|t| t < now)
            || (account_proxy.is_none() && row.imported_proxy && row.local_proxy.is_none())
        {
            continue;
        }
        let proxy = if let Some(account) = account_proxy {
            Some(account.route.clone())
        } else if let Some(id) = &row.local_proxy {
            let Some(local) = crate::proxies::database_uuid(id) else {
                continue;
            };
            let Ok(proxy) =
                crate::proxies::ForwardProxy::load(db, &store.1, &local.to_string()).await
            else {
                continue;
            };
            Some(proxy.route)
        } else {
            None
        };
        let api_key = row.key(store)?;
        let limit = row.quota_limit.unwrap_or(0);
        out.push(Candidate {
            remaining: limit.saturating_sub(row.used.unwrap_or(0)).max(0),
            limit,
            subscribed_at: row.subscribed_at,
            proxy_id: row.local_proxy.filter(|_| account_proxy.is_none()),
            kind: row.kind,
            api_key,
            proxy,
        });
    }
    Ok(out)
}
