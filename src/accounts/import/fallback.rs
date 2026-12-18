//! Verify the source account's current route and restore its fallback origin on first binding.
use super::{Error, Origin, Result};
#[cfg(feature = "legacy-postgres")]
use crate::Store;
use crate::{accounts::crypto, auth::keys::Keys, proxies};
use serde::{Deserialize, Serialize};
use sqlx::SqliteConnection;
use uuid::Uuid;

pub(super) use crate::proxies::MigrationRoute as Route;

#[derive(Deserialize, Serialize, PartialEq, sqlx::FromRow)]
struct ProxySettings {
    status: String,
    expires_at: Option<i64>,
    expiry_warn_days: i64,
}

type Checks = std::collections::BTreeMap<&'static str, bool>;

enum EndpointCheck {
    ResolveBeforeBinding,
    CompareAssigned,
}

impl ProxySettings {
    fn compare(&self, target: &Self, checks: &mut Checks, fields: [&'static str; 3]) {
        let status = proxies::Proxy::normalize_status(&self.status)
            .ok()
            .flatten();
        checks.insert(
            fields[0],
            status.is_some()
                && status
                    == proxies::Proxy::normalize_status(&target.status)
                        .ok()
                        .flatten(),
        );
        checks.insert(fields[1], self.expires_at == target.expires_at);
        checks.insert(fields[2], self.expiry_warn_days == target.expiry_warn_days);
    }
}

#[derive(Deserialize, Serialize, PartialEq)]
pub(super) struct ProxyPolicy<T> {
    mode: String,
    backup: Option<T>,
    // Earlier snapshots looked up the backup column only in active proxy mode.
    #[serde(default)]
    backup_recorded: bool,
    settings: Option<ProxySettings>,
    backup_settings: Option<ProxySettings>,
}

#[cfg(feature = "legacy-postgres")]
impl ProxyPolicy<proxies::MigrationProxy> {
    pub(super) fn tagged(self, keys: &Keys) -> ProxyPolicy<Route> {
        ProxyPolicy {
            mode: self.mode,
            backup_recorded: self.backup_recorded,
            settings: self.settings,
            backup_settings: self.backup_settings,
            backup: self.backup.map(|p| Route::from_proxy(keys, p)),
        }
    }
}

impl ProxyPolicy<Route> {
    async fn checks(
        &self,
        db: &mut SqliteConnection,
        keys: &Keys,
        id: &str,
        check: EndpointCheck,
    ) -> Result<Checks> {
        #[derive(sqlx::FromRow)]
        struct Target {
            fallback_mode: String,
            backup_proxy_id: Option<String>,
            #[sqlx(flatten)]
            settings: ProxySettings,
        }
        let target = sqlx::query_as::<_, Target>(
            "SELECT fallback_mode,backup_proxy_id,status,expires_at,expiry_warn_days
            FROM current_upstream_proxies WHERE id=?",
        )
        .bind(id)
        .fetch_one(&mut *db)
        .await?;
        let mut checks = Checks::from([("fallback_mode", self.mode == target.fallback_mode)]);
        if let Some(settings) = &self.settings {
            settings.compare(
                &target.settings,
                &mut checks,
                ["status", "expires_at", "expiry_warn_days"],
            );
        }
        if self.mode == target.fallback_mode && (self.mode == "proxy" || self.backup_recorded) {
            let matched = match (&self.backup, target.backup_proxy_id.as_deref()) {
                (None, None) => self.mode != "proxy",
                (Some(route), Some(backup)) if backup != id => match check {
                    EndpointCheck::ResolveBeforeBinding => {
                        route.resolve(db, keys).await?.as_deref() == Some(backup)
                    }
                    EndpointCheck::CompareAssigned => route.matches_bound(db, keys, backup).await?,
                },
                _ => false,
            };
            checks.insert("backup_endpoint", matched);
            if matched
                && let (Some(settings), Some(backup)) =
                    (&self.backup_settings, target.backup_proxy_id)
            {
                let stored = sqlx::query_as::<_,ProxySettings>(
                    "SELECT status,expires_at,expiry_warn_days FROM current_upstream_proxies WHERE id=?"
                ).bind(backup).fetch_one(db).await?;
                settings.compare(
                    &stored,
                    &mut checks,
                    [
                        "backup_status",
                        "backup_expires_at",
                        "backup_expiry_warn_days",
                    ],
                );
            }
        }
        Ok(checks)
    }

    pub(super) async fn matches(
        &self,
        db: &mut SqliteConnection,
        keys: &Keys,
        id: &str,
    ) -> Result<bool> {
        Ok(self
            .checks(db, keys, id, EndpointCheck::ResolveBeforeBinding)
            .await?
            .values()
            .all(|same| *same))
    }
}

#[derive(Default, Deserialize, Serialize, PartialEq)]
pub(super) struct Routes {
    pub(super) current: Option<Route>,
    pub(super) origin: Option<Route>,
    // Candidates created before proxy policy capture only carry endpoint evidence.
    pub(super) current_policy: Option<ProxyPolicy<Route>>,
    pub(super) origin_policy: Option<ProxyPolicy<Route>>,
    pub(super) unresolved: bool,
}

impl Routes {
    pub(super) async fn audit(
        &self,
        db: &mut SqliteConnection,
        keys: &Keys,
        target: &str,
    ) -> Result<Option<serde_json::Value>> {
        if self.unresolved {
            return Ok(None);
        }
        let (current, origin): (Option<String>,Option<String>) = sqlx::query_as(
            "SELECT proxy_id,proxy_fallback_origin_id FROM upstream_accounts WHERE id=? AND deleted_at IS NULL"
        ).bind(target).fetch_one(&mut *db).await?;
        let mut report = serde_json::Map::new();
        for (label, route, policy, id) in [
            ("current", &self.current, &self.current_policy, current),
            ("fallback_origin", &self.origin, &self.origin_policy, origin),
        ] {
            let matched = match (route, id.as_deref()) {
                (None, None) => true,
                (Some(expected), Some(id)) => expected.matches_bound(db, keys, id).await?,
                _ => false,
            };
            let mut checks = Checks::from([("endpoint", matched)]);
            // Policy fields describe a specific source endpoint. A changed endpoint
            // only has an identity comparison, even if the new settings happen to agree.
            if matched && let (Some(policy), Some(id)) = (policy, id) {
                checks.extend(
                    policy
                        .checks(db, keys, &id, EndpointCheck::CompareAssigned)
                        .await?,
                );
            }
            report.insert(label.into(), serde_json::json!(checks));
        }
        Ok(Some(report.into()))
    }
}

fn context(source: Uuid, account: Uuid, in_fallback: bool) -> String {
    let kind = if in_fallback {
        "account-fallback"
    } else {
        "account-route"
    };
    format!("{kind}/{source}/{account}")
}

#[cfg(feature = "legacy-postgres")]
impl Store {
    pub async fn archive_account_route(
        &self,
        db: &mut SqliteConnection,
        source: Uuid,
        frame: &[u8],
    ) -> anyhow::Result<()> {
        #[derive(Deserialize)]
        struct Input {
            account: Uuid,
            in_fallback: bool,
            current: Option<proxies::MigrationProxy>,
            origin: Option<proxies::MigrationProxy>,
            current_policy: Option<ProxyPolicy<proxies::MigrationProxy>>,
            origin_policy: Option<ProxyPolicy<proxies::MigrationProxy>>,
            unresolved: bool,
        }
        let input: Input = serde_json::from_slice(frame)
            .map_err(|_| anyhow::anyhow!("invalid source account route record"))?;
        let tag = |proxy| Route::from_proxy(&self.1, proxy);
        let routes = Routes {
            current: input.current.map(tag),
            origin: input.origin.map(tag),
            current_policy: input.current_policy.map(|p| p.tagged(&self.1)),
            origin_policy: input.origin_policy.map(|p| p.tagged(&self.1)),
            unresolved: input.unresolved,
        };
        let aad = context(source, input.account, input.in_fallback);
        let sealed = crypto::seal_bytes(&self.1, &aad, &serde_json::to_vec(&routes)?)
            .map_err(|_| anyhow::anyhow!("cannot encrypt source account route"))?;
        let statement = if input.in_fallback {
            "INSERT INTO legacy_account_fallback_origins(source_account_id,envelope)
             SELECT account_id,? FROM legacy_account_kinds WHERE account_id=? AND parent_account_id IS NULL
             RETURNING envelope"
        } else {
            "UPDATE legacy_account_kinds SET assigned_route=? WHERE account_id=? AND parent_account_id IS NULL
             AND assigned_route IS NULL RETURNING assigned_route"
        };
        let saved: Vec<u8> = sqlx::query_scalar(statement)
            .bind(sealed)
            .bind(input.account.to_string())
            .fetch_one(db)
            .await?;
        let actual: Routes = crypto::open_json(&self.1, &aad, &saved)
            .map_err(|_| anyhow::anyhow!("cannot verify source account route"))?;
        anyhow::ensure!(routes == actual, "source account route readback differs");
        Ok(())
    }
}

const FALLBACK_CONFLICT: Error = Error::ProxyFailure(
    axum::http::StatusCode::CONFLICT,
    "MIGRATION_ACCOUNT_FALLBACK_CONFLICT",
    "Source fallback proxy or current account route cannot be matched",
);
const ROUTE_CONFLICT: Error = Error::ProxyFailure(
    axum::http::StatusCode::CONFLICT,
    "MIGRATION_ACCOUNT_ROUTE_CONFLICT",
    "Account route does not match the source snapshot",
);

// Empty assigned_route explicitly means direct. NULL in an older candidate
// means there is no evidence with which to verify or reconstruct the route.
pub(super) enum SourceRoute {
    Unknown,
    Direct,
    Assigned(Routes),
    Fallback(Routes),
}

impl SourceRoute {
    pub(super) async fn read(
        db: &mut SqliteConnection,
        keys: &Keys,
        origin: &Origin,
    ) -> Result<Self> {
        let stored: (Option<Vec<u8>>, Option<Vec<u8>>) = sqlx::query_as(
            "SELECT f.envelope,k.assigned_route FROM legacy_account_kinds k
             LEFT JOIN legacy_account_fallback_origins f ON f.source_account_id=k.account_id
             WHERE k.account_id=?",
        )
        .bind(origin.source_account_id.to_string())
        .fetch_optional(&mut *db)
        .await?
        .unwrap_or_default();
        let (sealed, in_fallback) = match stored {
            (Some(sealed), None) => (sealed, true),
            (None, Some(route)) if route.is_empty() => return Ok(Self::Direct),
            (None, Some(route)) => (route, false),
            (Some(_), Some(_)) => return Err(Error::Storage),
            (None, None) => return Ok(Self::Unknown),
        };
        let routes: Routes = crypto::open_json(
            keys,
            &context(origin.source_id, origin.source_account_id, in_fallback),
            &sealed,
        )?;
        Ok(if in_fallback {
            Self::Fallback(routes)
        } else {
            Self::Assigned(routes)
        })
    }

    pub(super) async fn audit(
        &self,
        db: &mut SqliteConnection,
        keys: &Keys,
        target: &str,
    ) -> Result<Option<serde_json::Value>> {
        match self {
            Self::Unknown => Ok(None),
            Self::Direct => Routes::default().audit(db, keys, target).await,
            Self::Assigned(routes) | Self::Fallback(routes) => routes.audit(db, keys, target).await,
        }
    }

    // The single-account exporter only names backups in its selected proxy set.
    // Annotate parsed rows after receipt hashing and only from the paired snapshot.
    pub(super) fn missing_backups(&self, keys: &Keys, rows: &mut [proxies::Proxy]) -> Result<()> {
        let routes = match self {
            Self::Assigned(routes) | Self::Fallback(routes) if !routes.unresolved => routes,
            _ => return Ok(()),
        };
        for (primary, policy) in [
            (&routes.current, &routes.current_policy),
            (&routes.origin, &routes.origin_policy),
        ] {
            let (Some(primary), Some(policy)) = (primary, policy) else {
                continue;
            };
            let Some(backup) = policy.backup.as_ref() else {
                continue;
            };
            let mut candidates = rows
                .iter()
                .enumerate()
                .filter(|(_, row)| backup.matches_row(keys, row));
            let dependency = candidates.next().map(|(index, _)| index);
            let duplicate = candidates.next().is_some();
            for row in rows.iter_mut().filter(|row| {
                (row.fallback_mode == policy.mode
                    || (row.fallback_mode.is_empty() && policy.mode == "none"))
                    && row.backup_proxy_name.is_empty()
                    && primary.matches_row(keys, row)
            }) {
                if duplicate || primary == backup {
                    return Err(proxies::MIGRATION_PROXY_CONFLICT);
                }
                row.source_backup = Some(proxies::SourceBackup {
                    route: backup.clone(),
                    dependency,
                });
            }
        }
        Ok(())
    }

    pub(super) async fn resolve_origin(
        &self,
        db: &mut SqliteConnection,
        keys: &Keys,
        current: Option<&str>,
    ) -> Result<Option<String>> {
        let (routes, conflict) = match self {
            Self::Unknown => return Ok(None),
            Self::Direct if current.is_none() => return Ok(None),
            Self::Direct => return Err(ROUTE_CONFLICT),
            Self::Assigned(routes) => (routes, ROUTE_CONFLICT),
            Self::Fallback(routes) => (routes, FALLBACK_CONFLICT),
        };
        let in_fallback = matches!(self, Self::Fallback(_));
        if routes.unresolved {
            return Err(conflict);
        }
        match (&routes.current, current) {
            (None, None) if in_fallback => {}
            (Some(route), Some(id)) if route.resolve(db, keys).await?.as_deref() == Some(id) => {}
            _ => return Err(conflict),
        }
        if let (Some(policy), Some(id)) = (&routes.current_policy, current)
            && !policy.matches(db, keys, id).await?
        {
            return Err(conflict);
        }
        if !in_fallback {
            return Ok(None);
        }
        let original = routes
            .origin
            .as_ref()
            .ok_or(FALLBACK_CONFLICT)?
            .resolve(db, keys)
            .await?
            .ok_or(FALLBACK_CONFLICT)?;
        if let Some(policy) = &routes.origin_policy
            && !policy.matches(db, keys, &original).await?
        {
            return Err(FALLBACK_CONFLICT);
        }
        Ok(Some(original))
    }
}
