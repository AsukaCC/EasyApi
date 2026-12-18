//! Best-effort model catalog observation after a successful explicit quota query.
use super::*;
use crate::accounts::grok_quota::diagnostics;
use crate::accounts::{
    dispatch, models,
    oauth_response::{self, ReadError},
    probe_account,
};
use reqwest::Url;
use std::collections::BTreeSet;

pub(in crate::accounts) const KEY: &str = "grok_observed_models";
fn endpoint(source: &Source, store: &Store, default: &str) -> Result<Url> {
    diagnostics::models_url(store, "oauth", &source.fields.credentials, default).ok_or(CHANGED)
}
fn time(v: &Value) -> Option<DateTime<Utc>> {
    v.as_str()?.parse().ok()
}
fn fresh(previous: &Value, scope: &Value, now: DateTime<Utc>) -> bool {
    previous["scope"]["fingerprint"] == scope["fingerprint"]
        && previous["models"].as_array().is_some_and(|ids| {
            ids.iter()
                .any(|v| v.as_str().is_some_and(|s| !s.trim().is_empty()))
        })
        && time(&previous["fetched_at"])
            .is_some_and(|at| at <= now && (now - at).num_seconds() < 6 * 3600)
}

#[derive(Deserialize)]
struct Entry {
    id: Option<String>,
    model: Option<String>,
    #[serde(rename = "modelId")]
    camel_id: Option<String>,
    model_id: Option<String>,
    slug: Option<String>,
    name: Option<String>,
    #[serde(rename = "_meta")]
    meta: Option<Value>,
}
impl Entry {
    fn candidates(&self) -> impl Iterator<Item = &str> {
        [
            &self.model,
            &self.camel_id,
            &self.model_id,
            &self.id,
            &self.slug,
        ]
        .into_iter()
        .filter_map(|s| s.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    }
    fn id(&self) -> String {
        let meta = self.meta.as_ref().and_then(|m| Entry::deserialize(m).ok());
        let candidate = self
            .candidates()
            .next()
            .or_else(|| meta.as_ref()?.candidates().next())
            .or_else(|| {
                meta.as_ref()?
                    .name
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            })
            .or(self.name.as_deref())
            .unwrap_or("")
            .trim();
        candidate
            .strip_prefix("models/")
            .unwrap_or(candidate)
            .trim()
            .to_owned()
    }
}
pub(in crate::accounts) fn model_ids(
    value: &Value,
    secret: impl Fn(&str) -> bool,
) -> std::result::Result<BTreeSet<String>, &'static str> {
    let mut lists = Vec::new();
    if let Some(list) = value.as_array() {
        lists.push(list);
    } else if value.is_object() && value["error"].is_null() {
        for key in ["data", "models"] {
            if let Some(list) = value.get(key) {
                lists.push(list.as_array().ok_or("invalid_response")?);
            }
        }
    }
    if lists.is_empty() {
        return Err("invalid_response");
    }
    let mut ids = BTreeSet::new();
    for item in lists.into_iter().flatten() {
        let id = match item {
            Value::String(s) => s.trim().to_owned(),
            Value::Object(_) => Entry::deserialize(item)
                .map_err(|_| "invalid_response")?
                .id(),
            _ => return Err("invalid_response"),
        };
        if !id.is_empty() && !dispatch::retired(&id) {
            if secret(&id) {
                return Err("invalid_response");
            }
            ids.insert(id);
        }
    }
    if ids.is_empty() {
        return Err("empty_catalog");
    }
    Ok(ids)
}

async fn read(
    store: &Store,
    source: &Source,
    url: &Url,
) -> std::result::Result<BTreeSet<String>, &'static str> {
    let (client, headers) = http::client(store, source, url, "application/json")
        .await
        .map_err(|_| "configuration")?;
    let res = client
        .get(url.clone())
        .send()
        .await
        .map_err(|_| "transport")?;
    if !res.status().is_success() {
        return Err("http_error");
    }
    let value = oauth_response::read_json(res, models::model_list_limit())
        .await
        .map_err(|err| match err {
            ReadError::Transport => "transport",
            ReadError::TooLarge => "too_large",
            ReadError::InvalidJson => "invalid_response",
        })?;
    model_ids(&value, |id| {
        probe_account::echoes_secret(
            &source.fields.credentials,
            Some(url),
            source.proxy.as_ref(),
            &headers,
            id,
        )
    })
}

async fn sync(store: Store, actor: AdminCredential, id: String, version: String) -> Result<Value> {
    let _slot = tokio::time::timeout(Duration::from_secs(15), store.7.slots.acquire())
        .await
        .map_err(|_| Error::Storage)?
        .map_err(|_| Error::Storage)?;
    let mut tx = store.0.begin().await?;
    active::authorize(&mut tx, &actor).await?;
    let before = Source::load(&store, &mut tx, &actor, &id).await?;
    if before.version() != version {
        return Err(CHANGED);
    }
    let default = crate::settings::grok::default_endpoint(&mut tx).await?;
    tx.commit().await?;
    let started = DateTime::<Utc>::from(SystemTime::now());
    let url = endpoint(&before, &store, default).ok();
    let scope = url.as_ref().map(|u| diagnostics::scope(&id, "oauth", u));
    let result = if let (Some(url), Some(scope)) = (&url, &scope) {
        if before
            .fields
            .extra
            .as_ref()
            .and_then(|e| e.get(KEY))
            .is_some_and(|v| fresh(v, scope, started))
        {
            return Ok(Value::Null);
        }
        tokio::time::timeout(Duration::from_secs(15), read(&store, &before, url))
            .await
            .unwrap_or(Err("transport"))
    } else {
        Err("configuration")
    };
    let finished = DateTime::<Utc>::from(SystemTime::now()).max(started);
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    active::authorize(&mut tx, &actor).await?;
    let mut current = Source::load(&store, &mut tx, &actor, &id).await?;
    let default = crate::settings::grok::default_endpoint(&mut tx).await?;
    if current.version() != version || endpoint(&current, &store, default).ok() != url {
        return Err(CHANGED);
    }
    let observation = match &result {
        Ok(ids) => Observation::Success(ids),
        Err(code) => Observation::Failure(code),
    };
    if !observation.merge(&mut current.fields, started, finished, scope.as_ref()) {
        return Ok(Value::Null);
    }

    save_fields(&store, &mut tx, &id, &current.fields).await?;
    tx.commit().await?;
    Ok(Value::Null)
}

pub(super) fn schedule(store: &Store, actor: &AdminCredential, id: &str, version: String) {
    let key = format!("grok-catalog:{id}:{version}");
    drop(store.7.subscribe(
        &key,
        sync(store.clone(), actor.clone(), id.to_owned(), version),
    ));
}

pub(in crate::accounts) enum Observation<'a> {
    Success(&'a BTreeSet<String>),
    Fallback,
    Failure(&'static str),
}

impl Observation<'_> {
    pub(in crate::accounts) fn merge(
        &self,
        fields: &mut PrivateFields,
        started: DateTime<Utc>,
        finished: DateTime<Utc>,
        scope: Option<&Value>,
    ) -> bool {
        let snapshot = fields
            .extra
            .get_or_insert_with(Default::default)
            .entry(KEY)
            .or_insert(Value::Null);
        if !snapshot.is_object() {
            *snapshot = json!({"models":null,"fetched_at":""});
        }
        let latest = time(&snapshot["last_attempt"]["started_at"]).is_none_or(|t| t < started);
        if latest {
            let (status, error) = match self {
                Self::Success(_) => ("success", None),
                Self::Fallback => ("configured_fallback", Some("http_error")),
                Self::Failure(code) => ("failed", Some(*code)),
            };
            let mut attempt =
                json!({"started_at":started,"finished_at":finished.max(started),"status":status});
            if let Some(scope) = scope {
                attempt["scope"] = scope.clone();
            }
            if let Some(error) = error {
                attempt["error_code"] = error.into();
            }
            snapshot["last_attempt"] = attempt;
        }
        if let Self::Success(ids) = self
            && time(&snapshot["success_started_at"]).is_none_or(|t| t < started)
        {
            snapshot["models"] = json!(ids);
            snapshot["fetched_at"] = json!(finished.max(started));
            snapshot["success_started_at"] = json!(started);
            snapshot["scope"] = json!(scope);
            return true;
        }
        latest
    }
}

pub(in crate::accounts) fn entry_id(item: &Value) -> Option<String> {
    Entry::deserialize(item).ok().map(|e| e.id())
}
