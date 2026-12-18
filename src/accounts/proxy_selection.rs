//! Proxy selection for resource-scoped account writes. The caller holds a SQLite write transaction.
use super::{Error, Result};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use sqlx::SqliteConnection;

#[derive(Default, Deserialize, Serialize)]
pub(super) struct Selection {
    #[serde(default)]
    pub(super) proxy_mode: Option<String>,
    pub(super) random_proxy: Option<bool>,
}

fn invalid(reason: &'static str, message: &'static str) -> Error {
    Error::ProxyFailure(StatusCode::BAD_REQUEST, reason, message)
}

impl Selection {
    pub(super) fn mode(&self) -> &str {
        if self.random_proxy == Some(true) {
            "random"
        } else {
            self.proxy_mode.as_deref().unwrap_or("")
        }
    }
    pub(super) fn validate_id(&self, id: Option<&str>) -> Result<()> {
        let mode = self.proxy_mode.as_deref().unwrap_or("");
        let id = id.unwrap_or("");
        if id.trim() != id {
            return Err(invalid("PROXY_SELECTION_INVALID", "代理 ID 无效"));
        }
        if self.random_proxy == Some(true) && !matches!(mode, "" | "random") {
            return Err(invalid("PROXY_SELECTION_CONFLICT", "代理选择参数冲突"));
        }
        match self.mode() {
            "specified" if id.is_empty() => {
                return Err(invalid(
                    "PROXY_SELECTION_INVALID",
                    "指定代理须提供有效的 proxy_id",
                ));
            }
            "direct" if !id.is_empty() => {
                return Err(invalid(
                    "PROXY_SELECTION_CONFLICT",
                    "直连模式不能同时指定代理",
                ));
            }
            "least_used" | "random" if !id.is_empty() => {
                return Err(invalid(
                    "PROXY_SELECTION_CONFLICT",
                    "自动选择不能同时指定代理",
                ));
            }
            "" | "specified" | "direct" | "least_used" | "random" => (),
            _ => {
                return Err(invalid(
                    "PROXY_SELECTION_INVALID",
                    "代理模式仅支持 direct、specified、random、least_used",
                ));
            }
        }
        Ok(())
    }
    pub(super) async fn select(
        &self,
        db: &mut SqliteConnection,
        id: Option<String>,
        creating: bool,
    ) -> Result<Option<String>> {
        self.validate_id(id.as_deref())?;
        let selected = match self.mode() {
            "" | "specified" => id,
            "direct" => Some(String::new()),
            mode => {
                let order = if mode == "random" {
                    "random()"
                } else {
                    "(SELECT count(*) FROM managed_upstream_accounts a WHERE a.deleted_at IS NULL AND a.proxy_id=p.id),p.id"
                };
                let query = format!(
                    "SELECT p.id FROM current_upstream_proxies p WHERE p.status='active' AND (p.expires_at IS NULL OR p.expires_at>unixepoch()) ORDER BY {order} LIMIT 1"
                );
                Some(
                    sqlx::query_scalar(&query)
                        .fetch_optional(db)
                        .await?
                        .ok_or(Error::Bad("没有启用且未过期的代理"))?,
                )
            }
        };
        Ok(selected.filter(|id| !creating || !id.is_empty()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::Connection;

    #[tokio::test]
    async fn automatic_proxy_selection_observes_active_bindings_and_ignores_expired_proxies() {
        let mut db = SqliteConnection::connect("sqlite::memory:").await.unwrap();
        sqlx::raw_sql("CREATE TABLE current_upstream_proxies(id TEXT,status TEXT,expires_at INTEGER);
            CREATE TABLE upstream_accounts(proxy_id TEXT,deleted_at INTEGER);
            CREATE VIEW managed_upstream_accounts AS SELECT * FROM upstream_accounts;
            INSERT INTO current_upstream_proxies VALUES('a','active',NULL),('b','active',NULL),('c','inactive',NULL),('d','active',0);
            INSERT INTO upstream_accounts VALUES('a',NULL),('b',1);").execute(&mut db).await.unwrap();
        let options = Selection {
            proxy_mode: Some("least_used".into()),
            ..Default::default()
        };
        assert_eq!(
            options
                .select(&mut db, None, true)
                .await
                .ok()
                .flatten()
                .as_deref(),
            Some("b")
        );
        sqlx::query("INSERT INTO upstream_accounts VALUES('b',NULL)")
            .execute(&mut db)
            .await
            .unwrap();
        assert_eq!(
            options
                .select(&mut db, None, true)
                .await
                .ok()
                .flatten()
                .as_deref(),
            Some("a")
        );
        sqlx::query("UPDATE current_upstream_proxies SET status='inactive' WHERE id IN ('a','b')")
            .execute(&mut db)
            .await
            .unwrap();
        assert!(options.select(&mut db, None, true).await.is_err());
        let options = Selection {
            proxy_mode: Some("direct".into()),
            ..Default::default()
        };
        assert_eq!(options.select(&mut db, None, true).await.ok(), Some(None));
        assert_eq!(
            options.select(&mut db, None, false).await.ok(),
            Some(Some(String::new()))
        );
    }
}
