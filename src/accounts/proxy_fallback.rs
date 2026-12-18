use super::{Error, Result, crypto, weekly};
use crate::{Store, auth::Subject, proxies};
use axum::http::StatusCode;
use sqlx::SqliteConnection;
use std::collections::HashSet;

#[derive(sqlx::FromRow)]
struct Candidate {
    id: String,
    expires_at: i64,
    fallback_mode: String,
    backup_proxy_id: Option<String>,
}

enum Target {
    Keep,
    Reassign(Option<String>),
}

async fn resolve(db: &mut SqliteConnection, source: &Candidate, now: i64) -> Result<Target> {
    let mut visited = HashSet::from([source.id.clone()]);
    let mut mode = source.fallback_mode.clone();
    let mut next = source.backup_proxy_id.clone();
    loop {
        match mode.as_str() {
            "direct" => return Ok(Target::Reassign(None)),
            "proxy" => {}
            _ => return Ok(Target::Keep),
        }
        let Some(id) = next.take() else {
            return Ok(Target::Keep);
        };
        if !visited.insert(id.clone()) {
            return Ok(Target::Keep);
        }
        let row: Option<(bool, String, Option<String>)> = sqlx::query_as(
            "SELECT status='active' AND (expires_at IS NULL OR expires_at>?),fallback_mode,backup_proxy_id
             FROM current_upstream_proxies WHERE id=?",
        ).bind(now).bind(&id).fetch_optional(&mut *db).await?;
        let Some((healthy, fallback, backup)) = row else {
            return Ok(Target::Keep);
        };
        if healthy {
            return Ok(Target::Reassign(Some(id)));
        }
        mode = fallback;
        next = backup;
    }
}

enum ProbeUpdate {
    Preserve,
    DropBilling,
    SparkShadow { same_proxy: bool },
}

impl ProbeUpdate {
    fn apply(&self, extra: &mut serde_json::Map<String, serde_json::Value>) -> bool {
        let original_len = extra.len();
        match self {
            Self::Preserve => {}
            Self::DropBilling => {
                extra.remove("upstream_billing_probe");
            }
            // The ordinary OpenAI OAuth shadow update in Go removes API-key-only
            // settings. A populated billing snapshot survives an unchanged identity.
            Self::SparkShadow { same_proxy } => {
                for key in [
                    "upstream_billing_probe_enabled",
                    "upstream_billing_rate_sync_enabled",
                ] {
                    extra.remove(key);
                }
                if !same_proxy
                    || extra
                        .get("upstream_billing_probe")
                        .is_some_and(|v| v.is_null())
                {
                    extra.remove("upstream_billing_probe");
                }
                for key in [
                    "grok_observed_models",
                    "upstream_model_metadata",
                    "upstream_model_catalog",
                ] {
                    if extra.get(key).is_some_and(|v| v.is_null()) {
                        extra.remove(key);
                    }
                }
            }
        }
        original_len != extra.len()
    }

    fn for_account(clear_billing: bool) -> Self {
        if clear_billing {
            Self::DropBilling
        } else {
            Self::Preserve
        }
    }
}

// Only the funding probe is keyed to this network identity. Refresh projections with
// the new account timestamp even if the encrypted document itself can be reused.
async fn touch_account(
    db: &mut SqliteConnection,
    store: &Store,
    id: &str,
    update: ProbeUpdate,
) -> Result<()> {
    let row: Option<(Vec<u8>, String)> = sqlx::query_as(
        "UPDATE upstream_account_data SET updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
         WHERE account_id=? RETURNING envelope,updated_at",
    )
    .bind(id)
    .fetch_optional(&mut *db)
    .await?;
    // Older databases can contain just an account identity and proxy binding.
    let Some((envelope, updated)) = row else {
        return Ok(());
    };
    let mut fields = crypto::open(&store.1, id, &envelope)?;
    if fields
        .extra
        .as_mut()
        .is_some_and(|extra| update.apply(extra))
    {
        let sealed = crypto::seal(&store.1, id, &fields)?;
        sqlx::query("UPDATE upstream_account_data SET envelope=? WHERE account_id=?")
            .bind(sealed)
            .bind(id)
            .execute(&mut *db)
            .await?;
    }
    weekly::save(db, id, fields.extra.as_ref(), &updated).await?;
    Ok(())
}

async fn sweep_one(store: &Store, source: &Candidate, now: i64) -> Result<()> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let changed = sqlx::query(
        "UPDATE upstream_proxies SET status='expired',updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
         WHERE id=? AND status='active' AND deleted_at IS NULL AND expires_at<=? AND expires_at=?
         AND fallback_mode=? AND backup_proxy_id IS ?",
    ).bind(&source.id).bind(now).bind(source.expires_at).bind(&source.fallback_mode)
        .bind(&source.backup_proxy_id).execute(&mut *tx).await?.rows_affected();
    if changed > 0 {
        match resolve(&mut tx, source, now).await? {
            Target::Keep => {
                super::proxy_change::invalidate_expired_proxy_probes(&mut tx, &store.1, &source.id)
                    .await?
            }
            Target::Reassign(target) => {
                let accounts: Vec<(String,bool)> = sqlx::query_as(
                    "UPDATE upstream_accounts SET proxy_fallback_origin_id=coalesce(proxy_fallback_origin_id,proxy_id),proxy_id=?
                     WHERE proxy_id=? AND deleted_at IS NULL AND id IN (SELECT id FROM managed_upstream_accounts) RETURNING id,account_type='apikey'",
                ).bind(target).bind(&source.id).fetch_all(&mut *tx).await?;
                for (id, api_key) in accounts {
                    touch_account(&mut tx, store, &id, ProbeUpdate::for_account(api_key)).await?;
                    sqlx::query(
                        "INSERT OR IGNORE INTO proxy_expiry_notifications(account_id) VALUES(?)",
                    )
                    .bind(id)
                    .execute(&mut *tx)
                    .await?;
                }
            }
        }
    }
    tx.commit().await?;
    Ok(())
}

async fn publish(store: &Store) -> Result<()> {
    let pending: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM proxy_expiry_notifications)")
            .fetch_one(&store.0)
            .await?;
    if pending {
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        sqlx::query("INSERT INTO account_scheduler_events(event_type,payload)
            SELECT 'account_bulk_changed',json_object('account_ids',json_group_array(account_id ORDER BY account_id))
            FROM proxy_expiry_notifications HAVING count(*)>0").execute(&mut *tx).await?;
        sqlx::query("DELETE FROM proxy_expiry_notifications")
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
    }
    Ok(())
}

// On a fresh/unanalyzed database SQLite otherwise prefers the status index and
// sorts every active proxy on each idle tick.
const DUE_PROXIES: &str =
    "SELECT id,expires_at,fallback_mode,backup_proxy_id FROM upstream_proxies INDEXED BY active_proxy_expiry
     WHERE deleted_at IS NULL AND status='active' AND expires_at<=? ORDER BY expires_at,id";

async fn sweep(store: &Store) -> Result<()> {
    // A previously committed move can be published even if this scan times out.
    // A broken outbox must not prevent other proxies from expiring.
    let mut result = publish(store).await;
    let now: i64 = sqlx::query_scalar("SELECT unixepoch()")
        .fetch_one(&store.0)
        .await?;
    let due: Vec<Candidate> = sqlx::query_as(DUE_PROXIES)
        .bind(now)
        .fetch_all(&store.0)
        .await?;
    for source in due {
        if let Err(err) = sweep_one(store, &source, now).await {
            result = Err(err);
        }
    }
    publish(store).await?;
    result
}

pub async fn expire_proxies(store: &Store) -> anyhow::Result<()> {
    sweep(store)
        .await
        .map_err(|_| anyhow::anyhow!("proxy expiry scan deferred"))
}

pub(super) async fn revert(store: &Store, who: &Subject, id: &str) -> Result<()> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    proxies::authorize_write(&mut tx, who).await?;
    let row: Option<(String,bool)> = sqlx::query_as(
        "SELECT proxy_fallback_origin_id,account_type='apikey' AND proxy_id IS NOT proxy_fallback_origin_id
         FROM managed_upstream_accounts WHERE id=? AND deleted_at IS NULL AND proxy_fallback_origin_id IS NOT NULL",
    ).bind(id).fetch_optional(&mut *tx).await?;
    let (origin, clear_probe) = row.ok_or(Error::ProxyFailure(
        StatusCode::BAD_REQUEST,
        "ACCOUNT_NOT_IN_FALLBACK",
        "account is not in proxy fallback state",
    ))?;
    sqlx::query("UPDATE upstream_accounts SET proxy_id=?,proxy_fallback_origin_id=NULL WHERE id=?")
        .bind(&origin)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    touch_account(&mut tx, store, id, ProbeUpdate::for_account(clear_probe)).await?;
    super::record_change(&mut tx, id).await?;
    propagate_shadow_proxy(&mut tx, store, id, Some(&origin)).await?;
    tx.commit().await?;
    Ok(())
}

pub(super) async fn propagate_shadow_proxy(
    db: &mut SqliteConnection,
    store: &Store,
    id: &str,
    proxy: Option<&str>,
) -> Result<()> {
    // A parent has at most one live Spark shadow. Its own origin survives propagation.
    let shadow: Option<(String,bool)> = sqlx::query_as(
        "SELECT id,proxy_id IS ? FROM upstream_accounts WHERE parent_account_id=? AND quota_dimension='spark'
         AND deleted_at IS NULL",
    ).bind(proxy).bind(id).fetch_optional(&mut *db).await?;
    if let Some((shadow, same_proxy)) = shadow {
        sqlx::query("UPDATE upstream_accounts SET proxy_id=? WHERE id=?")
            .bind(proxy)
            .bind(&shadow)
            .execute(&mut *db)
            .await?;
        touch_account(db, store, &shadow, ProbeUpdate::SparkShadow { same_proxy }).await?;
        super::record_change(db, &shadow).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
