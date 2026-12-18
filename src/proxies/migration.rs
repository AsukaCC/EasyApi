//! Match an exported route to one live target using its keyed endpoint identity.
use super::{Proxy, Result, crypto};
use crate::auth::keys::Keys;
use serde::{Deserialize, Serialize};
use sqlx::SqliteConnection;

#[derive(Clone, Deserialize, Serialize, PartialEq)]
pub(crate) struct Route {
    identity: Vec<u8>,
    endpoint: Vec<u8>,
}

impl Route {
    #[cfg(feature = "legacy-postgres")]
    pub(crate) fn from_proxy(keys: &Keys, proxy: Proxy) -> Self {
        Self {
            identity: crypto::identity(keys, &proxy).0,
            endpoint: crypto::probe_endpoint(keys, &proxy),
        }
    }

    pub(crate) fn matches_row(&self, keys: &Keys, row: &Proxy) -> bool {
        crypto::probe_endpoint(keys, row) == self.endpoint
    }

    /// A committed binding identifies the row even if another proxy now has the same endpoint.
    pub(crate) async fn matches_bound(
        &self,
        db: &mut SqliteConnection,
        keys: &Keys,
        id: &str,
    ) -> Result<bool> {
        match super::migration_proxy_tag(db, keys, id).await {
            Ok(endpoint) => Ok(endpoint == self.endpoint),
            Err(super::Error::ProxyFailure(axum::http::StatusCode::NOT_FOUND, _, _)) => Ok(false),
            Err(error) => Err(error),
        }
    }

    pub(crate) async fn resolve(
        &self,
        db: &mut SqliteConnection,
        keys: &Keys,
    ) -> Result<Option<String>> {
        let id: Option<String> = sqlx::query_scalar(
            "SELECT min(id) FROM current_upstream_proxies WHERE identity_tag=? HAVING count(*)=1",
        )
        .bind(&self.identity)
        .fetch_optional(&mut *db)
        .await?;
        if let Some(id) = id
            && super::migration_proxy_tag(db, keys, &id).await? == self.endpoint
        {
            return Ok(Some(id));
        }
        Ok(None)
    }
}

#[derive(Clone)]
pub(crate) struct SourceBackup {
    pub route: Route,
    pub dependency: Option<usize>,
}
