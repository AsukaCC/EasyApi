//! Read the upstream quota card and refresh its two independent per-row display caches.
pub(super) mod options;
mod redemption;
pub(super) use redemption::check_automatic;
pub(super) mod referrals;
mod repo;
pub(super) use redemption::reset;
pub(super) use repo::save as save_snapshot;
mod windows;
pub(super) use usage::project;
pub(super) use windows::view as passive_windows;
pub(crate) use windows::{UsageProbeTimes, openai_usage};
pub(super) const CACHE_KEYS: [&str; 3] = [CREDITS, RESET, referrals::SNAPSHOT];
mod usage;
use super::{
    Error, account_id, crypto,
    dto::{Object, PrivateFields},
    oauth_response,
    refresh::dispatch::{TokenState, resolve_owner, state},
};
use crate::{
    Store,
    auth::scoped::{AdminCredential, ScopedPermission},
    proxies,
};
use axum::{
    extract::{Path, State},
    http::{
        StatusCode,
        header::{self, HeaderMap, HeaderValue},
    },
    response::{Response, Result as WebResult},
};
use repo::Source;
#[derive(Clone, Copy)]
enum Operation {
    Card,
    Reset,
    Windows,
    ReferralRead,
    ReferralInvite,
}
use serde_json::{Value, json};
use std::time::{Duration, SystemTime};
use usage::Usage;

const USAGE_URL: &str = "https://chatgpt.com/backend-api/wham/usage";
const DETAILS_URL: &str = "https://chatgpt.com/backend-api/wham/rate-limit-reset-credits";
const CREDITS: &str = "codex_credits_snapshot";
const RESET: &str = "codex_reset_credit_snapshot";
const TOKEN: Error = Error::ProxyFailure(
    StatusCode::BAD_GATEWAY,
    "OPENAI_QUOTA_TOKEN_UNAVAILABLE",
    "failed to acquire access token",
);
const FAILED: Error = Error::ProxyFailure(
    StatusCode::BAD_GATEWAY,
    "OPENAI_QUOTA_REQUEST_FAILED",
    "upstream quota request failed",
);
const CHANGED: Error = Error::ProxyFailure(
    StatusCode::CONFLICT,
    "OPENAI_QUOTA_ACCOUNT_CHANGED",
    "account changed during quota query; retry",
);

fn credential<'a>(source: &'a Source, key: &str) -> &'a str {
    source
        .owner_fields
        .credentials
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
}

async fn prepare(
    store: &Store,
    actor: &AdminCredential,
    id: &str,
    operation: Operation,
) -> WebResult<Source> {
    let mut tx = store.0.begin().await.map_err(Error::from)?;
    let before = Source::load(store, &mut tx, actor, id, operation).await?;
    tx.commit().await.map_err(Error::from)?;
    if credential(&before, "auth_mode").eq_ignore_ascii_case("agentIdentity") {
        return Err(Error::ProxyFailure(
            StatusCode::BAD_GATEWAY,
            "OPENAI_QUOTA_AUTH_FAILED",
            "Agent Identity authentication is unavailable",
        )
        .into());
    }
    match state(&before.owner_fields.credentials, SystemTime::now().into()) {
        TokenState::Ready => return Ok(before),
        TokenState::Expired => return Err(TOKEN.into()),
        TokenState::Renew => {}
    }
    let mut tx = store
        .0
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(Error::from)?;
    let current = Source::load(store, &mut tx, actor, id, operation).await?;
    if !before.same_source(&current) {
        return Err(CHANGED.into());
    }
    resolve_owner(store, tx, &current.owner_id, &current.owner_tag)
        .await
        .map_err(|_| TOKEN)?;
    let mut tx = store.0.begin().await.map_err(Error::from)?;
    let renewed = Source::load(store, &mut tx, actor, id, operation).await?;
    tx.commit().await.map_err(Error::from)?;
    if renewed.owner_id != before.owner_id
        || credential(&renewed, "auth_mode").eq_ignore_ascii_case("agentIdentity")
    {
        return Err(CHANGED.into());
    }
    Ok(renewed)
}

fn oauth_headers(source: &Source) -> super::Result<HeaderMap> {
    let mut headers =
        super::codex_catalog::account_headers(&source.owner_fields.credentials).ok_or(TOKEN)?;
    let token = credential(source, "access_token");
    if token.is_empty() {
        return Err(TOKEN);
    }
    let mut bearer = HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| TOKEN)?;
    bearer.set_sensitive(true);
    headers.insert(header::AUTHORIZATION, bearer);
    Ok(headers)
}

fn headers(source: &Source) -> super::Result<HeaderMap> {
    let mut headers = oauth_headers(source)?;
    if !headers.contains_key("chatgpt-account-id") {
        let org = credential(source, "organization_id");
        if org.is_empty() {
            return Err(Error::ProxyFailure(
                StatusCode::BAD_REQUEST,
                "OPENAI_QUOTA_MISSING_ACCOUNT_ID",
                "chatgpt_account_id is missing; please re-authorize this account",
            ));
        }
        let mut id = HeaderValue::from_str(org).map_err(|_| TOKEN)?;
        id.set_sensitive(true);
        headers.insert("chatgpt-account-id", id);
    }
    headers.insert(header::ACCEPT, HeaderValue::from_static("application/json"));
    headers.insert("openai-beta", HeaderValue::from_static("codex-1"));
    headers.insert(
        header::USER_AGENT,
        HeaderValue::from_static(concat!("EasyApi/", env!("CARGO_PKG_VERSION"))),
    );
    Ok(headers)
}

fn client(source: &Source, headers: HeaderMap) -> super::Result<reqwest::Client> {
    let mut builder = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none());
    if let Some(proxy) = &source.proxy {
        builder = builder.proxy(proxy.route.clone())
    }
    builder.default_headers(headers).build().map_err(|_| FAILED)
}
async fn details(client: &reqwest::Client) -> Option<Value> {
    let response = client
        .get(DETAILS_URL)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    oauth_response::read_json::<Value>(response, 1 << 20)
        .await
        .ok()
}
async fn fetch(source: &Source) -> super::Result<Usage> {
    fetch_usage(source, true).await
}
async fn fetch_usage(source: &Source, with_details: bool) -> super::Result<Usage> {
    let client = client(source, headers(source)?)?;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    let mut usage: Usage = tokio::time::timeout_at(deadline, async {
        let response = client.get(USAGE_URL).send().await.map_err(|_| FAILED)?;
        let status = response.status();
        if !status.is_success() {
            let status = match status.as_u16() {
                401 | 403 | 429 => status,
                _ => StatusCode::BAD_GATEWAY,
            };
            return Err(Error::ProxyFailure(
                status,
                "OPENAI_QUOTA_UPSTREAM_ERROR",
                "upstream quota query failed",
            ));
        }
        oauth_response::read_json(response, 1 << 20)
            .await
            .map_err(|_| FAILED)
    })
    .await
    .map_err(|_| FAILED)??;
    usage.fetched_at = chrono::DateTime::<chrono::Utc>::from(SystemTime::now()).timestamp();
    if !usage.matches(source) {
        return Err(CHANGED);
    }
    if with_details
        && let Ok(Some(value)) = tokio::time::timeout_at(deadline, details(&client)).await
        && !echoes_credential(&value, source)
    {
        usage.merge_details(&value)
    }
    if echoes_credential(&json!(&usage), source) {
        return Err(FAILED);
    }
    Ok(usage)
}

fn echoes_credential(value: &Value, source: &Source) -> bool {
    match value {
        Value::String(text) => super::probe_account::echoes_secret(
            &source.owner_fields.credentials,
            None,
            source.proxy.as_ref(),
            &HeaderMap::new(),
            text,
        ),
        Value::Array(items) => items.iter().any(|v| echoes_credential(v, source)),
        Value::Object(object) => object.values().any(|v| echoes_credential(v, source)),
        _ => false,
    }
}

async fn run(
    store: Store,
    actor: AdminCredential,
    raw: String,
    refresh: bool,
) -> WebResult<Response> {
    let id = account_id(&raw).map_err(|_| Error::Bad("Invalid account ID"))?;
    let before = prepare(&store, &actor, &id, Operation::Card).await?;
    let mut usage = fetch(&before).await?;
    let mut tx = if refresh {
        store.0.begin_with("BEGIN IMMEDIATE").await
    } else {
        store.0.begin().await
    }
    .map_err(Error::from)?;
    let current = Source::load(&store, &mut tx, &actor, &id, Operation::Card).await?;
    if !current.same_source(&before) {
        return Err(CHANGED.into());
    }
    if !current.show_identity {
        usage.hide_identity()
    }
    let mut result = json!(usage);
    if refresh {
        let mut updates = Object::new();
        if current.can_replace(&before, CREDITS) {
            updates.insert(CREDITS.into(), usage.credit_snapshot());
        }
        if current.can_replace(&before, RESET)
            && let Some(reset) = usage.reset_snapshot()
        {
            updates.insert(RESET.into(), reset);
        }
        let credits = updates.contains_key(CREDITS);
        let resets = updates.contains_key(RESET);
        let saved = if updates.is_empty() {
            false
        } else if repo::save(&store, &mut tx, &id, updates).await.is_ok() {
            tx.commit().await.is_ok()
        } else {
            tx.rollback().await.map_err(Error::from)?;
            false
        };
        result["credits_cache_persisted"] = json!(credits && saved);
        result["cache_persisted"] = json!(resets && saved);
    } else {
        tx.commit().await.map_err(Error::from)?
    }
    Ok(proxies::success(result))
}

pub(super) async fn query(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(id): Path<String>,
) -> WebResult<Response> {
    run(store, actor, id, false).await
}
pub(super) async fn refresh(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(id): Path<String>,
) -> WebResult<Response> {
    run(store, actor, id, true).await
}

/// Called with no admission transaction held, and with a shared request deadline.
pub(super) async fn probe_credits(store: &Store, id: &str, tag: &[u8]) -> super::Result<()> {
    let source = {
        let mut db = store.0.acquire().await?;
        let source = Source::active_parent(store, &mut db, id).await?;
        if source.owner_tag != tag {
            return Err(CHANGED);
        }
        source
    };
    let usage = fetch_usage(&source, false).await?;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let current = Source::active_parent(store, &mut tx, id).await?;
    if !current.same_source(&source) || !current.can_replace(&source, CREDITS) {
        return Err(CHANGED);
    }
    let mut updates = Object::new();
    if current.can_replace(&source, "codex_usage_updated_at")
        && let Some(windows) = usage.windows(false, SystemTime::now().into())
    {
        updates.extend(windows);
    }
    let mut credits = Object::new();
    credits.insert(CREDITS.into(), usage.credit_snapshot());
    if super::openai_quota_pause::credit(&credits, SystemTime::now().into()).is_some() {
        updates.extend(credits);
    }
    if updates.is_empty() {
        return Ok(());
    }
    repo::save(store, &mut tx, id, updates).await?;
    tx.commit().await?;
    Ok(())
}
