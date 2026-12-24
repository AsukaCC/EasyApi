//! Resolve a selected OAuth credential before the gateway reserves any balance.
use super::{Account, Attempt, CHANGED, Error, Result, crypto, dto, grok, openai};
use crate::{Store, accounts::temp_rules};
use chrono::{DateTime, Utc};
use std::time::SystemTime;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum TokenState {
    Ready,
    Renew,
    Expired,
}

pub(in crate::accounts) fn state(fields: &dto::Object, now: DateTime<Utc>) -> TokenState {
    if openai::personal(fields) {
        return TokenState::Ready;
    }
    let raw = fields
        .get("expires_at")
        .and_then(|v| v.as_str().or_else(|| v.as_number().map(|n| n.as_str())));
    let expires = raw.and_then(|s| {
        s.parse::<DateTime<Utc>>()
            .ok()
            .or_else(|| DateTime::from_timestamp(s.parse().ok()?, 0))
    });
    let Some(expires) = expires else {
        return TokenState::Ready;
    };
    let refreshable = fields
        .get("refresh_token")
        .and_then(|v| v.as_str())
        .is_some_and(|s| !s.trim().is_empty());
    if refreshable && expires - now < chrono::Duration::minutes(3) {
        TokenState::Renew
    } else if !refreshable && expires <= now {
        TokenState::Expired
    } else {
        TokenState::Ready
    }
}

pub(in crate::accounts) fn grok_state(
    fields: &dto::Object,
    now: DateTime<Utc>,
) -> Option<TokenState> {
    if ["access_token", "refresh_token"].iter().any(|k| {
        fields
            .get(*k)
            .and_then(|v| v.as_str())
            .is_none_or(|v| v.trim().is_empty())
    }) {
        return None;
    }
    Some(match grok::expiry(fields) {
        Some(end) if end - now > chrono::Duration::hours(1) => TokenState::Ready,
        Some(end) if end > now => TokenState::Renew,
        _ => TokenState::Expired,
    })
}

pub(crate) async fn resolve(
    store: &Store,
    selected: &crate::accounts::openai_ws::Account,
    group: Option<&str>,
) -> Result<()> {
    let tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    resolve_selected_token(
        store,
        selected,
        tx,
        crate::accounts::scheduling_pool::Pool::group(group),
    )
    .await
}

pub(crate) async fn resolve_bound_token(
    store: &Store,
    selected: &crate::accounts::openai_ws::Account,
    primary: &str,
    selected_group: &str,
    key: &str,
) -> Result<()> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let pool = match crate::accounts::scheduling_pool::Pool::for_bound_group(
        &mut tx,
        key,
        primary,
        selected_group,
        store.8.simple_mode,
    )
    .await
    {
        Err(sqlx::Error::RowNotFound) => return Err(CHANGED),
        other => other?,
    };
    resolve_selected_token(store, selected, tx, pool).await
}

pub(crate) async fn resolve_selected_token(
    store: &Store,
    selected: &crate::accounts::openai_ws::Account,
    mut tx: sqlx::Transaction<'_, sqlx::Sqlite>,
    pool: crate::accounts::scheduling_pool::Pool,
) -> Result<()> {
    let (id, tag) = selected.credential_owner();
    let eligible:bool=sqlx::query_scalar(concat!("SELECT EXISTS(SELECT 1 FROM managed_upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id
        WHERE a.id=?1 AND d.credential_tag=?2 AND a.platform=?6 AND a.account_type='oauth' AND a.deleted_at IS NULL
        AND ((a.parent_account_id IS NULL AND a.id=?4 AND d.credential_tag=?5) OR EXISTS(SELECT 1 FROM openai_shadow_credentials sc WHERE sc.account_id=a.id AND sc.owner_id=?4 AND sc.owner_tag=?5))
        AND d.status='active' AND d.schedulable AND d.fingerprint_cooldown_until_us IS NULL AND (NOT d.auto_pause OR d.expires_at IS NULL OR d.expires_at>unixepoch())
        AND (?6='openai' OR (?6='grok' AND a.parent_account_id IS NULL AND a.proxy_id IS ?7
             AND coalesce(d.rate_limit_reset_at,0)<=unixepoch() AND coalesce(d.overload_until,0)<=unixepoch()
             AND coalesce(d.temp_unschedulable_until,0)<=unixepoch()))
        AND ", crate::accounts::scheduling_pool::includes!("a.id", "?3", "?8"), ")")).bind(&selected.id).bind(&selected.credential_tag).bind(pool.group_ids_json.as_deref()).bind(id).bind(tag).bind(selected.platform).bind(selected.proxy.as_ref().map(|p| p.id.as_str())).bind(pool.platform_wide).fetch_one(&mut *tx).await?;
    if !eligible {
        return if selected.platform == "grok" {
            Err(CHANGED)
        } else {
            Ok(())
        };
    }
    if selected.platform == "grok"
        && let Some(proxy) = &selected.proxy
        && crate::proxies::migration_proxy_tag(&mut tx, &store.1, &proxy.id).await? != proxy.tag
    {
        return Err(CHANGED);
    }
    resolve_owner_for(store, tx, id, tag, selected.search_needs_metadata).await
}

// Both callers verify the selected account, credential owner and authorization in this transaction.
pub(in crate::accounts) async fn resolve_owner(
    store: &Store,
    tx: sqlx::Transaction<'_, sqlx::Sqlite>,
    id: &str,
    tag: &[u8],
) -> Result<()> {
    resolve_owner_for(store, tx, id, tag, false).await
}
async fn resolve_owner_for(
    store: &Store,
    mut tx: sqlx::Transaction<'_, sqlx::Sqlite>,
    id: &str,
    tag: &[u8],
    require_pat_metadata: bool,
) -> Result<()> {
    let account = Account::load(&mut tx, id).await?;
    let fields = crypto::open(&store.1, id, &account.envelope)?;
    let now = DateTime::<Utc>::from(SystemTime::now());
    let grok_oauth = account.platform == "grok";
    let token_state = if grok_oauth {
        let Some(state) = grok_state(&fields.credentials, now) else {
            return Ok(());
        };
        state
    } else {
        state(&fields.credentials, now)
    };
    match token_state {
        TokenState::Ready
            if require_pat_metadata && openai::needs_pat_metadata(&fields.credentials) =>
        {
            ()
        }
        TokenState::Ready => return Ok(()),
        TokenState::Expired if !grok_oauth => {
            temp_rules::apply_on(
                &mut tx,
                store,
                id,
                tag,
                temp_rules::Change::AuthError(
                    "openai access_token expired and refresh_token is missing".into(),
                ),
                now.timestamp(),
            )
            .await?;
            tx.commit().await?;
            return Ok(());
        }
        TokenState::Renew | TokenState::Expired => (),
    }
    let mut attempt = match Attempt::start(store, &mut tx, id, account, fields).await {
        Ok(attempt) => attempt,
        Err(Error::ProxyFailure(_, "ACCOUNT_REFRESH_IN_PROGRESS", _)) => {
            tx.rollback().await?;
            let waits: &[u64] = if grok_oauth {
                &[25; 80]
            } else {
                &[20, 40, 80, 160]
            };
            for &ms in waits {
                tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
                let held:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM account_refresh_attempts WHERE account_id=? AND expires_at>unixepoch())").bind(id).fetch_one(&store.0).await?;
                if !held {
                    break;
                }
            }
            if grok_oauth {
                let changed: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM upstream_account_data WHERE account_id=? AND credential_tag<>?)")
                    .bind(id).bind(tag).fetch_one(&store.0).await?;
                if !changed {
                    return Err(CHANGED);
                }
            }
            return Ok(());
        }
        Err(e) => return Err(e),
    };
    tx.commit().await?;
    // Finish and persist a remote token rotation even if the input HTTP request is cancelled.
    let store = store.clone();
    let id = id.to_owned();
    tokio::spawn(async move {
        let patch = if grok_oauth {
            let mut patch = grok::rotate(
                &attempt.original.credentials,
                &attempt.client,
                std::time::Duration::from_secs(8),
            )
            .await?;
            // Request-time rotation changes credentials only. Keep the configured regional default.
            patch.remove("base_url");
            patch
        } else {
            openai::rotate(
                &attempt.original.credentials,
                &attempt.client,
                attempt.proxy_url.is_some(),
            )
            .await?
        };
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        if !attempt.lease.release_on(&mut tx).await? {
            return Err(CHANGED);
        }
        attempt.apply_patch(&mut tx, &store, &id, &patch).await?;
        tx.commit().await?;
        attempt.lease.disarm();
        Ok(())
    })
    .await
    .map_err(|_| Error::Storage)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn grok_requires_both_grants_and_uses_the_request_refresh_window() {
        let now = DateTime::from_timestamp(1000, 0).unwrap();
        let mut fields = json!({"access_token":"fixture-a","refresh_token":"fixture-r"})
            .as_object()
            .unwrap()
            .clone();
        for (end, expected) in [
            (json!(4601), TokenState::Ready),
            (json!("4600"), TokenState::Renew),
            (json!("1970-01-01T00:16:40Z"), TokenState::Expired),
            (json!(null), TokenState::Expired),
        ] {
            fields.insert("expires_at".into(), end);
            assert_eq!(grok_state(&fields, now), Some(expected));
        }
        for key in ["refresh_token", "access_token"] {
            let mut missing = fields.clone();
            missing.remove(key);
            assert_eq!(grok_state(&missing, now), None);
        }
    }
    #[test]
    fn selects_refresh_only_for_renewable_tokens_and_handles_legacy_expiries() {
        let now = DateTime::from_timestamp(1000, 0).unwrap();
        for (v, out) in [
            (json!({"expires_at":1000}), TokenState::Expired),
            (json!({"expires_at":"1001"}), TokenState::Ready),
            (
                json!({"expires_at":"1970-01-01T00:16:40Z","refresh_token":"renew"}),
                TokenState::Renew,
            ),
            (
                json!({"expires_at":1181,"refresh_token":"renew"}),
                TokenState::Ready,
            ),
            (
                json!({"expires_at":"unknown","refresh_token":"renew"}),
                TokenState::Ready,
            ),
            (
                json!({"expires_at":999,"auth_mode":"personalAccessToken"}),
                TokenState::Ready,
            ),
        ] {
            assert_eq!(state(v.as_object().unwrap(), now), out);
        }
    }
}
