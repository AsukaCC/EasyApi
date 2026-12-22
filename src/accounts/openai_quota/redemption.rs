//! Consume one upstream reset credit and then recover the selected account independently of the card cache.
mod attempt;
use super::*;
use crate::accounts::{list, recovery};
use attempt::Attempt;
use tokio::time::{Instant, timeout_at};

const URL: &str = "https://chatgpt.com/backend-api/wham/rate-limit-reset-credits/consume";
const REQUEST_FAILED: Error = Error::ProxyFailure(
    StatusCode::BAD_GATEWAY,
    "OPENAI_QUOTA_RESET_REQUEST_FAILED",
    "upstream quota reset outcome unavailable",
);
const RECOVER_WARNING: &str = "account_state_recovery_failed";
const CACHE_WARNING: &str = "reset_credit_cache_refresh_failed";
const ACCOUNT_WARNING: &str = "account_state_refresh_failed";

fn receipt(value: &Value) -> Option<Value> {
    let doc = value.as_object()?;
    fn string(v: &Value) -> Option<&str> {
        if v.is_null() { Some("") } else { v.as_str() }
    }
    let code = string(doc.get("code").unwrap_or(&Value::Null))?;
    let count = match doc.get("windows_reset") {
        None | Some(Value::Null) => 0,
        Some(n) => n.as_i64()?,
    };
    let mut out = json!({"code":code,"windows_reset":count,"cache_refreshed":false,"account_state_recovered":false});
    if let Some(raw) = doc.get("credit").filter(|v| !v.is_null()) {
        let raw = raw.as_object()?;
        let mut credit = Object::new();
        for field in [
            "id",
            "reset_type",
            "status",
            "granted_at",
            "expires_at",
            "redeem_started_at",
            "redeemed_at",
        ] {
            let Some(v) = raw.get(field) else { continue };
            let s = string(v)?;
            if !s.is_empty() {
                credit.insert(field.into(), s.into());
            }
        }
        out["credit"] = credit.into();
    }
    Some(out)
}

fn seal_target(
    store: &Store,
    id: &str,
    credit: Option<&str>,
) -> super::super::Result<Option<Vec<u8>>> {
    credit
        .map(|value| {
            crypto::seal_bytes(
                &store.1,
                &format!("reset-credit:{id}"),
                &serde_json::to_vec(value).map_err(|_| Error::Storage)?,
            )
        })
        .transpose()
}

async fn consume(
    store: &Store,
    client: &reqwest::Client,
    source: &Source,
    attempt: &Attempt,
) -> Result<Value, (Error, bool)> {
    let mut body = json!({"redeem_request_id":attempt.redeem_id});
    if let Some(envelope) = &attempt.target {
        let credit: String = crypto::open_json(
            &store.1,
            &format!("reset-credit:{}", source.owner_id),
            envelope,
        )
        .map_err(|e| (e, false))?;
        body["credit_id"] = credit.into();
    }
    let response = client
        .post(URL)
        .timeout(Duration::from_secs(20))
        .header(header::CONTENT_TYPE, "application/json")
        .body(body.to_string())
        .send()
        .await
        .map_err(|_| (REQUEST_FAILED, false))?;
    let status = response.status();
    if !status.is_success() {
        let mapped = match status.as_u16() {
            401 | 403 | 429 => status,
            _ => StatusCode::BAD_GATEWAY,
        };
        let definitive = matches!(status.as_u16(), 400 | 401 | 403 | 404 | 405 | 422 | 429);
        return Err((
            Error::ProxyFailure(
                mapped,
                "OPENAI_QUOTA_RESET_UPSTREAM_ERROR",
                "upstream quota reset failed",
            ),
            definitive,
        ));
    }
    let raw: Value = oauth_response::read_json(response, 1 << 20)
        .await
        .map_err(|_| (REQUEST_FAILED, false))?;
    let result = receipt(&raw).ok_or((REQUEST_FAILED, false))?;
    if echoes_credential(&result, source) {
        return Err((REQUEST_FAILED, false));
    }
    Ok(result)
}

async fn authorized(
    store: &Store,
    actor: &AdminCredential,
    id: &str,
    before: &Source,
    tx: &mut sqlx::SqliteConnection,
) -> WebResult<Source> {
    let current = Source::load(store, tx, actor, id, Operation::Reset).await?;
    if !current.same_source(before) {
        return Err(CHANGED.into());
    }
    Ok(current)
}

async fn recover(
    store: &Store,
    actor: &AdminCredential,
    id: &str,
    before: &Source,
) -> WebResult<()> {
    let mut tx = store
        .0
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(Error::from)?;
    authorized(store, actor, id, before, &mut tx).await?;
    recovery::change_on(&mut tx, store, id, recovery::Action::Recover).await?;
    tx.commit().await.map_err(Error::from)?;
    Ok(())
}

async fn refresh_cache(
    store: &Store,
    actor: &AdminCredential,
    id: &str,
    before: &Source,
) -> WebResult<Usage> {
    let usage = fetch(before).await?;
    let snapshot = usage.reset_snapshot().ok_or(FAILED)?;
    let mut tx = store
        .0
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(Error::from)?;
    let current = authorized(store, actor, id, before, &mut tx).await?;
    if !current.can_replace(before, RESET) {
        return Err(CHANGED.into());
    }
    repo::save(
        store,
        &mut tx,
        id,
        [(RESET.to_owned(), snapshot)].into_iter().collect(),
    )
    .await?;
    tx.commit().await.map_err(Error::from)?;
    Ok(usage)
}

fn display_account(source: &Source, account: Value, groups: &[String]) -> Option<Value> {
    let Some(policy) = source.scope.as_ref() else {
        return Some(account);
    };
    if !policy.allows_account("accounts.read", "openai", "oauth", groups) {
        return None;
    }
    let mut out = Object::new();
    for field in [
        "id",
        "name",
        "notes",
        "platform",
        "type",
        "status",
        "schedulable",
        "concurrency",
        "priority",
        "expires_at",
        "rate_limit_reset_at",
        "overload_until",
        "temp_unschedulable_until",
    ] {
        out.insert(field.into(), account[field].clone());
    }
    out.insert(
        "group_ids".into(),
        json!(
            groups
                .iter()
                .filter(|g| policy.allows_account_group(
                    "accounts.read",
                    "openai",
                    "oauth",
                    groups,
                    g
                ))
                .collect::<Vec<_>>()
        ),
    );
    let mut mapping = Object::new();
    if let Some(models) = source
        .owner_fields
        .credentials
        .get("model_mapping")
        .and_then(Value::as_object)
    {
        for (name, v) in models {
            if v.is_string() {
                mapping.insert(name.clone(), v.clone());
            }
        }
    }
    let mut credentials = Object::from_iter([("model_mapping".into(), Value::Object(mapping))]);
    let mut extra = Object::new();
    if source.show_identity {
        out.insert("created_at".into(), account["created_at"].clone());
        for key in ["email", "plan_type", "subscription_expires_at"] {
            if let Some(s) = source
                .owner_fields
                .credentials
                .get(key)
                .and_then(Value::as_str)
            {
                credentials.insert(key.into(), s.into());
            }
        }
        if let Some(s) = source
            .row_extra
            .as_ref()
            .and_then(|m| m.get("email"))
            .and_then(Value::as_str)
        {
            extra.insert("email".into(), s.into());
        }
    }
    let show_usage = policy.allows_account("accounts.usage.read", "openai", "oauth", groups);
    if show_usage {
        for key in [
            "codex_usage_updated_at",
            "codex_7d_used_percent",
            "codex_7d_reset_at",
        ] {
            if let Some(v) = account["extra"].get(key) {
                extra.insert(key.into(), v.clone());
            }
        }
    }
    out.insert("credentials".into(), credentials.into());
    if source.show_identity || show_usage {
        out.insert("extra".into(), extra.into());
    }
    Some(out.into())
}

async fn display(
    store: &Store,
    actor: &AdminCredential,
    id: &str,
    before: &Source,
    mut quota: Option<Usage>,
    result: &mut Value,
) -> WebResult<()> {
    let mut tx = store.0.begin().await.map_err(Error::from)?;
    let current = authorized(store, actor, id, before, &mut tx).await?;
    if current.can_read_quota
        && let Some(usage) = quota.as_mut()
    {
        if !current.show_identity {
            usage.hide_identity();
        }
        result["quota"] = json!(usage);
    }
    let account = list::detail(&mut tx, store, id).await?;
    let groups = serde_json::from_value::<Vec<String>>(account["group_ids"].clone())
        .map_err(|_| Error::Storage)?;
    if let Some(account) = display_account(&current, account, &groups) {
        result["account"] = account;
    }
    Ok(())
}

async fn postprocess(
    store: &Store,
    actor: &AdminCredential,
    id: &str,
    before: &Source,
    result: &mut Value,
) {
    let deadline = Instant::now() + Duration::from_secs(8);
    if !matches!(
        timeout_at(deadline, recover(store, actor, id, before)).await,
        Ok(Ok(()))
    ) {
        result["warning_code"] = RECOVER_WARNING.into();
        return;
    }
    result["account_state_recovered"] = true.into();
    let quota = match timeout_at(
        deadline - Duration::from_millis(500),
        refresh_cache(store, actor, id, before),
    )
    .await
    {
        Ok(Ok(usage)) => {
            result["cache_refreshed"] = true.into();
            Some(usage)
        }
        _ => {
            result["warning_code"] = CACHE_WARNING.into();
            None
        }
    };
    if !matches!(
        timeout_at(deadline, display(store, actor, id, before, quota, result)).await,
        Ok(Ok(()))
    ) && result.get("warning_code").is_none()
    {
        result["warning_code"] = ACCOUNT_WARNING.into();
    }
}

pub(in crate::accounts) async fn reset(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(raw): Path<String>,
) -> WebResult<Response> {
    let id = account_id(&raw).map_err(|_| Error::Bad("Invalid account ID"))?;
    let source = prepare(&store, &actor, &id, Operation::Reset).await?;
    let headers = headers(&source)?;
    let tag = crypto::tag(
        &store.1,
        b"openai-quota-redemption",
        headers["chatgpt-account-id"].as_bytes(),
    );
    let client = client(&source, headers)?;
    let mut selection = Usage::default();
    if let Ok(Some(value)) = tokio::time::timeout(Duration::from_secs(3), details(&client)).await
        && !echoes_credential(&value, &source)
    {
        selection.merge_details(&value);
    }
    let target = seal_target(&store, &id, selection.selected_credit.as_deref())?;
    let mut tx = store
        .0
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(Error::from)?;
    authorized(&store, &actor, &id, &source, &mut tx).await?;
    let attempt = Attempt::claim(&mut tx, &id, tag, target).await?;
    tx.commit().await.map_err(Error::from)?;
    // The caller can close the modal while the provider is accepting the non-refundable credit.
    tokio::spawn(async move {
        match consume(&store, &client, &source, &attempt).await {
            Ok(mut result) => {
                postprocess(&store, &actor, &id, &source, &mut result).await;
                // If cleanup is interrupted the next attempt reuses the provider's request ID.
                let _ = attempt.finish(&store.0, true).await;
                Ok(proxies::success(result))
            }
            Err((error, definitive)) => {
                let _ = attempt.finish(&store.0, definitive).await;
                Err(error)
            }
        }
    })
    .await
    .map_err(|_| Error::Storage)?
    .map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn receipt_projects_only_typed_credit_fields() {
        let value = receipt(&json!({"credit":{"id":"sample","expires_at":null,"extension":"hidden"},"trace":"hidden"})).unwrap();
        assert_eq!(
            value,
            json!({"code":"","windows_reset":0,"credit":{"id":"sample"},"cache_refreshed":false,"account_state_recovered":false})
        );
        assert!(receipt(&json!({"credit":{"id":123}})).is_none());
    }
}

/// Run after a header snapshot has committed. Queries and redemptions never hold a database lock.
pub(in crate::accounts) fn check_automatic(store: &Store, id: &str) {
    let store = store.clone();
    let id = id.to_owned();
    tokio::spawn(async move {
        if !matches!(
            tokio::time::timeout(Duration::from_secs(90), automatic(&store, &id)).await,
            Ok(Ok(()))
        ) {
            eprintln!("automatic quota reset not completed");
        }
    });
}

fn should_reset(
    source: &Source,
    snapshot: Option<&Object>,
    config: &crate::settings::platform_gateway::Settings,
    credits: Option<&Value>,
) -> bool {
    let Some(extra) = source.row_extra.as_ref() else {
        return false;
    };
    let now: chrono::DateTime<chrono::Utc> = SystemTime::now().into();
    if extra.get("auto_reset_credit_enabled") != Some(&Value::Bool(true)) {
        return false;
    }
    let cached = credits.or_else(|| extra.get(RESET));
    let lead_minutes = extra
        .get(options::LEAD_MINUTES)
        .and_then(Value::as_i64)
        .unwrap_or_else(|| i64::from(config.reset_lead_minutes));
    if (1..=10080).contains(&lead_minutes)
        && let Some(items) = cached.and_then(|v| v["credits"].as_array())
    {
        let deadline = now + chrono::Duration::minutes(lead_minutes);
        let expiring = items
            .iter()
            .filter_map(|item| {
                item["expires_at"]
                    .as_str()?
                    .parse::<chrono::DateTime<chrono::Utc>>()
                    .ok()
            })
            .any(|expires| expires > now && expires <= deadline);
        if expiring {
            return true;
        }
    }
    options::triggered(extra, snapshot.unwrap_or(extra), now, config)
}

async fn automatic(store: &Store, id: &str) -> super::super::Result<()> {
    let (before, config) = {
        let mut db = store.0.acquire().await?;
        (
            Source::active_parent(store, &mut db, id).await?,
            crate::settings::platform_gateway::load(&mut db).await?,
        )
    };
    if !should_reset(&before, None, &config, None) {
        return Ok(());
    }
    let headers = headers(&before)?;
    let tag = crypto::tag(
        &store.1,
        b"openai-quota-redemption",
        headers["chatgpt-account-id"].as_bytes(),
    );
    // Keep this cooldown on failures and ambiguous upstream outcomes too.
    if sqlx::query("INSERT INTO codex_auto_reset_backoff(account_id,retry_after) VALUES(?,unixepoch()+180) ON CONFLICT(account_id) DO UPDATE SET retry_after=excluded.retry_after WHERE retry_after<=unixepoch()")
        .bind(id).execute(&store.0).await?.rows_affected()==0 {return Ok(());}
    let usage = fetch(&before).await?;
    let windows = usage
        .windows(false, SystemTime::now().into())
        .unwrap_or_default();
    let Some(credit) = usage.selected_credit.as_deref() else {
        return Ok(());
    };
    let credits = usage.reset_snapshot().unwrap_or(Value::Null);
    if !should_reset(&before, Some(&windows), &config, Some(&credits)) {
        return Ok(());
    }
    let client = client(&before, headers)?;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let current = Source::active_parent(store, &mut tx, id).await?;
    let latest = crate::settings::platform_gateway::load(&mut tx).await?;
    if !before.same_source(&current)
        || !should_reset(&current, None, &latest, None)
        || !should_reset(&current, Some(&windows), &latest, Some(&credits))
    {
        return Ok(());
    }
    // Never turn an ambiguous manual redemption into an automatic one.
    if sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM openai_quota_redemptions WHERE account_id=?)",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?
    {
        return Ok(());
    }
    let attempt = Attempt::claim(&mut tx, id, tag, seal_target(store, id, Some(credit))?).await?;
    tx.commit().await?;
    let result = match consume(store, &client, &before, &attempt).await {
        Ok(result) => result,
        Err((error, definitive)) => {
            attempt.finish(&store.0, definitive).await?;
            return Err(error);
        }
    };
    // A confirmed redemption must not become an ambiguous attempt if recovery fails.
    let recovered = if result["windows_reset"].as_i64().unwrap_or(0) > 0 {
        recover_automatic(store, id, &before).await
    } else {
        Ok(())
    };
    attempt.finish(&store.0, true).await?;
    recovered
}

async fn recover_automatic(store: &Store, id: &str, before: &Source) -> super::super::Result<()> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let current = Source::active_parent(store, &mut tx, id).await?;
    if !before.same_source(&current) {
        return Err(CHANGED);
    }
    recovery::change_on(&mut tx, store, id, recovery::Action::Recover).await?;
    tx.commit().await?;
    let refreshed = fetch(before).await?;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let current = Source::active_parent(store, &mut tx, id).await?;
    if !current.same_source(before) {
        return Err(CHANGED);
    }
    let mut updates = refreshed
        .windows(false, SystemTime::now().into())
        .unwrap_or_default();
    if let Some(snapshot) = refreshed.reset_snapshot() {
        updates.insert(RESET.into(), snapshot);
    }
    updates.insert(CREDITS.into(), refreshed.credit_snapshot());
    repo::save(store, &mut tx, id, updates).await?;
    tx.commit().await?;
    Ok(())
}
