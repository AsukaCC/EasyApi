use super::repo::{self, Account};
use crate::{
    Store,
    accounts::{Error, Result, dto::PrivateFields, gemini_oauth, refresh},
    proxies,
};
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::time::{Duration, SystemTime};

pub(super) fn client(proxy: Option<&proxies::ForwardProxy>) -> Result<reqwest::Client> {
    let mut builder = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(30));
    if let Some(proxy) = proxy {
        builder = builder.proxy(proxy.route.clone());
    }
    builder.build().map_err(|_| Error::Storage)
}

fn credential<'a>(fields: &'a PrivateFields, name: &str) -> &'a str {
    fields
        .credentials
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
}

fn due(value: Option<&Value>, now: i64) -> bool {
    let Some(value) = value else {
        return false;
    };
    let expiry = value.as_i64().or_else(|| {
        let text = value.as_str()?;
        text.parse::<i64>().ok().or_else(|| {
            DateTime::parse_from_rfc3339(text)
                .ok()
                .map(|time| time.timestamp())
        })
    });
    expiry.is_some_and(|ts| ts < now.saturating_add(180))
}
fn detect(fields: &PrivateFields) -> bool {
    credential(fields, "project_id").is_empty()
        && fields
            .credentials
            .get("auto_detect_project_id")
            .and_then(Value::as_str)
            == Some("true")
}

pub(in crate::accounts) async fn prepare_catalog(
    store: &Store,
    actor: &super::ProbeActor,
    id: &str,
    envelope: &[u8],
    proxy_id: Option<&str>,
    fields: &mut PrivateFields,
) -> Result<Option<Vec<u8>>> {
    let now = DateTime::<Utc>::from(SystemTime::now()).timestamp();
    if !due(fields.credentials.get("expires_at"), now) && !detect(fields) {
        return Ok(None);
    }
    let mut tx = store.0.begin().await?;
    actor.authorize(&mut tx, id).await?;
    let mut account = repo::load(&mut tx, id)
        .await?
        .ok_or(Error::AccountNotFound)?;
    if account.platform != "gemini"
        || account.kind != "oauth"
        || account.envelope != envelope
        || account.proxy_id.as_deref() != proxy_id
    {
        return Err(Error::Bad("Account changed during credential refresh"));
    }
    let proxy = match proxy_id {
        Some(id) => Some(proxies::ForwardProxy::load(&mut tx, &store.1, id).await?),
        None => None,
    };
    tx.commit().await?;
    prepare(store, actor, id, &mut account, fields, proxy.as_ref()).await?;
    Ok(Some(account.envelope))
}

// A manual refresh and a request-path refresh must contend for the same lease.
pub(super) async fn prepare(
    store: &Store,
    who: &super::ProbeActor,
    id: &str,
    account: &mut Account,
    fields: &mut PrivateFields,
    proxy: Option<&proxies::ForwardProxy>,
) -> Result<()> {
    let now = DateTime::<Utc>::from(SystemTime::now()).timestamp();
    let antigravity = account.platform == "antigravity";
    let refresh_due = if antigravity {
        refresh::grok::expiry(&fields.credentials)
            .is_none_or(|expiry| expiry.timestamp() <= now.saturating_add(180))
    } else {
        due(fields.credentials.get("expires_at"), now)
    };
    if !refresh_due && (antigravity || !detect(fields)) {
        return Ok(());
    }
    let changed = || Error::Bad("Account changed during credential refresh");
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    who.authorize(&mut tx, id).await?;
    if repo::load(&mut tx, id).await?.as_ref() != Some(account) {
        return Err(changed());
    }
    let Some(mut lease) = refresh::Lease::claim(&store.0, &mut tx, id).await? else {
        // The pinned token provider uses the available access token when another refresh owns the lock.
        return Ok(());
    };
    tx.commit().await?;
    let result = async {
        let client = client(proxy)?;
        let mut modified = false;
        if refresh_due {
            let patch = if antigravity {
                let rotated = tokio::time::timeout(
                    Duration::from_secs(8),
                    refresh::antigravity::rotate(fields, &client, false),
                )
                .await
                .unwrap_or(Err(Error::Bad("Antigravity token refresh timed out")));
                match rotated {
                    Ok((patch, _)) => patch,
                    Err(error) => {
                        repo::pause_after_token_failure(store, who, id, account).await?;
                        return Err(error);
                    }
                }
            } else {
                gemini_oauth::rotate(&store.8.gemini_oauth, fields, &client).await?
            };
            fields.credentials.extend(patch);
            modified = true;
        }
        let access = credential(fields, "access_token");
        if !antigravity
            && !access.is_empty()
            && detect(fields)
            && let Some((project, tier)) = gemini_oauth::discover_project(&client, access).await
        {
            fields
                .credentials
                .insert("project_id".into(), project.into());
            if !tier.trim().is_empty() {
                fields.credentials.insert("tier_id".into(), tier.into());
            }
            modified = true;
        }
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        who.authorize(&mut tx, id).await?;
        if !lease.release_on(&mut tx).await?
            || repo::load(&mut tx, id).await?.as_ref() != Some(account)
        {
            return Err(changed());
        }
        if modified {
            refresh::persist(&mut tx, store, id, &account.platform, &account.kind, fields).await?;
            *account = repo::load(&mut tx, id).await?.ok_or_else(changed)?;
        }
        tx.commit().await?;
        lease.disarm();
        Ok(())
    }
    .await;
    if result.is_err() {
        lease.cleanup().await?;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn refresh_window_accepts_legacy_expiries_and_skips_unknown_values() {
        for (value, expected) in [
            (json!(1179), true),
            (json!("1179"), true),
            (json!("1970-01-01T00:19:39Z"), true),
            (json!(1180), false),
            (Value::Null, false),
            (json!("unknown"), false),
        ] {
            assert_eq!(due(Some(&value), 1000), expected);
        }
    }
}
