//! xAI token exchange for the account editor, browser authorization and connectivity probes.
pub(in crate::accounts) mod browser;
pub(in crate::accounts) mod reconcile;
pub(in crate::accounts) mod sanity;
use super::*;
use crate::accounts::{FullAdmin, oauth_response};
use axum::{body::Bytes, http::header};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, SecondsFormat, Utc};
use serde::Deserialize;
use std::time::SystemTime;

pub(super) const MISSING_PROXY: Error = Error::ProxyFailure(
    StatusCode::BAD_REQUEST,
    "GROK_OAUTH_PROXY_NOT_FOUND",
    "configured proxy was not found",
);
const INVALID: Error = Error::ProxyFailure(
    StatusCode::BAD_GATEWAY,
    "GROK_OAUTH_INVALID_TOKEN_RESPONSE",
    "grok oauth token response missing access_token or invalid expiry",
);
const FAILED: Error = Error::ProxyFailure(
    StatusCode::BAD_GATEWAY,
    "GROK_OAUTH_REQUEST_FAILED",
    "Grok OAuth request failed",
);
const CLIENT_ID: &str = "b1a00492-073a-47ea-816f-4c329264a828";

pub(in crate::accounts) async fn grant_tag(
    db: &mut SqliteConnection,
    id: &str,
) -> sqlx::Result<Vec<u8>> {
    sqlx::query_scalar("SELECT coalesce(grok_oauth_grant_tag,credential_tag) FROM upstream_account_data WHERE account_id=?")
        .bind(id).fetch_one(db).await
}

// Only call on a successful refresh-token exchange. A response that changes
// the OAuth principal or client must not inherit a previous WS conversation.
pub(super) fn same_grant(original: &dto::Object, patch: &dto::Object) -> bool {
    let scopes = |value: &str| {
        value
            .split_ascii_whitespace()
            .map(str::to_owned)
            .collect::<std::collections::BTreeSet<_>>()
    };
    let kind = text(original, "token_type");
    !text(patch, "access_token").is_empty()
        && ["sub", "team_id", "email"]
            .iter()
            .all(|k| patch.get(*k).is_none_or(|v| original.get(*k) == Some(v)))
        && patch.get("client_id").is_none_or(|v| {
            v.as_str() == Some(effective_client_id(text(original, "client_id")).as_str())
        })
        && patch.get("token_type").is_none_or(|v| {
            v.as_str().is_some_and(|s| {
                s.eq_ignore_ascii_case(if kind.is_empty() { "Bearer" } else { kind })
            })
        })
        && patch.get("scope").is_none_or(|v| {
            v.as_str()
                .is_some_and(|s| scopes(s) == scopes(text(original, "scope")))
        })
}

pub(super) async fn persist_rotation(
    db: &mut SqliteConnection,
    store: &Store,
    id: &str,
    fields: &mut dto::PrivateFields,
    same_grant: bool,
) -> Result<()> {
    let grant = if same_grant {
        Some(grant_tag(db, id).await?)
    } else {
        None
    };
    super::persist(db, store, id, "grok", "oauth", fields).await?;
    if let Some(grant) = grant {
        sqlx::query("UPDATE upstream_account_data SET grok_oauth_grant_tag=? WHERE account_id=?")
            .bind(grant)
            .bind(id)
            .execute(&mut *db)
            .await?;
    }
    Ok(())
}

fn env(key: &str, default: &str) -> String {
    std::env::var(key)
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| default.to_owned())
}

fn effective_client_id(id: &str) -> String {
    if id.trim().is_empty() {
        env("XAI_OAUTH_CLIENT_ID", CLIENT_ID)
    } else {
        id.trim().into()
    }
}

const AUTHORIZE_URL: &str = "https://auth.x.ai/oauth2/authorize";
const TOKEN_URL: &str = "https://auth.x.ai/oauth2/token";
const REDIRECT_URI: &str = "http://127.0.0.1:56121/callback";

fn env_switch(key: &str) -> bool {
    matches!(
        env(key, "").to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "y" | "on"
    )
}

fn endpoint(key: &str, default: &str) -> Result<reqwest::Url> {
    let url = reqwest::Url::parse(&env(key, default)).map_err(|_| FAILED)?;
    validate_oauth_endpoint(&url, env_switch("XAI_ALLOW_UNSAFE_URL_OVERRIDES"))
        .map_err(|_| FAILED)?;
    Ok(url)
}

fn validate_oauth_endpoint(
    url: &reqwest::Url,
    allow_override: bool,
) -> std::result::Result<(), &'static str> {
    let host = url.host_str().ok_or("invalid host")?;
    if !matches!(url.scheme(), "http" | "https") || (!allow_override && url.scheme() != "https") {
        return Err("invalid url scheme");
    }
    if url.port() == Some(0) {
        return Err("invalid port");
    }
    if !url.username().is_empty() || url.password().is_some() || url.fragment().is_some() {
        return Err("invalid url: unexpected userinfo or fragment");
    }
    if !allow_override && !(host == "x.ai" || host.ends_with(".x.ai")) {
        return Err("host is not allowed");
    }
    Ok(())
}

fn text<'a>(fields: &'a dto::Object, key: &str) -> &'a str {
    fields.get(key).and_then(Value::as_str).unwrap_or("").trim()
}

const REAUTH_FLAG: &str = "grok_needs_reauth";
const REAUTH_REASON: &str = "grok_needs_reauth_reason";
const REAUTH_AT: &str = "grok_needs_reauth_at";

pub(in crate::accounts) const REAUTH_FIELDS: [&str; 3] = [REAUTH_FLAG, REAUTH_REASON, REAUTH_AT];

pub(in crate::accounts) fn needs_reauth(fields: &dto::PrivateFields, in_error: bool) -> bool {
    let flag = fields.extra.as_ref().and_then(|e| e.get(REAUTH_FLAG));
    if flag.is_some_and(|v| {
        v == true
            || v.as_str()
                .is_some_and(|s| s.eq_ignore_ascii_case("true") || s == "1")
    }) {
        return true;
    }
    in_error && {
        let message = fields.error_message.to_ascii_lowercase();
        message.contains("spending limit") || message.contains("reauthorize")
    }
}

pub(in crate::accounts) fn clear_reauth(fields: &mut dto::PrivateFields) {
    let extra = fields.extra.get_or_insert_with(Map::new);
    extra.insert(REAUTH_FLAG.into(), false.into());
    extra.insert(REAUTH_REASON.into(), "".into());
    extra.insert(REAUTH_AT.into(), "".into());
}

fn clear_refreshed_reauth(original: &dto::PrivateFields, current: &mut dto::PrivateFields) {
    if needs_reauth(original, false)
        && REAUTH_FIELDS.iter().all(|key| {
            original.extra.as_ref().and_then(|e| e.get(*key))
                == current.extra.as_ref().and_then(|e| e.get(*key))
        })
    {
        clear_reauth(current);
    }
}

pub(in crate::accounts) fn expiry(fields: &dto::Object) -> Option<DateTime<Utc>> {
    let value = fields.get("expires_at")?;
    let raw = value
        .as_str()
        .or_else(|| value.as_number().map(|n| n.as_str()))?;
    raw.parse()
        .ok()
        .or_else(|| DateTime::from_timestamp(raw.parse().ok()?, 0))
}

pub(in crate::accounts) fn due(id: &str, fields: &dto::Object, now: i64) -> bool {
    if text(fields, "refresh_token").is_empty() {
        return false;
    }
    due_with_window(id, fields, now, 3600)
}

fn id_hash(id: &str) -> u32 {
    id.bytes().fold(2166136261_u32, |hash, c| {
        (hash ^ u32::from(c)).wrapping_mul(16777619)
    })
}

fn due_with_window(id: &str, fields: &dto::Object, now: i64, window: i64) -> bool {
    let skew = window - i64::from(id_hash(id) % 180);
    text(fields, "access_token").is_empty()
        || expiry(fields).is_none_or(|end| end.timestamp().saturating_sub(now) < skew)
}

pub(in crate::accounts) fn claims(token: &str) -> dto::Object {
    token
        .split('.')
        .nth(1)
        .and_then(|s| URL_SAFE_NO_PAD.decode(s).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub(in crate::accounts) fn tier(value: &Value) -> Option<String> {
    const TIERS: [&str; 8] = [
        "free",
        "supergrok",
        "x_basic",
        "x_premium",
        "x_premium_plus",
        "supergrok_heavy",
        "supergrok_lite",
        "supergrok_plus",
    ];
    let numeric = value
        .as_u64()
        .or_else(|| {
            value
                .as_f64()
                .filter(|n| n.is_finite() && *n >= 0.0)
                .map(|n| n as u64)
        })
        .or_else(|| value.as_str()?.trim().parse().ok());
    if let Some(n) = numeric {
        return Some(
            usize::try_from(n)
                .ok()
                .and_then(|i| TIERS.get(i))
                .map_or_else(|| n.to_string(), |s| s.to_string()),
        );
    }
    normalize_tier(value.as_str()?)
}

// Display labels from credentials and quota headers are strings. Only the
// access-token tier claim interprets a numeric string as an enum value.
pub(in crate::accounts) fn normalize_tier(label: &str) -> Option<String> {
    let name = label
        .trim()
        .to_ascii_lowercase()
        .replace('-', "_")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("_");
    Some(
        match name.as_str() {
            "" => return None,
            "grok_free" | "grokfree" | "free_tier" | "freetier" | "grok_basic" | "grokbasic" => {
                "free"
            }
            "grokpro" => "supergrok",
            "supergroklite" => "supergrok_lite",
            "supergrokheavy" => "supergrok_heavy",
            "supergrokpro" => "supergrok_pro",
            "supergrokplus" => "supergrok_plus",
            "xbasic" | "basic" => "x_basic",
            "xpremium" => "x_premium",
            "xpremiumplus" | "x_premium+" => "x_premium_plus",
            _ => return Some(name),
        }
        .into(),
    )
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Tokens {
    access_token: Option<String>,
    refresh_token: Option<String>,
    id_token: Option<String>,
    expires_in: Option<i64>,
    token_type: Option<String>,
    scope: Option<String>,
}

impl Tokens {
    fn info(self, original: &str, client_id: &str, now: i64) -> Result<dto::Object> {
        let access = self
            .access_token
            .filter(|s| !s.trim().is_empty())
            .ok_or(INVALID)?;
        let ttl = self.expires_in.filter(|n| *n > 0).unwrap_or(6 * 3600);
        let end = now
            .checked_add(ttl)
            .filter(|n| DateTime::from_timestamp(*n, 0).is_some())
            .ok_or(INVALID)?;
        let access_claims = claims(&access);
        let id = self.id_token.unwrap_or_default();
        let id_claims = claims(&id);
        let mut out = dto::Object::new();
        for key in ["email", "sub", "team_id"] {
            if let Some(s) = [&id_claims, &access_claims]
                .into_iter()
                .map(|m| text(m, key))
                .find(|s| !s.is_empty())
            {
                out.insert(key.into(), s.into());
            }
        }
        if let Some(plan) = access_claims.get("tier").and_then(tier) {
            out.insert("subscription_tier".into(), plan.into());
        }
        out.insert("access_token".into(), access.into());
        let refresh = self
            .refresh_token
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| original.into());
        if !refresh.is_empty() {
            out.insert("refresh_token".into(), refresh.into());
        }
        out.insert(
            "token_type".into(),
            self.token_type
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Bearer".into())
                .into(),
        );
        out.insert("client_id".into(), client_id.into());
        out.insert("expires_in".into(), ttl.into());
        out.insert("expires_at".into(), end.into());
        if !id.is_empty() {
            out.insert("id_token".into(), id.into());
        }
        if let Some(scope) = self.scope.filter(|s| !s.is_empty()) {
            out.insert("scope".into(), scope.into());
        }
        Ok(out)
    }
}

fn entitlement(raw: &str) -> bool {
    let low = raw.to_ascii_lowercase();
    if [
        "spending limit",
        "run out of credits",
        "out of credits",
        "credits exhausted",
        "included free usage",
    ]
    .iter()
    .any(|s| low.contains(s))
    {
        return false;
    }
    let compact: String = low.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    [
        "entitlement denied",
        "subscription required",
        "no active grok subscription",
    ]
    .iter()
    .any(|s| low.contains(s))
        || ["error", "code", "reason"].iter().any(|key| {
            [
                "access_denied",
                "entitlement_denied",
                "subscription_required",
                "no_active_subscription",
            ]
            .iter()
            .any(|value| compact.contains(&format!(r#""{key}":"{value}""#)))
        })
}

async fn exchange(
    client: &reqwest::Client,
    refresh: &str,
    client_id: &str,
    timeout: Duration,
) -> Result<dto::Object> {
    exchange_classified(client, refresh, client_id, timeout)
        .await
        .map_err(|failure| failure.public)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Rejection {
    Account,
    Provider,
    Transient,
}

struct GrantError {
    public: Error,
    kind: Rejection,
}

impl From<Error> for GrantError {
    fn from(public: Error) -> Self {
        Self {
            public,
            kind: Rejection::Transient,
        }
    }
}

async fn exchange_classified(
    client: &reqwest::Client,
    refresh: &str,
    client_id: &str,
    timeout: Duration,
) -> std::result::Result<dto::Object, GrantError> {
    let id = effective_client_id(client_id);
    grant_classified(
        client,
        &[
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh),
            ("client_id", &id),
        ],
        &id,
        refresh,
        timeout,
        Error::ProxyFailure(
            StatusCode::BAD_GATEWAY,
            "GROK_OAUTH_TOKEN_REFRESH_FAILED",
            "Grok token refresh failed",
        ),
    )
    .await
}

async fn grant(
    client: &reqwest::Client,
    form: &[(&str, &str)],
    id: &str,
    fallback_refresh: &str,
    timeout: Duration,
    rejected: Error,
) -> Result<dto::Object> {
    grant_classified(client, form, id, fallback_refresh, timeout, rejected)
        .await
        .map_err(|failure| failure.public)
}

async fn grant_classified(
    client: &reqwest::Client,
    form: &[(&str, &str)],
    id: &str,
    fallback_refresh: &str,
    timeout: Duration,
    rejected: Error,
) -> std::result::Result<dto::Object, GrantError> {
    let response = client
        .post(endpoint("XAI_OAUTH_TOKEN_URL", TOKEN_URL)?)
        .timeout(timeout)
        .header(
            header::USER_AGENT,
            concat!("EasyApi/", env!("CARGO_PKG_VERSION")),
        )
        .form(form)
        .send()
        .await
        .map_err(|_| FAILED)?;
    if !response.status().is_success() {
        let status = response.status();
        let bytes = oauth_response::read_bytes(response, 64 << 10)
            .await
            .unwrap_or_default();
        let json: Value = serde_json::from_slice(&bytes).unwrap_or_default();
        let code = json["error"]
            .as_str()
            .or_else(|| json["error"]["code"].as_str())
            .or_else(|| json["code"].as_str())
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let denied =
            status == StatusCode::FORBIDDEN && entitlement(&String::from_utf8_lossy(&bytes));
        let kind = match code.as_str() {
            "invalid_client" | "unauthorized_client" | "invalid_scope" => Rejection::Provider,
            "invalid_grant"
            | "invalid_refresh_token"
            | "token_expired"
            | "app_session_terminated"
            | "refresh_token_reused"
            | "refresh_token_invalidated"
            | "access_denied"
                if status.is_client_error() =>
            {
                Rejection::Account
            }
            _ if denied => Rejection::Account,
            _ => Rejection::Transient,
        };
        let public = if denied {
            Error::ProxyFailure(
                StatusCode::FORBIDDEN,
                "GROK_OAUTH_ENTITLEMENT_DENIED",
                "Grok OAuth entitlement denied",
            )
        } else {
            rejected
        };
        return Err(GrantError { public, kind });
    }
    let tokens: Tokens = oauth_response::read_json(response, 1 << 20)
        .await
        .map_err(|_| FAILED)?;
    tokens
        .info(
            fallback_refresh,
            id,
            DateTime::<Utc>::from(SystemTime::now()).timestamp(),
        )
        .map_err(Into::into)
}

pub(in crate::accounts) async fn rotate(
    fields: &dto::Object,
    client: &reqwest::Client,
    timeout: Duration,
) -> Result<dto::Object> {
    let token = text(fields, "refresh_token");
    if token.is_empty() {
        return Err(Error::ProxyFailure(
            StatusCode::BAD_REQUEST,
            "GROK_OAUTH_NO_REFRESH_TOKEN",
            "no refresh token available",
        ));
    }
    let info = exchange(client, token, text(fields, "client_id"), timeout).await?;
    credentials(info, fields)
}

pub(in crate::accounts) fn credentials(
    mut info: dto::Object,
    fields: &dto::Object,
) -> Result<dto::Object> {
    let end = info
        .get("expires_at")
        .and_then(Value::as_i64)
        .and_then(|n| DateTime::from_timestamp(n, 0))
        .ok_or(INVALID)?;
    info.remove("expires_in");
    info.insert(
        "expires_at".into(),
        end.to_rfc3339_opts(SecondsFormat::Secs, true).into(),
    );
    if text(fields, "base_url").is_empty() {
        info.insert(
            "base_url".into(),
            "https://cli-chat-proxy.grok.com/v1".into(),
        );
    }
    Ok(info)
}

pub(super) async fn finish_manual(
    store: &Store,
    actor: ProbeActor,
    id: &str,
    mut attempt: Attempt,
) -> Result<Value> {
    let store = store.clone();
    let id = id.to_owned();
    // A disconnected client may already have consumed a rotating refresh token.
    tokio::spawn(async move {
        save_rotation(
            &mut attempt,
            &store,
            &actor,
            &id,
            Duration::from_secs(30),
            false,
        )
        .await?
        .ok_or(Error::Storage)
    })
    .await
    .map_err(|_| Error::Storage)?
}

pub(in crate::accounts) async fn account(
    State(store): State<Store>,
    admin: FullAdmin,
    Path(raw): Path<String>,
) -> Result<Response> {
    let id = account_id(&raw).map_err(|_| Error::Bad("Invalid account ID"))?;
    let actor = ProbeActor::Admin(admin);
    let attempt = Attempt::acquire(&store, &actor, &id, Endpoint::Grok).await?;
    Ok(proxies::success(
        finish_manual(&store, actor, &id, attempt).await?,
    ))
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Request {
    refresh_token: Option<String>,
    rt: Option<String>,
    client_id: Option<String>,
    proxy_id: Option<String>,
}

pub(in crate::accounts) async fn token(
    State(store): State<Store>,
    admin: FullAdmin,
    body: Bytes,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    admin.authorize_write(&mut tx).await?;
    let req: Request = serde_json::from_slice(&body).map_err(|_| Error::Bad("Invalid request"))?;
    let refresh = [req.refresh_token.as_deref(), req.rt.as_deref()]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|s| !s.is_empty())
        .ok_or(Error::Bad("refresh_token is required"))?;
    let proxy = if let Some(id) = &req.proxy_id {
        Some(
            proxies::oauth_proxy_url(&mut tx, &store.1, id)
                .await?
                .ok_or(Error::ProxyFailure(
                    StatusCode::NOT_FOUND,
                    "",
                    "Proxy not found",
                ))?,
        )
    } else {
        None
    };
    tx.commit().await?;
    let client = oauth_response::client(proxy.as_ref().map(reqwest::Url::as_str))?;
    let info = exchange(
        &client,
        refresh,
        req.client_id.as_deref().unwrap_or_default(),
        Duration::from_secs(30),
    )
    .await?;
    let mut tx = store.0.begin().await?;
    admin.authorize_write(&mut tx).await?;
    if let Some(id) = req.proxy_id
        && proxies::oauth_proxy_url(&mut tx, &store.1, &id).await? != proxy
    {
        return Err(CHANGED);
    }
    Ok(private_reply(info.into()))
}

fn private_reply(value: Value) -> Response {
    let mut response = proxies::success(value);
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    response
}

async fn probe_attempt(
    store: &Store,
    db: &mut SqliteConnection,
    id: &str,
    expected: &[u8],
) -> Result<Option<(Attempt, bool)>> {
    let account = Account::load(db, id).await?;
    if account.platform != "grok"
        || account.kind != "oauth"
        || account.envelope != expected
        || account.parent_account_id.is_some()
    {
        return Err(CHANGED);
    }
    let fields = crypto::open(&store.1, id, &account.envelope)?;
    let fallback = !text(&fields.credentials, "access_token").is_empty()
        && expiry(&fields.credentials)
            .is_some_and(|end| end > DateTime::<Utc>::from(SystemTime::now()));
    let attempt = match Attempt::start(store, db, id, account, fields).await {
        Ok(attempt) => attempt,
        Err(Error::ProxyFailure(_, "ACCOUNT_REFRESH_IN_PROGRESS", _)) if fallback => {
            return Ok(None);
        }
        Err(e) => return Err(e),
    };
    Ok(Some((attempt, fallback)))
}

pub(in crate::accounts) async fn for_probe(
    store: &Store,
    who: &crate::accounts::connection_test::ProbeActor,
    id: &str,
    expected: &[u8],
) -> Result<()> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    who.authorize(&mut tx, id).await?;
    let Some((mut attempt, fallback)) = probe_attempt(store, &mut tx, id, expected).await? else {
        return Ok(());
    };
    tx.commit().await?;
    let store = store.clone();
    let who = who.clone();
    let id = id.to_owned();
    tokio::spawn(async move {
        save_rotation(
            &mut attempt,
            &store,
            &who,
            &id,
            Duration::from_secs(8),
            fallback,
        )
        .await
        .map(|_| ())
    })
    .await
    .map_err(|_| Error::Storage)?
}

// Billing owns a shared worker, so losing the initiating HTTP request does not cancel rotation.
pub(in crate::accounts) async fn for_usage(
    store: &Store,
    actor: &crate::auth::scoped::AdminCredential,
    id: &str,
    expected: &[u8],
) -> Result<()> {
    use crate::accounts::grok_quota::billing;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    billing::authorize(&mut tx, actor, id).await?;
    let Some((mut attempt, fallback)) = probe_attempt(store, &mut tx, id, expected).await? else {
        return Ok(());
    };
    tx.commit().await?;
    let patch = match rotate(
        &attempt.original.credentials,
        &attempt.client,
        Duration::from_secs(8),
    )
    .await
    {
        Ok(patch) => patch,
        Err(e) => {
            attempt.lease.cleanup().await?;
            return if fallback { Ok(()) } else { Err(e) };
        }
    };
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    billing::authorize(&mut tx, actor, id).await?;
    if !attempt.lease.release_on(&mut tx).await? {
        return Err(CHANGED);
    }
    attempt.apply_patch(&mut tx, store, id, &patch).await?;
    tx.commit().await?;
    attempt.lease.disarm();
    Ok(())
}

// A usable previous token can cover a failed exchange, never a failed database commit.
pub(super) async fn save_rotation(
    attempt: &mut Attempt,
    store: &Store,
    who: &crate::accounts::connection_test::ProbeActor,
    id: &str,
    timeout: Duration,
    fallback: bool,
) -> Result<Option<Value>> {
    let rotation = rotate(&attempt.original.credentials, &attempt.client, timeout).await;
    let result = match rotation {
        Ok(patch) => attempt
            .finish_for_actor(store, who, id, patch)
            .await
            .map(Some),
        Err(_) if fallback => Ok(None),
        Err(error) => Err(error),
    };
    if attempt.lease.armed {
        attempt.lease.cleanup().await?;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn token(payload: Value) -> String {
        format!(
            "test.{}.fixture",
            URL_SAFE_NO_PAD.encode(payload.to_string())
        )
    }

    #[test]
    fn refresh_preserves_identity_precedence_and_formats_the_account_expiry() {
        let tokens = Tokens {
            id_token: Some(token(json!({"email":"id@example.test","tier":1}))),
            access_token: Some(token(
                json!({"email":"at@example.test","sub":"subject","tier":5}),
            )),
            refresh_token: Some(" ".into()),
            ..Default::default()
        };
        let info = tokens.info("previous", "client", 1000).ok().unwrap();
        assert_eq!(info["email"], "id@example.test");
        assert_eq!(info["sub"], "subject");
        assert_eq!(info["subscription_tier"], "supergrok_heavy");
        assert_eq!(info["refresh_token"], "previous");
        assert_eq!(info["expires_at"], 22600);
        let fields =
            serde_json::from_value(json!({"base_url":"https://relay.example.test/v1"})).unwrap();
        let patch = credentials(info, &fields).ok().unwrap();
        assert!(!patch.contains_key("base_url"));
        assert_eq!(expiry(&patch).unwrap().timestamp(), 22600);
        assert!(patch["expires_at"].is_string());
        let tokens = Tokens {
            id_token: Some(token(json!({"tier":5}))),
            access_token: Some("opaque".into()),
            ..Default::default()
        };
        assert!(
            !tokens
                .info("old", "client", 0)
                .ok()
                .unwrap()
                .contains_key("subscription_tier")
        );
        assert!(Tokens::default().info("", "", 0).is_err());
    }

    #[test]
    fn refreshed_credentials_only_clear_the_original_reauth_event() {
        let original = json!({"credentials":{}, "extra":{
            "grok_needs_reauth":"TRUE", "grok_needs_reauth_reason":"spending limit",
            "grok_needs_reauth_at":"2026-01-01T00:00:00Z", "subscription_tier":"free"
        }});
        let before = serde_json::from_value(original.clone()).unwrap();
        for (field, replacement) in [
            (REAUTH_FLAG, json!(true)),
            (REAUTH_REASON, json!("new event")),
            (REAUTH_AT, json!("2026-02-01T00:00:00Z")),
        ] {
            let mut changed = original.clone();
            changed["extra"][field] = replacement;
            let mut current = serde_json::from_value(changed.clone()).unwrap();
            clear_refreshed_reauth(&before, &mut current);
            assert_eq!(json!(current.extra), changed["extra"]);
        }
        let mut current = serde_json::from_value(original).unwrap();
        clear_refreshed_reauth(&before, &mut current);
        assert_eq!(
            json!(current.extra),
            json!({"grok_needs_reauth":false,
            "grok_needs_reauth_reason":"", "grok_needs_reauth_at":"", "subscription_tier":"free"})
        );
        let empty = || serde_json::from_value(json!({"credentials":{}})).unwrap();
        let mut current = empty();
        clear_refreshed_reauth(&empty(), &mut current);
        assert!(current.extra.is_none());
    }

    #[test]
    fn connectivity_refresh_window_and_entitlement_errors() {
        let mut fields: dto::Object = serde_json::from_value(
            json!({"access_token":"a","refresh_token":"r","expires_at":"4600"}),
        )
        .unwrap();
        assert!(!due("account", &fields, 1000));
        fields.insert("expires_at".into(), 4400.into());
        assert!(due("account", &fields, 1000));
        fields.remove("expires_at");
        assert!(due("account", &fields, 1000));
        fields.remove("refresh_token");
        assert!(!due("account", &fields, 1000));
        assert!(entitlement(r#"{"error":"access_denied"}"#));
        assert!(!entitlement(
            "subscription required: spending limit reached"
        ));
    }
}
