mod flights;
pub(super) mod legacy;
mod response;
pub(super) use response::fresh_rate;
mod scheduler;
use super::probe_account::{Account, load};
use super::{
    Error, Result, Store, account_id, crypto, dto::PrivateFields, header_overrides, models,
};
use crate::{
    auth::{Admin, Subject},
    proxies,
};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::Response,
};
use chrono::{DateTime, Duration, Utc};
pub(crate) use flights::ProbeFlights;
pub use scheduler::run_billing_probes;
use serde_json::{Map, Value, json};
use std::time::SystemTime;

const SNAPSHOT: &str = "upstream_billing_probe";
pub(super) const MANAGED_FIELDS: [&str; 3] = [
    SNAPSHOT,
    "upstream_billing_probe_enabled",
    "upstream_billing_rate_sync_enabled",
];
pub(super) fn eligible(platform: &str, kind: &str) -> bool {
    kind == "apikey" && super::managed_platform(platform)
}
fn sync(fields: &PrivateFields) -> bool {
    [
        "upstream_billing_probe_enabled",
        "upstream_billing_rate_sync_enabled",
    ]
    .iter()
    .all(|k| {
        fields
            .extra
            .as_ref()
            .and_then(|m| m.get(*k))
            .and_then(Value::as_bool)
            == Some(true)
    })
}
struct Observation {
    data: Option<Value>,
    error: &'static str,
    code: u16,
    retry: i64,
}
impl Observation {
    fn failure(error: &'static str) -> Self {
        Self {
            data: None,
            error,
            code: 0,
            retry: 0,
        }
    }
}
async fn fetch(store: &Store, row: &Account, fields: &PrivateFields) -> Observation {
    let fail = Observation::failure;
    let cred = &fields.credentials;
    let Some(key) = cred
        .get("api_key")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    else {
        return fail("missing_api_key");
    };
    let mut base = cred
        .get("base_url")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if base.is_empty() {
        if row.platform != "openai" {
            return fail("unsupported");
        }
        base = "https://api.openai.com";
    }
    if row.platform != "openai"
        && let Ok(url) = reqwest::Url::parse(base)
        && let Some(host) = url.host_str()
    {
        let host = host.trim_end_matches('.');
        if [
            "anthropic.com",
            "googleapis.com",
            "x.ai",
            "grok.com",
            "openai.com",
            "ollama.com",
            "moonshot.cn",
            "kimi.com",
            "bigmodel.cn",
            "deepseek.com",
            "opencode.ai",
            "typesafe.ai",
        ]
        .iter()
        .any(|d| host == *d || host.strip_suffix(d).is_some_and(|s| s.ends_with('.')))
        {
            return fail("unsupported");
        }
    }
    let Some(url) = store.8.url_allowlist.validated_base(base) else {
        return fail("invalid_base_url");
    };
    let builder = reqwest::Client::builder().no_proxy();
    let builder = match &row.proxy {
        Some(proxy) => builder.proxy(proxy.route.clone()),
        None if row.proxy_id.is_some() => return fail("proxy_unavailable"),
        None => builder,
    };
    let builder =
        match models::check_destination(builder, &url, store.8.url_allowlist.allow_private_hosts)
            .await
        {
            Ok(builder) => builder,
            Err(models::ClientError::InvalidDestination) => return fail("invalid_base_url"),
            Err(models::ClientError::Unavailable) => return fail("request_failed"),
        };
    let policy = &store.8.openai_http2;
    let Ok(client) = policy.client(
        builder.redirect(reqwest::redirect::Policy::none()),
        row.platform == "openai",
        row.proxy.as_ref().and_then(|p| p.http_proxy_key),
    ) else {
        return fail("request_failed");
    };
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert(
        "accept",
        reqwest::header::HeaderValue::from_static("application/json"),
    );
    if header_overrides::eligible(&row.platform, &row.kind) {
        headers.extend(header_overrides::effective(cred))
    }
    for name in ["easysub2api", "sub2api"] {
        let target = models::openai_endpoint(url.clone(), &format!("/{name}/billing"));
        let request = client
            .client
            .get(target)
            .bearer_auth(key)
            .headers(headers.clone());
        let Ok(mut res) = client.send(store, request).await else {
            return fail("request_failed");
        };
        let code = res.status().as_u16();
        if matches!(code, 404 | 405) && name == "easysub2api" {
            continue;
        }
        let retry = res
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| {
                s.trim().parse::<i64>().ok().or_else(|| {
                    DateTime::parse_from_rfc2822(s).ok().map(|at| {
                        at.timestamp() - DateTime::<Utc>::from(SystemTime::now()).timestamp()
                    })
                })
            })
            .unwrap_or(0);
        let rejected = |error| Observation {
            data: None,
            error,
            code,
            retry,
        };
        if matches!(code, 404 | 405) {
            return rejected("unsupported");
        }
        if !res.status().is_success() {
            return rejected("http_error");
        }
        let mut body = Vec::new();
        loop {
            match res.chunk().await {
                Ok(Some(bytes)) if bytes.len() <= 65536 - body.len() => {
                    body.extend_from_slice(&bytes)
                }
                Ok(Some(_)) => return rejected("response_too_large"),
                Ok(None) => break,
                Err(_) => return rejected("response_read_failed"),
            }
        }
        return match response::parse(&body) {
            Some(data) => Observation {
                data: Some(data),
                error: "",
                code,
                retry: 0,
            },
            None => rejected("invalid_response"),
        };
    }
    fail("empty_response")
}

pub(super) async fn manual(
    State(store): State<Store>,
    Admin(who): Admin,
    Path(raw): Path<String>,
) -> Result<Response> {
    let id = account_id(&raw)?;
    let snapshot = probe(&store, &who, &id).await?;
    Ok(proxies::success(
        json!({"account_id":id,"snapshot":snapshot}),
    ))
}

pub(super) async fn batch(
    State(store): State<Store>,
    Admin(who): Admin,
    body: std::result::Result<axum::body::Bytes, axum::extract::rejection::BytesRejection>,
) -> Result<Response> {
    #[derive(serde::Deserialize)]
    struct Batch {
        account_ids: Vec<String>,
    }
    let Batch { mut account_ids } = serde_json::from_slice(&proxies::body_bytes(body)?)
        .map_err(|_| Error::Bad("Invalid request: account_ids is required"))?;
    if !(1..=20).contains(&account_ids.len()) {
        return Err(Error::Bad(
            "account_ids must contain between 1 and 20 items",
        ));
    }
    if account_ids.iter().any(String::is_empty) {
        return Err(Error::Bad("account_ids must contain positive IDs"));
    }
    let mut tx = store.0.begin().await?;
    proxies::authorize_write(&mut tx, &who).await?;
    tx.commit().await?;
    let mut seen = std::collections::HashSet::new();
    account_ids.retain(|s| seen.insert(s.clone()));
    let (store, who) = (&store, &who);
    let results = futures_util::future::join_all(account_ids.iter().map(|raw| async move {
        let result = match account_id(raw) {
            Ok(id) => probe(store, who, &id).await,
            Err(e) => Err(e),
        };
        match result {
            Ok(snapshot) => json!({"account_id":raw,"snapshot":snapshot}),
            Err(error) => {
                let message = match error {
                    Error::ProxyFailure(
                        status,
                        reason @ ("UPSTREAM_BILLING_PROBE_ACCOUNT_INVALID"
                        | "UPSTREAM_BILLING_PROBE_UNAVAILABLE"),
                        msg,
                    ) => format!(
                        "error: code={} reason={reason:?} message={msg:?} metadata=map[]",
                        status.as_u16()
                    ),
                    _ => "probe_failed".to_owned(),
                };
                json!({"account_id":raw,"error":message})
            }
        }
    }))
    .await;
    Ok(proxies::success(json!({"results":results})))
}

async fn probe(store: &Store, who: &Subject, id: &str) -> Result<Value> {
    {
        let mut db = store.0.acquire().await?;
        proxies::authorize_write(&mut db, who).await?;
    }
    // A scheduled leader may skip an account disabled while it was queued.
    // Manual refresh still runs regardless of the automatic switches.
    let result = loop {
        match shared(store, Some(who), id).await {
            Ok(v) if v.is_null() => continue,
            result => break result,
        }
    };
    let mut db = store.0.acquire().await?;
    proxies::authorize_write(&mut db, who).await?;
    result
}

async fn shared(store: &Store, who: Option<&Subject>, id: &str) -> Result<Value> {
    let mut receiver = store.7.subscribe(id, {
        let (store, who, id) = (store.clone(), who.cloned(), id.to_owned());
        async move { perform(&store, who.as_ref(), &id).await }
    });
    receiver
        .wait_for(Option::is_some)
        .await
        .map_err(|_| Error::Storage)?
        .as_ref()
        .expect("completed probe")
        .clone()
}

async fn perform(store: &Store, who: Option<&Subject>, id: &str) -> Result<Value> {
    let _permit = store.7.slots.acquire().await.map_err(|_| Error::Storage)?;
    let mut tx = store.0.begin().await?;
    if let Some(who) = who {
        proxies::authorize_write(&mut tx, who).await?;
    }
    let before = load(&mut tx, &store.1, id).await?;
    if before.cooling {
        return Err(super::fingerprint::cooling_error());
    }
    if !eligible(&before.platform, &before.kind) {
        return Err(Error::ProxyFailure(
            StatusCode::BAD_REQUEST,
            "UPSTREAM_BILLING_PROBE_ACCOUNT_INVALID",
            "account is not an API key account",
        ));
    }
    let (interval, enabled): (i64, bool) = sqlx::query_as(
        "SELECT interval_minutes,enabled FROM billing_probe_settings WHERE singleton=1",
    )
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    let original = crypto::open(&store.1, id, &before.envelope)?;
    let now = DateTime::<Utc>::from(SystemTime::now());
    if who.is_none()
        && !(enabled
            && before.status == "active"
            && scheduler::due_time(&original).is_some_and(|t| t <= now.timestamp_micros()))
    {
        return Ok(Value::Null);
    }
    use crate::system_tests::{Outcome, Purpose, Request};
    let ticket = Request::new(Purpose::Billing)
        .for_account(id)
        .start(store)
        .await?;
    let observation = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        fetch(store, &before, &original),
    )
    .await
    .unwrap_or_else(|_| Observation::failure("request_failed"));
    ticket
        .finish(store, Outcome::from_success(observation.data.is_some()))
        .await?;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    if let Some(who) = who {
        proxies::authorize_write(&mut tx, who).await?;
    }
    const CHANGED: Error = Error::ProxyFailure(
        StatusCode::CONFLICT,
        "UPSTREAM_BILLING_PROBE_IDENTITY_CHANGED",
        "account identity changed during upstream billing probe; retry the probe",
    );
    let current = load(&mut tx, &store.1, id).await.map_err(|e| match e {
        Error::AccountNotFound => CHANGED,
        other => other,
    })?;
    let mut fields = crypto::open(&store.1, id, &current.envelope)?;
    if before.platform != current.platform
        || before.kind != current.kind
        || before.proxy_id != current.proxy_id
        || before.proxy_identity() != current.proxy_identity()
        || original.credentials != fields.credentials
        || MANAGED_FIELDS.iter().any(|k| {
            let before = original.extra.as_ref().and_then(|m| m.get(*k));
            let after = fields.extra.as_ref().and_then(|m| m.get(*k));
            before.unwrap_or(&Value::Null) != after.unwrap_or(&Value::Null)
        })
    {
        return Err(CHANGED);
    }
    if who.is_none()
        && (current.status != "active"
            || scheduler::due_time(&fields).is_none_or(|t| t > now.timestamp_micros())
            || !sqlx::query_scalar::<_, bool>(
                "SELECT enabled FROM billing_probe_settings WHERE singleton=1",
            )
            .fetch_one(&mut *tx)
            .await?)
    {
        return Ok(Value::Null);
    }
    let allow_sync = sync(&fields);
    let extra = fields.extra.get_or_insert_with(Map::new);
    let previous = extra.get(SNAPSHOT);
    let mut snapshot = json!({"last_attempt_at":now});
    let jitter = (interval * 60 / 5).min(300);
    let mut delay = interval * 60
        + (getrandom::u32().map_err(|_| Error::Storage)? as i64 % (2 * jitter + 1))
        - jitter;
    delay = delay.min(86400).max(observation.retry);
    let mut units = None;
    if let Some(data) = observation.data {
        if allow_sync {
            units = response::sync_units(&data);
        }
        if let Some(n) = units {
            snapshot["synced_rate_multiplier"] = json!(crate::groups::account_rate_number(n))
        }
        snapshot["data"] = data;
        snapshot["status"] = "ok".into();
        snapshot["received_at"] = json!(now);
        snapshot["fresh_until"] = json!(now + Duration::minutes(2 * interval));
    } else {
        let unsupported = observation.error == "unsupported";
        if unsupported && delay < 86400 {
            delay = (delay * 8).min(86400)
        }
        snapshot["status"] = if unsupported { "unsupported" } else { "failed" }.into();
        snapshot["failure_count"] = previous
            .and_then(|p| p["failure_count"].as_u64())
            .unwrap_or(0)
            .saturating_add(1)
            .into();
        snapshot["last_error"] = observation.error.into();
        if let Some(previous) = previous {
            response::retain_observation(&mut snapshot, previous, interval);
        }
    }
    if observation.code != 0 {
        snapshot["http_status"] = observation.code.into()
    }
    snapshot["next_probe_at"] = json!(
        now.checked_add_signed(Duration::try_seconds(delay).unwrap_or(Duration::MAX))
            .unwrap_or(DateTime::<Utc>::MAX_UTC)
    );
    extra.insert(SNAPSHOT.into(), snapshot.clone());
    let envelope = crypto::seal(&store.1, id, &fields)?;
    sqlx::query("UPDATE upstream_account_data SET envelope=?,rate_units=coalesce(?,rate_units),updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE account_id=?").bind(envelope).bind(units).bind(id).execute(&mut *tx).await?;
    super::record_change(&mut tx, id).await?;
    tx.commit().await?;
    Ok(snapshot)
}
