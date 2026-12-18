mod active;
pub(in crate::accounts) mod catalog;
mod http;
mod summary;
use super::snapshot::{BillingSummary, snapshot};
use crate::{
    Store,
    accounts::{Error, Result, crypto, dto::PrivateFields, record_change, refresh, tiers, weekly},
    auth::scoped::AdminCredential,
    proxies::ForwardProxy,
};
use axum::http::StatusCode;
use chrono::{DateTime, SecondsFormat, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::time::{Duration, SystemTime};

const KEY: &str = "grok_billing_snapshot";
const TOKEN: Error = Error::ProxyFailure(
    StatusCode::BAD_GATEWAY,
    "GROK_QUOTA_TOKEN_UNAVAILABLE",
    "failed to acquire access token",
);
const CHANGED: Error = Error::ProxyFailure(
    StatusCode::CONFLICT,
    "GROK_QUOTA_ACCOUNT_CHANGED",
    "account changed during billing refresh",
);
struct Source {
    fields: PrivateFields,
    proxy: Option<ForwardProxy>,
    credential_tag: Vec<u8>,
    envelope: Vec<u8>,
}
pub(in crate::accounts) async fn authorize(
    db: &mut SqliteConnection,
    actor: &AdminCredential,
    id: &str,
) -> Result<()> {
    crate::usage_history::authorize_account_usage(db, actor, id)
        .await
        .map_err(|_| Error::Denied)
}
impl Source {
    async fn load(
        store: &Store,
        db: &mut SqliteConnection,
        actor: &AdminCredential,
        id: &str,
    ) -> Result<Self> {
        authorize(db, actor, id).await?;
        Self::read(store, db, id).await
    }
    async fn read(store: &Store, db: &mut SqliteConnection, id: &str) -> Result<Self> {
        let (envelope,credential_tag,proxy_id):(Vec<u8>,Vec<u8>,Option<String>)=sqlx::query_as(
            "SELECT d.envelope,d.credential_tag,a.proxy_id FROM upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id WHERE a.id=? AND a.deleted_at IS NULL AND a.platform='grok' AND a.account_type='oauth' AND a.parent_account_id IS NULL"
        ).bind(id).fetch_optional(&mut *db).await?.ok_or(CHANGED)?;
        let fields = crypto::open(&store.1, id, &envelope)?;
        let proxy = match proxy_id {
            Some(pid) => Some(ForwardProxy::load(db, &store.1, &pid).await?),
            None => None,
        };
        Ok(Self {
            fields,
            proxy,
            credential_tag,
            envelope,
        })
    }
    fn proxy_key(&self) -> Option<(&str, &[u8])> {
        self.proxy
            .as_ref()
            .map(|p| (p.id.as_str(), p.tag.as_slice()))
    }
    // Internal key, never serialized into an HTTP response.
    fn version(&self) -> String {
        let (proxy, tag) = self.proxy_key().unwrap_or(("", &[]));
        format!(
            "{}:{proxy}:{}",
            hex::encode(&self.credential_tag),
            hex::encode(tag)
        )
    }
    fn responses_url(&self, store: &Store, default: &str) -> Result<reqwest::Url> {
        let base = self
            .fields
            .credentials
            .get("base_url")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        crate::accounts::connection_test::grok_responses_endpoint(
            base,
            default,
            &store.8.url_allowlist,
        )
        .ok_or(Error::ProxyFailure(
            StatusCode::BAD_REQUEST,
            "GROK_QUOTA_BASE_URL_INVALID",
            "invalid Grok base URL",
        ))
    }
    fn current_billing(&self) -> Option<&Value> {
        self.fields.extra.as_ref()?.get(KEY)
    }
    fn fresh(&self) -> bool {
        let Some(b) = snapshot::<BillingSummary>(&self.fields, KEY) else {
            return false;
        };
        b.partial != Some(true)
            && b.failed_windows.as_ref().is_none_or(Vec::is_empty)
            && b.updated_at
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .or(b.fetched_at.as_deref())
                .and_then(|s| s.trim().parse::<DateTime<Utc>>().ok())
                .is_some_and(|t| (DateTime::<Utc>::from(SystemTime::now()) - t).num_seconds() < 600)
    }
    fn usable(&self) -> bool {
        ["access_token", "refresh_token"].iter().all(|k| {
            self.fields
                .credentials
                .get(*k)
                .and_then(Value::as_str)
                .is_some_and(|s| !s.trim().is_empty())
        }) && refresh::grok::expiry(&self.fields.credentials)
            .is_some_and(|t| t > DateTime::<Utc>::from(SystemTime::now()))
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Probe {
    Billing,
    Active,
}

#[derive(serde::Serialize, Deserialize)]
struct Observation {
    version: String,
    receipt: Value,
}

async fn run(
    store: Store,
    actor: AdminCredential,
    id: String,
    original: Source,
    probe: Probe,
) -> Result<Value> {
    let _slot = tokio::time::timeout(Duration::from_secs(25), store.7.slots.acquire())
        .await
        .map_err(|_| {
            Error::ProxyFailure(
                StatusCode::SERVICE_UNAVAILABLE,
                "GROK_QUOTA_PROBE_BUSY",
                "billing probe capacity unavailable",
            )
        })?
        .map_err(|_| Error::Storage)?;
    let mut tx = store.0.begin().await?;
    if probe == Probe::Active {
        active::authorize(&mut tx, &actor).await?;
    }
    let mut before = Source::load(&store, &mut tx, &actor, &id).await?;
    tx.commit().await?;
    if before.credential_tag != original.credential_tag
        || before.proxy_key() != original.proxy_key()
    {
        return Err(CHANGED);
    }
    if (probe == Probe::Billing || !before.usable())
        && refresh::grok::due(
            &id,
            &before.fields.credentials,
            DateTime::<Utc>::from(SystemTime::now()).timestamp(),
        )
    {
        refresh::grok::for_usage(&store, &actor, &id, &before.envelope).await?;
        let mut tx = store.0.begin().await?;
        before = Source::load(&store, &mut tx, &actor, &id).await?;
        tx.commit().await?;
    }
    if !before.usable() {
        return Err(TOKEN);
    }
    let receipt = match probe {
        Probe::Billing => fetch_billing(&store, BillingReader::Admin(&actor), &id, &before)
            .await
            .map_err(|cause| {
                if upstream_failure(&cause) {
                    Error::GrokBillingAttempt {
                        version: before.version(),
                        cause: Box::new(cause),
                    }
                } else {
                    cause
                }
            })?,
        Probe::Active => active::fetch(&store, &actor, &id, &before).await?,
    };
    Ok(json!(Observation {
        version: before.version(),
        receipt
    }))
}

enum BillingReader<'a> {
    Admin(&'a AdminCredential),
    MediaKey {
        primary: &'a str,
        group: &'a str,
        key: &'a str,
    },
}
impl BillingReader<'_> {
    async fn load(&self, store: &Store, db: &mut SqliteConnection, id: &str) -> Result<Source> {
        match self {
            Self::Admin(actor) => authorize(db, actor, id).await?,
            Self::MediaKey {
                primary,
                group,
                key,
            } => {
                let pool = crate::accounts::scheduling_pool::Pool::for_bound_group(
                    db,
                    key,
                    primary,
                    group,
                    store.8.simple_mode,
                )
                .await?;
                let allowed:bool = sqlx::query_scalar(concat!("SELECT EXISTS(SELECT 1 FROM upstream_account_data d WHERE d.account_id=?1 AND d.status='active' AND d.schedulable AND ",
                    crate::accounts::scheduling_pool::includes!("d.account_id", "?2", "?3"), ")"))
                    .bind(id).bind(pool.group_ids_json.as_deref()).bind(pool.platform_wide).fetch_one(&mut *db).await?;
                if !allowed {
                    return Err(CHANGED);
                }
            }
        }
        Source::read(store, db, id).await
    }
}

pub(crate) async fn probe_media(
    store: &Store,
    account: &crate::accounts::openai_ws::Account,
    primary: &str,
    group: &str,
    media_key: &str,
) -> Result<()> {
    let mut tx = store.0.begin().await?;
    let source = BillingReader::MediaKey {
        primary,
        group,
        key: media_key,
    }
    .load(store, &mut tx, &account.id)
    .await?;
    tx.commit().await?;
    if source.credential_tag != account.credential_tag
        || source.proxy_key()
            != account
                .proxy
                .as_ref()
                .map(|p| (p.id.as_str(), p.tag.as_slice()))
    {
        return Err(CHANGED);
    }
    let id = account.id.clone();
    let primary = primary.to_owned();
    let group = group.to_owned();
    let media_key = media_key.to_owned();
    let key = format!("grok-media:{id}:{}", source.version());
    let state = store.clone();
    let mut flight = store.7.subscribe(&key, async move {
        let _permit = tokio::time::timeout(Duration::from_secs(25), state.7.slots.acquire())
            .await
            .map_err(|_| Error::Storage)?
            .map_err(|_| Error::Storage)?;
        let reader = BillingReader::MediaKey {
            primary: &primary,
            group: &group,
            key: &media_key,
        };
        let mut tx = state.0.begin().await?;
        let current = reader.load(&state, &mut tx, &id).await?;
        tx.commit().await?;
        if current.version() != source.version() {
            return Err(CHANGED);
        }
        if crate::accounts::grok_media::eligibility(&current.fields, true).1 != "billing_unobserved"
        {
            return Ok(Value::Null);
        }
        fetch_billing(&state, reader, &id, &current)
            .await
            .map(|_| Value::Null)
    });
    let result = flight
        .wait_for(Option::is_some)
        .await
        .map_err(|_| Error::Storage)?;
    result.as_ref().ok_or(Error::Storage)?.clone().map(|_| ())
}

async fn fetch_billing(
    store: &Store,
    reader: BillingReader<'_>,
    id: &str,
    before: &Source,
) -> Result<Value> {
    let (weekly, monthly) = http::both(store, before).await?;
    let err = weekly.error_with(&monthly);
    let now = DateTime::<Utc>::from(SystemTime::now()).to_rfc3339_opts(SecondsFormat::Secs, true);
    let merged = summary::merge(
        snapshot(&before.fields, KEY).unwrap_or_default(),
        weekly.summary,
        monthly.summary,
        [weekly.code, monthly.code],
        &now,
    );
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let mut current = reader.load(store, &mut tx, id).await?;
    if current.credential_tag != before.credential_tag
        || current.proxy_key() != before.proxy_key()
        || current.current_billing() != before.current_billing()
    {
        return Err(CHANGED);
    }
    let receipt = json!({"source":"billing_probe","billing":merged,"status_code":merged.status_code,
        "headers_observed":false,"reset_supported":false,"fetched_at":SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs(),"persisted":false});
    current
        .fields
        .extra
        .get_or_insert_with(Default::default)
        .insert(KEY.into(), json!(merged));
    let saved = async {
        save_fields(store, &mut tx, id, &current.fields).await?;
        tx.commit().await?;
        Ok::<_, Error>(())
    }
    .await;
    if let Some(e) = err {
        return Err(e);
    }
    let mut receipt = receipt;
    receipt["persisted"] = saved.is_ok().into();
    Ok(receipt)
}

pub(in crate::accounts) async fn save_fields(
    store: &Store,
    db: &mut SqliteConnection,
    id: &str,
    fields: &PrivateFields,
) -> Result<()> {
    let updated:String=sqlx::query_scalar("UPDATE upstream_account_data SET envelope=?,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE account_id=? RETURNING updated_at")
        .bind(crypto::seal(&store.1,id,fields)?).bind(id).fetch_one(&mut *db).await?;
    sqlx::query("UPDATE upstream_account_data SET subscription_tier=? WHERE account_id=?")
        .bind(tiers::resolve("grok", fields, &updated))
        .bind(id)
        .execute(&mut *db)
        .await?;
    weekly::save(db, id, fields.extra.as_ref(), &updated).await?;
    record_change(db, id).await
}

async fn flight(
    store: &Store,
    actor: &AdminCredential,
    id: &str,
    source: Source,
    probe: Probe,
) -> Result<Observation> {
    let label = match probe {
        Probe::Billing => "billing",
        Probe::Active => "active",
    };
    let key = format!("grok-{label}:{id}");
    let mut pending = store.7.subscribe(
        &key,
        run(store.clone(), actor.clone(), id.to_owned(), source, probe),
    );
    let result = pending
        .wait_for(Option::is_some)
        .await
        .map_err(|_| Error::Storage)?;
    serde_json::from_value(result.as_ref().expect("finished quota probe").clone()?)
        .map_err(|_| Error::Storage)
}

pub(crate) async fn refresh_usage(
    store: &Store,
    actor: &AdminCredential,
    id: &str,
    force: bool,
) -> Result<()> {
    let mut tx = store.0.begin().await?;
    let source = Source::load(store, &mut tx, actor, id).await?;
    tx.commit().await?;
    let key = format!("grok-billing:{id}");
    if !force && (source.fresh() || !store.14.begin(&key, false, Duration::from_secs(60))) {
        return Ok(());
    }
    let result = flight(store, actor, id, source, Probe::Billing).await?;
    if result.receipt["persisted"] != true {
        return Err(Error::Storage);
    }
    Ok(())
}

pub(super) async fn manual(store: &Store, actor: &AdminCredential, id: &str) -> Result<Value> {
    async fn source(store: &Store, actor: &AdminCredential, id: &str) -> Result<Source> {
        let mut tx = store.0.begin().await?;
        active::authorize(&mut tx, actor).await?;
        Source::load(store, &mut tx, actor, id).await
    }
    let before = source(store, actor, id).await?;
    let original_version = before.version();
    let (billing, version) = match flight(store, actor, id, before, Probe::Billing).await {
        Ok(b) => {
            let version = b.version.clone();
            (Some(b), version)
        }
        Err(Error::GrokBillingAttempt { version, .. }) => (None, version),
        Err(e) if upstream_failure(&e) => (None, original_version),
        Err(e) => return Err(e),
    };
    let observation = if billing
        .as_ref()
        .is_some_and(|b| super::usage::authoritative(&b.receipt["billing"]))
    {
        billing.expect("authoritative billing")
    } else {
        let before = source(store, actor, id).await?;
        if version != before.version() {
            return Err(CHANGED);
        }
        match (
            flight(store, actor, id, before, Probe::Active).await,
            billing,
        ) {
            (Ok(mut active), Some(b)) => {
                if active.version != b.version {
                    return Err(CHANGED);
                }
                active.receipt["source"] = "hybrid_probe".into();
                active.receipt["billing"] = b.receipt["billing"].clone();
                active.receipt["persisted"] =
                    (active.receipt["persisted"] == true || b.receipt["persisted"] == true).into();
                active
            }
            (Ok(active), None) if active.version == version => active,
            (Ok(_), None) => return Err(CHANGED),
            (Err(Error::GrokQuotaProbeRejected(code)), Some(mut b)) => {
                b.receipt["probe_error"] = Error::grok_probe_message(code).into();
                b
            }
            (Err(ref e @ Error::ProxyFailure(_, _, msg)), Some(mut b)) if upstream_failure(e) => {
                b.receipt["probe_error"] = msg.into();
                b
            }
            (Err(e), _) => return Err(e),
        }
    };
    let mut tx = store.0.begin().await?;
    active::authorize(&mut tx, actor).await?;
    let current = Source::load(store, &mut tx, actor, id).await?;
    if current.version() != observation.version {
        return Err(CHANGED);
    }
    let mut receipt = observation.receipt;
    crate::usage_history::attach_grok_quota_stats(
        &mut tx,
        id,
        &mut receipt,
        SystemTime::now().into(),
    )
    .await;
    tx.commit().await?;
    if receipt.get("probe_error").is_none() {
        catalog::schedule(store, actor, id, observation.version);
    }
    Ok(receipt)
}

fn upstream_failure(error: &Error) -> bool {
    matches!(
        error,
        Error::GrokBillingParts(_, _)
            | Error::ProxyFailure(
                _,
                "GROK_QUOTA_PROBE_UPSTREAM_ERROR"
                    | "GROK_QUOTA_PROBE_REQUEST_FAILED"
                    | "GROK_QUOTA_BILLING_PARSE_ERROR"
                    | "GROK_QUOTA_BILLING_EMPTY"
                    | "GROK_QUOTA_BASE_URL_INVALID"
                    | "GROK_QUOTA_TOKEN_UNAVAILABLE",
                _
            )
    )
}
